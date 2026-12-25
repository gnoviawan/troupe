import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  fetchConnectFleet: vi.fn(),
  fetchConnectGithubRepos: vi.fn(),
  fetchConnectMeta: vi.fn(),
  signInWithTokenOrDev: vi.fn(),
  signOutFromConnect: vi.fn(),
  deleteConnectFleetHost: vi.fn(),
  fetchActiveHostGithubRepos: vi.fn(),
  fetchHostConnectStatus: vi.fn(),
  updateThisHostConnectSettings: vi.fn(),
  startDesktopGithubSignInPoll: vi.fn(),
  pollDesktopGithubSignIn: vi.fn(),
  openUrlWithSystemBrowser: vi.fn(),
  logFrontendError: vi.fn(async () => {}),
  upsertHost: vi.fn(async () => {}),
  tauri: { current: false }
}))

vi.mock('@/lib/log-api', () => ({ logFrontendError: mocks.logFrontendError }))
vi.mock('@/lib/tauri-opener-api', () => ({
  openerApi: { openUrlWithSystemBrowser: mocks.openUrlWithSystemBrowser }
}))
vi.mock('@/lib/saved-hosts', () => ({
  savedHostsStore: () => ({ upsertHost: mocks.upsertHost, hostsOffAccount: async () => [] })
}))
vi.mock('@/lib/tauri-runtime', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/tauri-runtime')>()),
  isTauriContext: () => mocks.tauri.current
}))
vi.mock('./client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./client')>()),
  fetchConnectFleet: mocks.fetchConnectFleet,
  fetchConnectGithubRepos: mocks.fetchConnectGithubRepos,
  fetchConnectMeta: mocks.fetchConnectMeta,
  signInWithTokenOrDev: mocks.signInWithTokenOrDev,
  signOutFromConnect: mocks.signOutFromConnect,
  deleteConnectFleetHost: mocks.deleteConnectFleetHost,
  startDesktopGithubSignInPoll: mocks.startDesktopGithubSignInPoll,
  pollDesktopGithubSignIn: mocks.pollDesktopGithubSignIn
}))
vi.mock('./host-calls', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./host-calls')>()),
  fetchActiveHostGithubRepos: mocks.fetchActiveHostGithubRepos,
  fetchHostConnectStatus: mocks.fetchHostConnectStatus,
  updateThisHostConnectSettings: mocks.updateThisHostConnectSettings
}))

import { __resetPageHostForTesting, notePageOriginHandshake } from '@/lib/page-host'
import type { ConnectPersistedSession, FleetHostRecord } from './client'
import { ConnectApiError, savePersistedConnectSession } from './client'
import { useTroupeConnectStore } from './store'

const session: ConnectPersistedSession = {
  connectUrl: 'https://connect.example.test',
  sessionToken: 'tcs_1',
  issuerPublicSpki: '',
  user: null
}
const entitlement = { plan: 'free', maxHosts: 3, activeHosts: 1 }

function host(hostId: string): FleetHostRecord {
  return {
    hostId,
    displayName: hostId,
    publicSpki: '',
    e2eeOnly: false,
    online: true,
    relayConnected: true,
    lastSeenAtMs: 0,
    managedHostname: null,
    routes: [],
    repos: []
  }
}

function fleet(hosts: FleetHostRecord[]) {
  return { user: null, entitlement, issuerPublicSpki: '', hosts, pendingRequests: [] }
}

function deferred<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((r) => {
    resolve = r
  })
  return { promise, resolve }
}

const connectRepo = {
  fullName: 'me/private-thing',
  owner: 'me',
  name: 'private-thing',
  defaultBranch: 'main',
  private: true
}
const hostRepo = {
  fullName: 'acme/on-host',
  owner: 'acme',
  name: 'on-host',
  defaultBranch: 'main',
  isPrivate: false,
  description: null
}

beforeEach(() => {
  vi.clearAllMocks()
  mocks.tauri.current = false
  mocks.fetchConnectMeta.mockResolvedValue(null)
  mocks.fetchHostConnectStatus.mockResolvedValue(null)
  mocks.fetchActiveHostGithubRepos.mockResolvedValue(null)
  mocks.fetchConnectGithubRepos.mockResolvedValue([])
  mocks.fetchConnectFleet.mockResolvedValue(fleet([]))
  mocks.signOutFromConnect.mockImplementation(async () => savePersistedConnectSession(null))
  useTroupeConnectStore.setState({
    session: null,
    entitlement: null,
    fleetHosts: [],
    githubRepos: [],
    composerTargetHostId: null,
    composerTargetRepo: null,
    hostStatus: null,
    savingConnectUrl: false,
    error: null
  })
})

