import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  fetchConnectFleet: vi.fn(),
  fetchConnectGithubRepos: vi.fn(),
  fetchConnectMeta: vi.fn(),
  signInWithTokenOrDev: vi.fn(),
  signOutFromConnect: vi.fn(),
  deleteConnectFleetHost: vi.fn(),
  fetchActiveHostGithubRepos: vi.fn(),
  fetchHostConnectStatus: vi.fn()
}))

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(async () => {}) }))
vi.mock('@/lib/saved-hosts', () => ({
  savedHostsStore: () => ({ upsertHost: vi.fn(async () => {}) })
}))
vi.mock('./client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./client')>()),
  fetchConnectFleet: mocks.fetchConnectFleet,
  fetchConnectGithubRepos: mocks.fetchConnectGithubRepos,
  fetchConnectMeta: mocks.fetchConnectMeta,
  signInWithTokenOrDev: mocks.signInWithTokenOrDev,
  signOutFromConnect: mocks.signOutFromConnect,
  deleteConnectFleetHost: mocks.deleteConnectFleetHost
}))
vi.mock('./host-calls', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./host-calls')>()),
  fetchActiveHostGithubRepos: mocks.fetchActiveHostGithubRepos,
  fetchHostConnectStatus: mocks.fetchHostConnectStatus
}))

import type { ConnectPersistedSession, FleetHostRecord } from './client'
import { savePersistedConnectSession } from './client'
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
    error: null
  })
})

afterEach(() => {
  savePersistedConnectSession(null)
})

describe('troupe connect store', () => {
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
})
