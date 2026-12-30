import { withDesktopRemoteLock } from '@/hooks/use-host-remote-writes'
import { useServerAdmitsRemoteWrites } from '@/hooks/use-server-admits-remote-writes'
import { useServerRemotePolicy } from '@/hooks/use-server-remote-policy'
import { logFrontendError } from '@/lib/log-api'
import { remoteServerApi } from '@/lib/tauri-remote-api'
import { isTauriContext, type ServerRemotePolicy } from '@/lib/tauri-runtime'
import { buildGithubOAuthStartUrl } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import {
  currentPageSignInRoute,
  DEFAULT_APP_PUBLIC_URL,
  openSignInTab
} from '@/lib/troupe-connect/web-oauth'
import { useRemoteStatus, useRemoteStatusStore } from '@/stores/remote-status-store'

const DEFAULT_DEV_LOGIN = 'gnoviawan'

/** This computer's remote-access facts, shared by the popover and the setup flow. */
export interface RemoteAccessSummary {
  isDesktop: boolean
  /** The one name (spec section 5.1). */
  name: string
  signedIn: boolean
  linked: boolean
  relayConnected: boolean
  /** Linked, but Troupe Connect no longer has a record of this computer. */
  linkLost: boolean
  e2eeOnly: boolean
  login: string | null
  hostId: string | null
  remotePolicy: ServerRemotePolicy
  adminOff: boolean
  /** The account is at its computer limit and this computer isn't linked. */
  limit: { n: number; max: number } | null
  /** Desktop: the running web address, if any. Web: `null` (the page owns it). */
  webUrl: string | null
  /** `https://app.usetroupe.dev`, or the Connect server's own app address. */
  appUrl: string
  /** `{appUrl}/c/{hostId}` while linked. */
  hostLink: string | null
  /** This browser may make changes (web); always true on desktop. */
  admitsWrites: boolean
}

function stripFragment(url: string | null | undefined): string | null {
  return url ? url.split('#')[0] || null : null
}

export function useRemoteAccessSummary(): RemoteAccessSummary {
  const isDesktop = isTauriContext()
  const { session, hostStatus, meta, entitlement, fleetHosts, quotaExceeded } =
    useTroupeConnectStore()
  const remoteStatus = useRemoteStatus()
  const serverPolicy = useServerRemotePolicy()
  const admitsWrites = useServerAdmitsRemoteWrites()
  const remotePolicy: ServerRemotePolicy = isDesktop
    ? (remoteStatus?.remotePolicy ?? 'unresolved')
    : serverPolicy

  const signedIn = session !== null
  const linked = Boolean(hostStatus?.linked)
  const maxHosts = entitlement?.maxHosts ?? meta?.defaultMaxHosts ?? 3
  const activeHosts = entitlement?.activeHosts ?? fleetHosts.length
  const limit =
    quotaExceeded !== null
      ? { n: quotaExceeded.activeHosts, max: quotaExceeded.maxHosts }
      : signedIn && !linked && entitlement && activeHosts >= maxHosts
        ? { n: activeHosts, max: maxHosts }
        : null
  const appUrl = (meta?.appPublicUrl || DEFAULT_APP_PUBLIC_URL).replace(/\/+$/, '')
  const hostId = hostStatus?.hostId || null

  return {
    isDesktop,
    name: hostStatus?.displayName?.trim() || 'This computer',
    signedIn,
    linked,
    relayConnected: Boolean(hostStatus?.relayConnected),
    linkLost: Boolean(hostStatus?.linkLost),
    e2eeOnly: Boolean(hostStatus?.e2eeOnly),
    login: session?.user?.githubLogin ?? hostStatus?.githubLogin ?? null,
    hostId,
    remotePolicy,
    adminOff: remotePolicy === 'off',
    limit,
    webUrl: isDesktop && remoteStatus?.running ? stripFragment(remoteStatus.tunnelUrl) : null,
    appUrl,
    hostLink: linked && hostId ? `${appUrl}/c/${hostId}` : null,
    admitsWrites: isDesktop || admitsWrites
  }
}

/**
 * Start a GitHub sign-in for Troupe Connect: the dev login when the server
 * allows it, the system browser on desktop, a redirect on web pages Connect
 * redirects back to (the app address, loopback dev), else the poll flow in a
 * new tab. `beforeLeave` runs before a web redirect leaves the page. Call it
 * from the click handler itself: the new tab needs the click's gesture.
 */
export function startRemoteAccessSignIn(
  options: { devLogin?: string; beforeLeave?: () => void; source?: string } = {}
): void {
  const connect = useTroupeConnectStore.getState()
  void logFrontendError({
    level: 'info',
    source: 'RemoteAccessSettings',
    message: `sign-in started from ${options.source ?? 'Remote access'}`
  })
  if (connect.meta?.devAuthEnabled) {
    void connect.signInDevOrToken({ devLogin: options.devLogin?.trim() || DEFAULT_DEV_LOGIN })
    return
  }
  if (isTauriContext()) {
    void connect.signInViaSystemBrowser()
    return
  }
  if (currentPageSignInRoute(connect.meta) === 'poll') {
    // Connect would send the session to the app address, not back here (a
    // self-hosted server): GitHub opens in a new tab, opened now while the
    // click's gesture lasts, and this page polls for the session.
    void connect.signInViaBrowserTab(openSignInTab())
    return
  }
  try {
    const url = buildGithubOAuthStartUrl(connect.connectUrl)
    options.beforeLeave?.()
    window.location.assign(url)
  } catch (err) {
    // The issuer could not be kept across the redirect: stay here and say so.
    useTroupeConnectStore.setState({
      error: err instanceof Error ? err.message : String(err),
      quotaExceeded: null
    })
  }
}

/**
 * Desktop setup: start remote access when it is off, so the Troupe Connect
 * relay (which runs with it) comes up and a phone can reach this computer.
 * It starts with the saved web address and the write level setup chose; the
 * host refuses it under an administrator "off" policy. Running: nothing.
 */
export function startDesktopRemoteForSetup(allowWrites: boolean): Promise<void> {
  return withDesktopRemoteLock(async () => {
    const store = useRemoteStatusStore.getState()
    if (store.status?.running) return
    void logFrontendError({
      level: 'info',
      source: 'RemoteAccessSetup',
      message: `setup starts remote access (allowWrites=${allowWrites})`
    })
    const started = await remoteServerApi.start({ allowWrites })
    if (!started.success) throw new Error(started.error)
    store.setAllowWritesChoice(allowWrites)
    store.setStatus(started.data)
  })
}