afterEach(() => {
  savePersistedConnectSession(null)
  __resetPageHostForTesting()
  vi.unstubAllEnvs()
})

describe('troupe connect store', () => {
  it('never saves this desktop computer as a remote host (#2840)', async () => {
    mocks.tauri.current = true
    mocks.fetchHostConnectStatus.mockResolvedValue({ hostId: 'this-pc', linked: true })
    mocks.fetchConnectFleet.mockResolvedValue(fleet([host('this-pc'), host('other')]))
    useTroupeConnectStore.setState({ session })
    await useTroupeConnectStore.getState().refresh()
    const saved = mocks.upsertHost.mock.calls.map((call) => (call as unknown[])[0])
    expect(saved).toEqual([expect.objectContaining({ id: 'other' })])
  })

  it('still saves every Connect computer in a browser, which has no This computer row', async () => {
    mocks.fetchHostConnectStatus.mockResolvedValue({ hostId: 'this-pc', linked: true })
    mocks.fetchConnectFleet.mockResolvedValue(fleet([host('this-pc'), host('other')]))
    useTroupeConnectStore.setState({ session })
    await useTroupeConnectStore.getState().refresh()
    expect(mocks.upsertHost).toHaveBeenCalledTimes(2)
  })

  it('never saves the host that served this web page as a remote host', async () => {
    const pageWs = `${window.location.origin.replace(/^http/, 'ws')}/ws`
    notePageOriginHandshake(pageWs, 'this-host')
    mocks.fetchConnectFleet.mockResolvedValue(fleet([host('this-host'), host('other')]))
    useTroupeConnectStore.setState({ session })
    await useTroupeConnectStore.getState().refresh()
    const saved = mocks.upsertHost.mock.calls.map((call) => (call as unknown[])[0])
    expect(saved).toEqual([expect.objectContaining({ id: 'other' })])
  })

  it('the hosted web app has no page host and saves every Connect computer', async () => {
    vi.stubEnv('VITE_TROUPE_HOSTED_WEB', 'true')
    notePageOriginHandshake(`${window.location.origin.replace(/^http/, 'ws')}/ws`, 'this-host')
    mocks.fetchConnectFleet.mockResolvedValue(fleet([host('this-host'), host('other')]))
    useTroupeConnectStore.setState({ session })
    await useTroupeConnectStore.getState().refresh()
    expect(mocks.upsertHost).toHaveBeenCalledTimes(2)
  })

  it('reads only the computers in the background and leaves the rest of the screen alone (#3461)', async () => {
    const status = { hostId: 'this-pc', linked: true } as never
    useTroupeConnectStore.setState({ session, githubRepos: [connectRepo], loading: false })
    const read = deferred<ReturnType<typeof fleet>>()
    mocks.fetchConnectFleet.mockReturnValueOnce(read.promise)

    const reading = useTroupeConnectStore.getState().refresh({ background: true })
    await vi.waitFor(() => expect(mocks.fetchConnectFleet).toHaveBeenCalled())
    expect(useTroupeConnectStore.getState().loading).toBe(false)
    useTroupeConnectStore.setState({ hostStatus: status })
    read.resolve(fleet([host('a')]))
    await reading

    const state = useTroupeConnectStore.getState()
    expect(state.fleetHosts.map((h) => h.hostId)).toEqual(['a'])
    expect(state.hostStatus).toBe(status)
    expect(state.githubRepos).toEqual([connectRepo])
    expect(mocks.fetchConnectGithubRepos).not.toHaveBeenCalled()
  })

  it('shows no error when a background read fails', async () => {
    useTroupeConnectStore.setState({ session, fleetHosts: [host('a')], loading: false })
    mocks.fetchConnectFleet.mockRejectedValueOnce(new Error('offline'))

    await useTroupeConnectStore.getState().refresh({ background: true })

    expect(useTroupeConnectStore.getState().error).toBeNull()
    expect(useTroupeConnectStore.getState().fleetHosts.map((h) => h.hostId)).toEqual(['a'])
  })

  it('reports a failed sign-in when the user signs out during the post-login refresh', async () => {
    mocks.signInWithTokenOrDev.mockResolvedValue({ session, entitlement })
    const fleetRead = deferred<ReturnType<typeof fleet>>()
    mocks.fetchConnectFleet.mockReturnValueOnce(fleetRead.promise)

    const signingIn = useTroupeConnectStore.getState().signInDevOrToken({ devLogin: 'me' })
    await vi.waitFor(() => expect(mocks.fetchConnectFleet).toHaveBeenCalled())
    await useTroupeConnectStore.getState().signOut()
    fleetRead.resolve(fleet([]))

    await expect(signingIn).resolves.toBe(false)
    expect(useTroupeConnectStore.getState().session).toBeNull()
  })

  it('does not let an older refresh put a removed computer back', async () => {
    useTroupeConnectStore.setState({ session, fleetHosts: [host('a'), host('b')] })
    const olderRepos = deferred<[]>()
    mocks.fetchConnectFleet.mockResolvedValueOnce(fleet([host('a'), host('b')]))
    mocks.fetchConnectGithubRepos.mockReturnValueOnce(olderRepos.promise)

    const older = useTroupeConnectStore.getState().refresh()
    await vi.waitFor(() => expect(mocks.fetchConnectGithubRepos).toHaveBeenCalled())

    mocks.deleteConnectFleetHost.mockResolvedValue(undefined)
    mocks.fetchConnectFleet.mockResolvedValueOnce(fleet([host('a')]))
    await useTroupeConnectStore.getState().removeFleetHost('b')
    expect(useTroupeConnectStore.getState().fleetHosts.map((h) => h.hostId)).toEqual(['a'])

    olderRepos.resolve([])
    await older
    expect(useTroupeConnectStore.getState().fleetHosts.map((h) => h.hostId)).toEqual(['a'])
  })

  it("removes the account's repositories from Composer on sign-out, keeping the host's", async () => {
    useTroupeConnectStore.setState({
      session,
      githubRepos: [connectRepo, { ...hostRepo, private: false }]
    })
    mocks.fetchActiveHostGithubRepos.mockResolvedValue({ repos: [hostRepo] })

    await useTroupeConnectStore.getState().signOut()

    expect(useTroupeConnectStore.getState().githubRepos.map((r) => r.fullName)).toEqual([
      'acme/on-host'
    ])
  })

  it("brings back the host's repositories while the logout request is still out", async () => {
    useTroupeConnectStore.setState({ session, githubRepos: [connectRepo] })
    mocks.fetchActiveHostGithubRepos.mockResolvedValue({ repos: [hostRepo] })
    const logout = deferred<void>()
    mocks.signOutFromConnect.mockImplementationOnce(() => {
      savePersistedConnectSession(null)
      return logout.promise
    })

    const signingOut = useTroupeConnectStore.getState().signOut()
    await vi.waitFor(() =>
      expect(useTroupeConnectStore.getState().githubRepos.map((r) => r.fullName)).toEqual([
        'acme/on-host'
      ])
    )
    logout.resolve()
    await signingOut
  })

  it('logs a failed system-browser sign-in without secrets', async () => {
    mocks.startDesktopGithubSignInPoll.mockRejectedValueOnce(new TypeError('Failed to fetch'))

    await expect(useTroupeConnectStore.getState().signInViaSystemBrowser()).resolves.toBe(false)

    expect(useTroupeConnectStore.getState().error).toBe('Failed to fetch')
    expect(mocks.openUrlWithSystemBrowser).not.toHaveBeenCalled()
    expect(mocks.logFrontendError).toHaveBeenCalledWith(
      expect.objectContaining({
        level: 'warn',
        source: 'troupe-connect.signIn',
        message: expect.stringContaining('Failed to fetch')
      })
    )
  })

  it('logs when the system browser does not open, without the sign-in URL', async () => {
    mocks.startDesktopGithubSignInPoll.mockResolvedValueOnce({
      pollId: 'p1',
      pollSecret: 'poll-secret-value',
      startUrl: 'https://connect.example.test/v1/auth/github/start?poll_ticket=ticket-value',
      expiresAtMs: 1
    })
    mocks.openUrlWithSystemBrowser.mockResolvedValueOnce({
      success: false,
      error:
        'failed to open https://connect.example.test/v1/auth/github/start?poll_ticket=ticket-value'
    })

    await expect(useTroupeConnectStore.getState().signInViaSystemBrowser()).resolves.toBe(false)

    expect(mocks.logFrontendError).toHaveBeenCalledTimes(1)
    const logged = JSON.stringify(mocks.logFrontendError.mock.calls[0])
    expect(logged).toContain('troupe-connect.signIn')
    expect(logged).not.toContain('poll-secret-value')
    expect(logged).not.toContain('ticket-value')
  })

  it('shows a failed fleet refresh instead of keeping a stale list silently', async () => {
    useTroupeConnectStore.setState({ session, fleetHosts: [host('a')] })
    mocks.fetchConnectFleet.mockRejectedValueOnce(
      new ConnectApiError('Troupe Connect reply is too large', 'CONNECT_HTTP_RESPONSE_TOO_LARGE')
    )

    await useTroupeConnectStore.getState().refresh()

    expect(useTroupeConnectStore.getState().error).toBe(
      'Could not refresh your computers: Troupe Connect reply is too large'
    )
    // The next good refresh clears it.
    mocks.fetchConnectFleet.mockResolvedValueOnce(fleet([host('a')]))
    await useTroupeConnectStore.getState().refresh()
    expect(useTroupeConnectStore.getState().error).toBeNull()
  })

  it('makes sign-in wait until the host has saved a new Connect URL', async () => {
    const selfHosted = 'https://connect.self.test:8443'
    useTroupeConnectStore.setState({ hostStatus: { linked: false } as never })
    const write = deferred<never>()
    mocks.updateThisHostConnectSettings.mockReturnValueOnce(write.promise)
    mocks.startDesktopGithubSignInPoll.mockRejectedValueOnce(new Error('stop here'))

    const saving = useTroupeConnectStore.getState().saveConnectUrl(selfHosted)
    expect(useTroupeConnectStore.getState().savingConnectUrl).toBe(true)
    const signingIn = useTroupeConnectStore.getState().signInViaSystemBrowser()
    await new Promise((r) => setTimeout(r, 10))
    expect(mocks.startDesktopGithubSignInPoll).not.toHaveBeenCalled()

    write.resolve({ linked: false, connectUrl: selfHosted } as never)
    await saving
    await signingIn
    expect(mocks.updateThisHostConnectSettings).toHaveBeenCalledWith({ connectUrl: selfHosted })
    expect(mocks.startDesktopGithubSignInPoll).toHaveBeenCalledWith(selfHosted)
    expect(useTroupeConnectStore.getState().savingConnectUrl).toBe(false)
  })

  it('shows a sign-in that waits on a Connect URL save, and Cancel stops it', async () => {
    useTroupeConnectStore.setState({ hostStatus: { linked: false } as never })
    const write = deferred<never>()
    mocks.updateThisHostConnectSettings.mockReturnValueOnce(write.promise)

    const saving = useTroupeConnectStore.getState().saveConnectUrl('https://connect.self.test:8443')
    const signingIn = useTroupeConnectStore.getState().signInViaSystemBrowser()
    expect(useTroupeConnectStore.getState().signingIn).toBe(true)

    useTroupeConnectStore.getState().cancelSignIn()
    write.resolve({ linked: false } as never)
    await saving
    await expect(signingIn).resolves.toBe(false)
    expect(mocks.startDesktopGithubSignInPoll).not.toHaveBeenCalled()
    expect(useTroupeConnectStore.getState().signingIn).toBe(false)
  })

  it('token sign-in drops the Continue link of the poll it replaces', async () => {
    useTroupeConnectStore.setState({
      signingIn: true,
      signInContinueUrl: 'https://connect.example.test/v1/auth/github/start?poll_ticket=t'
    })
    mocks.signInWithTokenOrDev.mockReturnValueOnce(new Promise(() => {}))

    void useTroupeConnectStore.getState().signInDevOrToken({ githubToken: 'ghp_x' })

    expect(useTroupeConnectStore.getState()).toMatchObject({
      loading: true,
      signingIn: false,
      signInContinueUrl: null
    })
  })

  it('writes the Connect URL to the host even when host status was unavailable at Save', async () => {
    mocks.updateThisHostConnectSettings.mockRejectedValueOnce(new Error('no host'))

    await useTroupeConnectStore.getState().saveConnectUrl('https://connect.self.test:8443')

    expect(mocks.updateThisHostConnectSettings).toHaveBeenCalledWith({
      connectUrl: 'https://connect.self.test:8443'
    })
    // An unreadable host is not an error to show; sign-in is ready again.
    expect(useTroupeConnectStore.getState().error).toBeNull()
    expect(useTroupeConnectStore.getState().savingConnectUrl).toBe(false)
    expect(useTroupeConnectStore.getState().connectUrl).toBe('https://connect.self.test:8443')
  })

  describe('web poll sign-in in a browser tab (self-hosted server)', () => {
    const startUrl = 'https://connect.example.test/v1/auth/github/start?poll_ticket=ticket-value'
    const created = { pollId: 'p1', pollSecret: 'poll-secret-value', startUrl, expiresAtMs: 1 }
    const fakeTab = () =>
      ({
        closed: false,
        close: vi.fn(),
        location: { href: 'about:blank' }
      }) as unknown as Window & {
        close: ReturnType<typeof vi.fn>
      }

    it('sends the tab to GitHub, polls, then holds the session', async () => {
      mocks.startDesktopGithubSignInPoll.mockResolvedValueOnce(created)
      mocks.pollDesktopGithubSignIn.mockResolvedValueOnce({ session, entitlement })
      const tab = fakeTab()

      await expect(useTroupeConnectStore.getState().signInViaBrowserTab(tab)).resolves.toBe(true)

      expect(tab.location.href).toBe(startUrl)
      expect(tab.close).not.toHaveBeenCalled()
      expect(mocks.pollDesktopGithubSignIn).toHaveBeenCalledWith(
        useTroupeConnectStore.getState().connectUrl,
        'p1',
        'poll-secret-value'
      )
      expect(mocks.openUrlWithSystemBrowser).not.toHaveBeenCalled()
      expect(useTroupeConnectStore.getState()).toMatchObject({
        session,
        loading: false,
        signInContinueUrl: null
      })
    })

    it('offers Continue to GitHub while it polls when the tab was blocked', async () => {
      mocks.startDesktopGithubSignInPoll.mockResolvedValueOnce(created)
      let finish: (v: unknown) => void = () => {}
      mocks.pollDesktopGithubSignIn.mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            finish = resolve
          })
      )

      const pending = useTroupeConnectStore.getState().signInViaBrowserTab(null)
      await vi.waitFor(() =>
        expect(useTroupeConnectStore.getState().signInContinueUrl).toBe(startUrl)
      )
      expect(useTroupeConnectStore.getState().loading).toBe(true)

      finish({ session, entitlement })
      await expect(pending).resolves.toBe(true)
      expect(useTroupeConnectStore.getState().signInContinueUrl).toBeNull()
    })

    it('stays signing in when a background refresh lands mid-poll', async () => {
      mocks.startDesktopGithubSignInPoll.mockResolvedValueOnce(created)
      let finish: (v: unknown) => void = () => {}
      mocks.pollDesktopGithubSignIn.mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            finish = resolve
          })
      )

      const pending = useTroupeConnectStore.getState().signInViaBrowserTab(null)
      await vi.waitFor(() =>
        expect(useTroupeConnectStore.getState().signInContinueUrl).toBe(startUrl)
      )
      await useTroupeConnectStore.getState().refresh()

      expect(useTroupeConnectStore.getState()).toMatchObject({
        loading: false,
        signingIn: true,
        signInContinueUrl: startUrl
      })

      finish({ session, entitlement })
      await expect(pending).resolves.toBe(true)
      expect(useTroupeConnectStore.getState().signingIn).toBe(false)
    })

    it('closes the blank tab when the poll cannot start, and logs no secrets', async () => {
      mocks.startDesktopGithubSignInPoll.mockRejectedValueOnce(new TypeError('Failed to fetch'))
      const tab = fakeTab()

      await expect(useTroupeConnectStore.getState().signInViaBrowserTab(tab)).resolves.toBe(false)

      expect(tab.close).toHaveBeenCalled()
      expect(useTroupeConnectStore.getState().error).toBe('Failed to fetch')
      const logged = JSON.stringify(mocks.logFrontendError.mock.calls)
      expect(logged).not.toContain('poll-secret-value')
      expect(logged).not.toContain('ticket-value')
    })

    it('Cancel drops the Continue link', async () => {
      useTroupeConnectStore.setState({
        loading: true,
        signingIn: true,
        signInContinueUrl: startUrl
      })
      useTroupeConnectStore.getState().cancelSignIn()
      expect(useTroupeConnectStore.getState()).toMatchObject({
        loading: false,
        signingIn: false,
        signInContinueUrl: null
      })
    })
  })
})
