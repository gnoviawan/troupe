import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  fetchConnectFleet: vi.fn(),
  deleteConnectFleetHost: vi.fn(),
  switchHost: vi.fn(),
  toastInfo: vi.fn(),
  activeHostId: { current: 'local' }
}))

vi.mock('sonner', () => ({ toast: { info: mocks.toastInfo } }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(async () => {}) }))
vi.mock('@/lib/host-context', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/host-context')>()),
  getActiveHostId: () => mocks.activeHostId.current,
  switchHost: mocks.switchHost
}))
vi.mock('./client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./client')>()),
  fetchConnectFleet: mocks.fetchConnectFleet,
  deleteConnectFleetHost: mocks.deleteConnectFleetHost,
  fetchConnectGithubRepos: vi.fn(async () => []),
  fetchConnectMeta: vi.fn(async () => null)
}))
vi.mock('./host-calls', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./host-calls')>()),
  fetchActiveHostGithubRepos: vi.fn(async () => null),
  fetchHostConnectStatus: vi.fn(async () => null)
}))

import { __resetSavedHostsForTesting, savedHostsStore } from '@/lib/saved-hosts'
import {
  ConnectApiError,
  type ConnectPersistedSession,
  type FleetHostRecord,
  savePersistedConnectSession
} from './client'
import { useTroupeConnectStore } from './store'

const CONNECT = 'https://connect.example.test'
const session: ConnectPersistedSession = {
  connectUrl: CONNECT,
  sessionToken: 'tcs_1',
  issuerPublicSpki: '',
  user: null
}

function host(hostId: string, connectUrl = CONNECT): FleetHostRecord {
  return {
    hostId,
    displayName: `${hostId} name`,
    publicSpki: `spki-${hostId}`,
    e2eeOnly: false,
    online: true,
    relayConnected: true,
    lastSeenAtMs: 0,
    managedHostname: null,
    routes: [
      { url: `http://${hostId}.lan:8787`, kind: 'lan', source: 'advertised' },
      { url: connectUrl, kind: 'relay', source: 'advertised' }
    ],
    repos: []
  }
}

const fleet = (...hosts: FleetHostRecord[]) => ({
  user: null,
  entitlement: { plan: 'free', maxHosts: 3, activeHosts: hosts.length },
  issuerPublicSpki: '',
  hosts,
  pendingRequests: []
})

const refresh = () => useTroupeConnectStore.getState().refresh()
const savedIds = async () => (await savedHostsStore().listHosts()).map((h) => h.id).sort()
const identity = (id: string) => ({
  id,
  displayName: `${id} name`,
  publicSpki: `spki-${id}`,
  generation: 1
})

describe('computers that leave the Connect account (#3460)', () => {
  beforeEach(async () => {
    vi.clearAllMocks()
    mocks.activeHostId.current = 'local'
    __resetSavedHostsForTesting()
    useTroupeConnectStore.setState({ session, fleetHosts: [], error: null })
    mocks.fetchConnectFleet.mockResolvedValue(fleet(host('a'), host('b')))
    await refresh()
    expect(await savedIds()).toEqual(['a', 'b'])
  })

  afterEach(() => savePersistedConnectSession(null))

  it('forgets a computer another device disconnected, and says so', async () => {
    mocks.fetchConnectFleet.mockResolvedValue(fleet(host('a')))
    await refresh()
    expect(await savedIds()).toEqual(['a'])
    expect(mocks.toastInfo).toHaveBeenCalledExactlyOnceWith(
      'b name was disconnected from your account.'
    )
    expect(mocks.switchHost).not.toHaveBeenCalled()
  })

  it('forgets a computer disconnected on this device', async () => {
    mocks.deleteConnectFleetHost.mockResolvedValue(undefined)
    mocks.fetchConnectFleet.mockResolvedValue(fleet(host('a')))
    await useTroupeConnectStore.getState().removeFleetHost('b')
    expect(await savedIds()).toEqual(['a'])
  })

  it('forgets the last computer when the account lists none', async () => {
    mocks.fetchConnectFleet.mockResolvedValue(fleet())
    await refresh()
    expect(await savedIds()).toEqual([])
  })

  it.each([
    ['the network is down', new TypeError('Failed to fetch')],
    ['the session ended', new ConnectApiError('Unauthorized', 'UNAUTHORIZED', undefined, 401)],
    ['Connect has an outage', new ConnectApiError('Bad gateway', 'CONNECT_ERROR', undefined, 502)]
  ])('keeps every computer when %s', async (_name, error) => {
    mocks.fetchConnectFleet.mockRejectedValue(error)
    await refresh()
    expect(await savedIds()).toEqual(['a', 'b'])
  })

  it('keeps a computer paired by link that is not on the account', async () => {
    await savedHostsStore().createHostWithManualRoute(identity('paired'), CONNECT, 'relay')
    mocks.fetchConnectFleet.mockResolvedValue(fleet(host('a')))
    await refresh()
    expect(await savedIds()).toEqual(['a', 'paired'])
  })

  it('keeps computers from another Connect server and ones only seen on the LAN', async () => {
    await savedHostsStore().upsertHost(identity('elsewhere'), [
      { url: 'https://other.example.test', kind: 'relay', source: 'advertised' }
    ])
    await savedHostsStore().upsertHost(identity('lan-only'), [
      { url: 'http://192.168.1.9:8787', kind: 'lan', source: 'advertised' }
    ])
    mocks.fetchConnectFleet.mockResolvedValue(fleet(host('a')))
    await refresh()
    expect(await savedIds()).toEqual(['a', 'elsewhere', 'lan-only'])
  })

  it('leaves the removed computer when it is the one on screen', async () => {
    mocks.activeHostId.current = 'b'
    mocks.fetchConnectFleet.mockResolvedValue(fleet(host('a')))
    await refresh()
    expect(await savedIds()).toEqual(['a'])
    expect(mocks.switchHost).toHaveBeenCalledExactlyOnceWith('local')
  })
})
