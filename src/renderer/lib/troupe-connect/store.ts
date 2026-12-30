/**
 * Reactive Troupe Connect state store (`#2386`).
 *
 * Owns:
 * - Signed-in Troupe Connect account + Free/Pro/Team entitlement (3-host Free cap)
 * - Linked computers fleet synced automatically into `savedHostsStore()`
 * - Pending 6-digit headless host link requests
 * - Accessible GitHub repositories (from Troupe Connect + active host)
 * - Local host Troupe Connect link status
 * - Pending cross-machine launch intent when starting a GitHub repo on another computer
 */

import type { ConnectLinkStatus } from '@shared/types/generated/protocol'
import { create, type StoreApi } from 'zustand'
import type { ContentBlock } from '@/lib/acp-api'
import { getActiveHostId } from '@/lib/host-context'
import { logFrontendError } from '@/lib/log-api'
import { getPageHostId } from '@/lib/page-host'
import { savedHostsStore } from '@/lib/saved-hosts'
import { openerApi } from '@/lib/tauri-opener-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import {
  approveHeadlessHostRequest,
  type ConnectApiError,
  type ConnectEntitlement,
  type ConnectMetaReply,
  type ConnectPersistedSession,
  type ConnectRemoteRepo,
  consumeConnectSessionFragment,
  DEFAULT_CONNECT_URL,
  deleteConnectFleetHost,
  type FleetHostRecord,
  fetchConnectFleet,
  fetchConnectGithubRepos,
  fetchConnectMeta,
  loadPersistedConnectSession,
  normalizeConnectServerUrl,
  type PendingHeadlessHostRequest,
  pollDesktopGithubSignIn,
  savePersistedConnectSession,
  signInWithTokenOrDev,
  signOutFromConnect,
  startDesktopGithubSignInPoll
} from './client'
import {
  fetchActiveHostGithubRepos,
  fetchHostConnectStatus,
  linkThisHostToConnect,
  unlinkThisHostFromConnect,
  updateThisHostConnectSettings
} from './host-calls'
import { closeSignInTab, sendSignInTab } from './web-oauth'

const CROSS_HOST_LAUNCH_KEY = 'troupe.connect.pendingLaunch.v1'

let authGeneration = 0
/** Start order of `refresh()` calls. */
let refreshSeq = 0
/**
 * Refreshes started before this are stale: a newer refresh published, or a
 * fleet mutation made what they read out of date. Independent of auth
 * generation, which only moves on sign-in, sign-out and server changes.
 */
let refreshFloor = 0

/**
 * The host write of a newly saved Connect URL, while it runs. Sign-in waits
 * for it: the desktop host only sends requests to the origin in its own
 * `connect.json`, so a sign-in started before the write lands is refused.
 */
let pendingConnectUrlSave: Promise<void> | null = null

/** The fleet refresh error on screen, so a later good refresh can clear it. */
let shownFleetError: string | null = null

/** Make every in-flight refresh stale (its fleet read predates a mutation). */
function invalidateInFlightRefreshes(): void {
  refreshFloor = refreshSeq + 1
}

export interface CrossHostLaunchIntent {
  targetHostId: string
  repoFullName: string | null
  baseBranch: string | null
  createWorktree: boolean
  promptText: string
  displayPromptText?: string
  /** Resolved conversation/note/canvas context blocks appended to the wire prompt. */
  contextBlocks?: ContentBlock[]
  configId: string | null
  createdAtMs: number
}

export const CROSS_HOST_LAUNCH_TTL_MS = 120_000

/** An expired intent is not launched; its prompt goes back to the composer instead. */
export function isCrossHostLaunchIntentExpired(
  intent: CrossHostLaunchIntent,
  nowMs: number = Date.now()
): boolean {
  return nowMs - intent.createdAtMs > CROSS_HOST_LAUNCH_TTL_MS
}

export function saveCrossHostLaunchIntent(intent: CrossHostLaunchIntent): boolean {
  try {
    if (!globalThis.sessionStorage) return false
    globalThis.sessionStorage.setItem(CROSS_HOST_LAUNCH_KEY, JSON.stringify(intent))
    return true
  } catch {
    return false
  }
}

export function takeCrossHostLaunchIntent(forHostId: string): CrossHostLaunchIntent | null {
  try {
    const raw = globalThis.sessionStorage?.getItem(CROSS_HOST_LAUNCH_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as CrossHostLaunchIntent
    if (parsed.targetHostId !== forHostId) return null
    globalThis.sessionStorage?.removeItem(CROSS_HOST_LAUNCH_KEY)
    return parsed
  } catch {
    return null
  }
}

/** The signed-in fleet has not been read for this session yet: show loading, not "no computers". */
export function isFleetLoading(
  state: Pick<TroupeConnectState, 'session' | 'fleetHosts' | 'fleetReadFor'>
): boolean {
  return (
    state.session !== null &&
    state.fleetHosts.length === 0 &&
    state.fleetReadFor !== state.session.sessionToken
  )
}

export interface TroupeConnectState {
  initialized: boolean
  loading: boolean
  linkingHost: boolean
  connectUrl: string
  meta: ConnectMetaReply | null
  session: ConnectPersistedSession | null
  entitlement: ConnectEntitlement | null
  fleetHosts: FleetHostRecord[]
  /**
   * The session token the published fleet was last read with successfully. While it
   * differs from the current session's, an empty `fleetHosts` means "not known yet".
   */
  fleetReadFor: string | null
  /**
   * Why the last published account read failed, or `null` once a read succeeds. A
   * failed read is not a missing join request: Add a computer shows this instead.
   */
  fleetError: string | null
  pendingRequests: PendingHeadlessHostRequest[]
  githubRepos: ConnectRemoteRepo[]
  hostStatus: ConnectLinkStatus | null
  /** A new Connect URL is being written to the host; sign-in waits for it. */
  savingConnectUrl: boolean
  error: string | null
  /** Web poll sign-in whose tab could not open: the GitHub start URL to open on a tap. */
  signInContinueUrl: string | null
  /**
   * A browser (poll) sign-in is waiting for GitHub. Unlike `loading`, a
   * background refresh never clears it, so Continue and Cancel stay until the
   * sign-in finishes, fails or is cancelled.
   */
  signingIn: boolean
  quotaExceeded: { plan: string; maxHosts: number; activeHosts: number; message: string } | null
  /** Target computer selected in Composer (`null` = current active host). */
  composerTargetHostId: string | null
  /** Target GitHub repo selected in Composer (`null` = current open project). */
  composerTargetRepo: ConnectRemoteRepo | null

  setConnectUrl: (url: string) => void
  /** Use the server at `url` once its sign-in metadata is read, so sign-in there never runs on the previous server's. */
  switchConnectServer: (url: string) => Promise<void>
  /** Use `url` here and save it as the host's Connect URL before sign-in. */
  saveConnectUrl: (url: string) => Promise<void>
  setComposerTargetHostId: (hostId: string | null) => void
  setComposerTargetRepo: (repo: ConnectRemoteRepo | null) => void
  clearError: () => void
  initialize: () => Promise<void>
  refresh: () => Promise<void>
  signInDevOrToken: (input: { githubToken?: string; devLogin?: string }) => Promise<boolean>
  signInViaSystemBrowser: () => Promise<boolean>
  /**
   * Web GitHub sign-in on a page Connect will not redirect back to (a
   * self-hosted `troupe-server`): the poll flow, with GitHub in `tab`, opened
   * by `openSignInTab` inside the click. With no tab, `signInContinueUrl`
   * carries the start URL for a "Continue to GitHub" link.
   */
  signInViaBrowserTab: (tab: Window | null) => Promise<boolean>
  /**
   * Stop waiting for a browser sign-in. A poll that answers later is
   * dropped; nothing on the Connect server changes.
   */
  cancelSignIn: () => void
  signOut: () => Promise<void>
  linkCurrentHost: (options?: {
    displayName?: string
    e2eeOnly?: boolean
    workspaceRoot?: string
  }) => Promise<boolean>
  unlinkCurrentHost: () => Promise<void>
  updateCurrentHostSettings: (input: {
    displayName?: string
    e2eeOnly?: boolean
    workspaceRoot?: string
    connectUrl?: string
  }) => Promise<void>
  approvePendingHost: (requestId: string, code: string) => Promise<boolean>
  removeFleetHost: (hostId: string) => Promise<void>
}

/**
 * The Connect computers to save as remote hosts. On desktop the host switcher
 * already lists this computer as "This computer", so this host's own Connect
 * record is never saved as a remote host: it would list this PC twice and
 * route it to itself through the relay (#2840). A web page served by a host
 * skips that host too: the page reaches it over its own origin. The hosted
 * web app has no page host and saves every computer.
 */
export function fleetHostsToSave(
  hosts: readonly FleetHostRecord[],
  thisHostId: string | null
): FleetHostRecord[] {
  return thisHostId ? hosts.filter((h) => h.hostId !== thisHostId) : [...hosts]
}

async function syncFleetIntoSavedHosts(
  hosts: readonly FleetHostRecord[],
  thisHostId: string | null
): Promise<void> {
  const store = savedHostsStore()
  const now = Date.now()
  for (const h of fleetHostsToSave(hosts, thisHostId)) {
    try {
      await store.upsertHost(
        {
          id: h.hostId,
          displayName: h.displayName,
          publicSpki: h.publicSpki,
          generation: 1
        },
        h.routes,
        now
      )
    } catch {
      // Ignore pinned key mismatch on stale entries; surfaced at connect time.
    }
  }
}

/**
 * Record a failed GitHub sign-in in `termul.log` (#2806). Only the Connect
 * origin, the error name, code, HTTP status and message are logged, never the
 * poll secret, start ticket or a token.
 */
function logSignInFailure(connectUrl: string, stage: string, err: unknown): void {
  const code = (err as { code?: unknown } | null)?.code
  const status = (err as { status?: unknown } | null)?.status
  const name = err instanceof Error ? err.name : typeof err
  // A URL in the message (an opener error quoting the start URL) keeps its
  // origin and path only: its query carries the one-time start ticket.
  const message = (err instanceof Error ? err.message : String(err))
    .replace(/(https?:\/\/[^\s?#]*)[?#]\S*/g, '$1')
    .slice(0, 300)
  const parts = [
    name,
    typeof code === 'string' ? code : null,
    typeof status === 'number' ? `HTTP ${status}` : null
  ].filter(Boolean)
  void logFrontendError({
    level: 'warn',
    source: 'troupe-connect.signIn',
    message: `Troupe Connect GitHub sign-in via ${normalizeConnectServerUrl(connectUrl)} failed at ${stage} (${parts.join(', ')}): ${message}`
  })
}

function extractErrorState(err: unknown): {
  error: string
  quotaExceeded: TroupeConnectState['quotaExceeded']
} {
  const code = (err as { code?: string } | null)?.code
  const msg = err instanceof Error ? err.message : String(err)
  if (code === 'HOST_LIMIT_EXCEEDED') {
    const details = (err as ConnectApiError).details
    return {
      error: msg,
      quotaExceeded: {
        plan: typeof details?.plan === 'string' ? details.plan : 'free',
        maxHosts: typeof details?.maxHosts === 'number' ? details.maxHosts : 3,
        activeHosts: typeof details?.activeHosts === 'number' ? details.activeHosts : 3,
        message: msg
      }
    }
  }
  return { error: msg, quotaExceeded: null }
}

/**
 * A sign-in succeeded only if its session is still the store's once the
 * follow-up refresh returns: sign-out, a server change or a refused refresh
 * during it took the session away.
 */
function ownsSession(gen: number, session: ConnectPersistedSession): boolean {
  return (
    gen === authGeneration &&
    useTroupeConnectStore.getState().session?.sessionToken === session.sessionToken
  )
}

/**
 * GitHub sign-in through the poll flow: ask Connect for a poll, hand its start
 * URL to `open` (the system browser, or a browser tab on web), then poll until
 * the session arrives.
 */
async function runPollSignIn(
  set: StoreApi<TroupeConnectState>['setState'],
  get: StoreApi<TroupeConnectState>['getState'],
  open: (startUrl: string) => Promise<'opened' | { error: string }>
): Promise<boolean> {
  // Claim the attempt before waiting on a Connect URL save, so a Cancel (or a
  // closed setup flow) during that wait stops it.
  const gen = ++authGeneration
  set({
    loading: true,
    signingIn: true,
    error: null,
    quotaExceeded: null,
    signInContinueUrl: null
  })
  if (pendingConnectUrlSave) await pendingConnectUrlSave
  if (gen !== authGeneration) return false
  const connectUrl = get().connectUrl
  try {
    const { pollId, pollSecret, startUrl } = await startDesktopGithubSignInPoll(connectUrl)
    if (gen !== authGeneration) return false
    const opened = await open(startUrl)
    if (opened !== 'opened') {
      logSignInFailure(connectUrl, 'open browser', new Error(opened.error))
      if (gen === authGeneration) {
        set({ loading: false, signingIn: false, error: opened.error, signInContinueUrl: null })
      }
      return false
    }
    const { session, entitlement } = await pollDesktopGithubSignIn(connectUrl, pollId, pollSecret)
    if (gen !== authGeneration) {
      savePersistedConnectSession(get().session)
      return false
    }
    set({ session, entitlement, loading: false, signingIn: false, signInContinueUrl: null })
    await get().refresh()
    return ownsSession(gen, session)
  } catch (err) {
    logSignInFailure(connectUrl, 'sign-in', err)
    if (gen === authGeneration) {
      set({ loading: false, signingIn: false, signInContinueUrl: null, ...extractErrorState(err) })
    }
    return false
  }
}

export const useTroupeConnectStore = create<TroupeConnectState>((set, get) => ({
  initialized: false,
  loading: false,
  linkingHost: false,
  connectUrl: normalizeConnectServerUrl(DEFAULT_CONNECT_URL),
  meta: null,
  session: null,
  entitlement: null,
  fleetHosts: [],
  fleetReadFor: null,
  fleetError: null,
  pendingRequests: [],
  githubRepos: [],
  hostStatus: null,
  savingConnectUrl: false,
  error: null,
  signInContinueUrl: null,
  signingIn: false,
  quotaExceeded: null,
  composerTargetHostId: null,
  composerTargetRepo: null,

  setConnectUrl: (url) => {
    const normalized = normalizeConnectServerUrl(url)
    const prevUrl = get().connectUrl
    const session = get().session
    if ((session && session.connectUrl !== normalized) || prevUrl !== normalized) {
      ++authGeneration
      savePersistedConnectSession(null)
      set({
        loading: false,
        signingIn: false,
        signInContinueUrl: null,
        connectUrl: normalized,
        // The metadata (sign-in route, dev auth) was the previous server's.
        meta: prevUrl === normalized ? get().meta : null,
        session: null,
        entitlement: null,
        fleetHosts: [],
        pendingRequests: [],
        githubRepos: [],
        error: null,
        quotaExceeded: null,
        composerTargetHostId: null,
        composerTargetRepo: null
      })
      return
    }
    set({ connectUrl: normalized })
  },

  switchConnectServer: async (url) => {
    const normalized = normalizeConnectServerUrl(url)
    const meta = await fetchConnectMeta(normalized).catch(() => null)
    get().setConnectUrl(normalized)
    set({ meta })
  },

  saveConnectUrl: async (url) => {
    // Without a host status at Save the host may still take the write (it was
    // only unreadable), so write anyway and stay quiet if it is refused.
    const hostKnown = get().hostStatus !== null
    get().setConnectUrl(url)
    set({ savingConnectUrl: true })
    const save = (async () => {
      try {
        const status = await updateThisHostConnectSettings({ connectUrl: url })
        set({ hostStatus: status })
      } catch (err) {
        if (hostKnown) {
          set(extractErrorState(err))
        } else {
          void logFrontendError({
            level: 'warn',
            source: 'troupe-connect.saveConnectUrl',
            message: `Saving the Troupe Connect server ${normalizeConnectServerUrl(url)} on this computer failed: ${err instanceof Error ? err.message : String(err)}`
          })
        }
      }
    })()
    pendingConnectUrlSave = save
    try {
      await save
    } finally {
      if (pendingConnectUrlSave === save) {
        pendingConnectUrlSave = null
        set({ savingConnectUrl: false })
      }
    }
    await get().refresh()
  },

  setComposerTargetHostId: (hostId) => set({ composerTargetHostId: hostId }),
  setComposerTargetRepo: (repo) => set({ composerTargetRepo: repo }),
  clearError: () => set({ error: null, quotaExceeded: null }),

  initialize: async () => {
    if (get().initialized) {
      await get().refresh()
      return
    }
    const fromHash = consumeConnectSessionFragment()
    const persisted = fromHash ?? loadPersistedConnectSession()
    set({
      initialized: true,
      session: persisted,
      connectUrl: persisted?.connectUrl ?? get().connectUrl
    })
    await get().refresh()
  },

  refresh: async () => {
    const gen = authGeneration
    const seq = ++refreshSeq
    const storeSessionAtStart = get().session
    const session = storeSessionAtStart ?? loadPersistedConnectSession()
    const tokenAtStart = storeSessionAtStart
      ? storeSessionAtStart.sessionToken
      : (session?.sessionToken ?? null)
    const hadStoreSessionAtStart = storeSessionAtStart !== null
    const isStale = (): boolean => {
      if (gen !== authGeneration) return true
      if (seq < refreshFloor) return true
      const currentToken = get().session?.sessionToken ?? null
      if (hadStoreSessionAtStart) return currentToken !== tokenAtStart
      return currentToken !== null && currentToken !== tokenAtStart
    }

    set({ loading: true })
    const currentUrl = get().connectUrl

    const [meta, hostStatus, hostRepos] = await Promise.all([
      fetchConnectMeta(session?.connectUrl ?? currentUrl).catch(() => null),
      fetchHostConnectStatus().catch(() => null),
      fetchActiveHostGithubRepos().catch(() => null)
    ])

    if (isStale()) return

    let fleetHosts: FleetHostRecord[] = get().fleetHosts
    let pendingRequests: PendingHeadlessHostRequest[] = []
    let entitlement: ConnectEntitlement | null = get().entitlement
    let updatedSession = session
    let remoteRepos: ConnectRemoteRepo[] = []
    let unauthorized = false
    let fleetError: string | null = null

    if (session) {
      try {
        const [fleet, repos] = await Promise.all([
          fetchConnectFleet(session),
          fetchConnectGithubRepos(session).catch(() => [])
        ])
        if (isStale()) return
        fleetHosts = fleet.hosts
        pendingRequests = fleet.pendingRequests
        entitlement = fleet.entitlement
        remoteRepos = repos
        updatedSession = {
          ...session,
          issuerPublicSpki: fleet.issuerPublicSpki,
          user: fleet.user
        }
        savePersistedConnectSession(updatedSession)
        await syncFleetIntoSavedHosts(
          fleet.hosts,
          isTauriContext()
            ? getActiveHostId() === 'local'
              ? (hostStatus?.hostId ?? null)
              : null
            : getPageHostId()
        )
        if (isStale()) return
      } catch (err) {
        if (isStale()) return
        if ((err as { code?: string } | null)?.code === 'UNAUTHORIZED') {
          unauthorized = true
          savePersistedConnectSession(null)
          updatedSession = null
          fleetHosts = []
          entitlement = null
        } else {
          // Say the list could not be refreshed (a reply over the size cap,
          // a network error) instead of leaving it silently stale.
          fleetError = `Could not refresh your computers: ${extractErrorState(err).error}`
        }
      }
    } else {
      fleetHosts = []
      entitlement = null
    }

    if (isStale()) return

    // Merge Connect GitHub repos with any local host repos so the picker works
    // both signed-in and local-only.
    const mergedMap = new Map<string, ConnectRemoteRepo>()
    for (const r of remoteRepos) {
      mergedMap.set(r.fullName.toLowerCase(), r)
    }
    if (hostRepos?.repos) {
      for (const hr of hostRepos.repos) {
        const key = hr.fullName.toLowerCase()
        if (!mergedMap.has(key)) {
          mergedMap.set(key, {
            fullName: hr.fullName,
            owner: hr.owner,
            name: hr.name,
            defaultBranch: hr.defaultBranch,
            private: hr.isPrivate,
            description: hr.description
          })
        }
      }
    }

    const currentTargetHostId = get().composerTargetHostId
    const nextComposerTargetHostId =
      unauthorized ||
      (currentTargetHostId !== null && !fleetHosts.some((h) => h.hostId === currentTargetHostId))
        ? null
        : currentTargetHostId
    const nextComposerTargetRepo = unauthorized ? null : get().composerTargetRepo

    // This is now the newest published fleet; older in-flight reads are stale.
    refreshFloor = Math.max(refreshFloor, seq)
    const currentError = get().error
    const nextError =
      fleetError ??
      (shownFleetError !== null && currentError === shownFleetError ? null : currentError)
    shownFleetError = fleetError
    set({
      error: nextError,
      loading: false,
      meta,
      hostStatus,
      session: updatedSession,
      entitlement,
      fleetHosts,
      // A failed read leaves the list unknown: the lobby keeps its loading row (beside the
      // error) rather than "No computers linked yet" until a read succeeds.
      fleetReadFor:
        fleetError === null ? (updatedSession?.sessionToken ?? null) : get().fleetReadFor,
      fleetError,
      pendingRequests,
      githubRepos: [...mergedMap.values()],
      composerTargetHostId: nextComposerTargetHostId,
      composerTargetRepo: nextComposerTargetRepo
    })
  },

  signInDevOrToken: async (input) => {
    if (pendingConnectUrlSave) await pendingConnectUrlSave
    const gen = ++authGeneration
    set({
      loading: true,
      signingIn: false,
      signInContinueUrl: null,
      error: null,
      quotaExceeded: null
    })
    try {
      const { session, entitlement } = await signInWithTokenOrDev(get().connectUrl, input)
      if (gen !== authGeneration) {
        savePersistedConnectSession(get().session)
        return false
      }
      set({ session, entitlement, loading: false })
      await get().refresh()
      return ownsSession(gen, session)
    } catch (err) {
      if (gen === authGeneration) {
        set({ loading: false, ...extractErrorState(err) })
      }
      return false
    }
  },

  signInViaSystemBrowser: () =>
    runPollSignIn(set, get, async (startUrl) => {
      const opened = await openerApi.openUrlWithSystemBrowser(startUrl)
      return opened.success ? 'opened' : { error: opened.error || 'opener failed' }
    }),

  signInViaBrowserTab: (tab) => {
    void logFrontendError({
      level: 'info',
      source: 'troupe-connect.signIn',
      message: `web GitHub sign-in uses the poll flow (tab ${tab ? 'opened' : 'blocked'})`
    })
    let sent = false
    return runPollSignIn(set, get, async (startUrl) => {
      sent = sendSignInTab(tab, startUrl)
      if (sent) return 'opened'
      // No tab (the browser blocked it, or the user closed it): a second
      // tap on "Continue to GitHub" opens it inside a user gesture.
      void logFrontendError({
        level: 'info',
        source: 'troupe-connect.signIn',
        message: 'sign-in tab unavailable; offering Continue to GitHub'
      })
      set({ signInContinueUrl: startUrl })
      return 'opened'
    }).finally(() => {
      // A blank tab left by a sign-in that never reached GitHub goes away.
      if (!sent) closeSignInTab(tab)
    })
  },

  cancelSignIn: () => {
    if (get().session) return
    ++authGeneration
    set({ loading: false, signingIn: false, signInContinueUrl: null })
    void logFrontendError({
      level: 'info',
      source: 'troupe-connect.signIn',
      message: 'Troupe Connect GitHub sign-in cancelled before it finished'
    })
  },

  signOut: async () => {
    ++authGeneration
    // The account's repositories leave the Composer picker now; the refresh
    // below brings back the ones the active host provides on its own.
    set({
      loading: false,
      signingIn: false,
      signInContinueUrl: null,
      session: null,
      entitlement: null,
      fleetHosts: [],
      pendingRequests: [],
      githubRepos: [],
      quotaExceeded: null,
      error: null,
      composerTargetHostId: null,
      composerTargetRepo: null
    })
    // The logout request clears the stored session before its first await,
    // so the refresh already reads the signed-out state.
    await Promise.all([signOutFromConnect(), get().refresh()])
  },

  linkCurrentHost: async (options) => {
    const session = get().session
    if (!session) {
      set({ error: 'Sign in with GitHub first to link this computer.' })
      return false
    }
    set({ linkingHost: true, error: null, quotaExceeded: null })
    try {
      const status = await linkThisHostToConnect({
        sessionToken: session.sessionToken,
        connectUrl: session.connectUrl,
        displayName: options?.displayName,
        e2eeOnly: options?.e2eeOnly,
        workspaceRoot: options?.workspaceRoot
      })
      set({ hostStatus: status, linkingHost: false })
      await get().refresh()
      return true
    } catch (err) {
      set({ linkingHost: false, ...extractErrorState(err) })
      return false
    }
  },

  unlinkCurrentHost: async () => {
    set({ linkingHost: true, error: null })
    try {
      const status = await unlinkThisHostFromConnect()
      set({ hostStatus: status, linkingHost: false })
      await get().refresh()
    } catch (err) {
      set({ linkingHost: false, ...extractErrorState(err) })
    }
  },

  updateCurrentHostSettings: async (input) => {
    set({ error: null })
    try {
      const status = await updateThisHostConnectSettings(input)
      set({ hostStatus: status })
      await get().refresh()
    } catch (err) {
      set(extractErrorState(err))
    }
  },

  approvePendingHost: async (requestId, code) => {
    const session = get().session
    if (!session) return false
    set({ error: null, quotaExceeded: null })
    try {
      await approveHeadlessHostRequest(session, requestId, code)
      await get().refresh()
      return true
    } catch (err) {
      set(extractErrorState(err))
      return false
    }
  },

  removeFleetHost: async (hostId) => {
    const session = get().session
    if (!session) return
    try {
      await deleteConnectFleetHost(session, hostId)
      invalidateInFlightRefreshes()
      const nextHosts = get().fleetHosts.filter((h) => h.hostId !== hostId)
      const currentTarget = get().composerTargetHostId
      set({
        fleetHosts: nextHosts,
        composerTargetHostId:
          currentTarget !== null && !nextHosts.some((h) => h.hostId === currentTarget)
            ? null
            : currentTarget
      })
      await get().refresh()
    } catch (err) {
      set(extractErrorState(err))
    }
  }
}))
