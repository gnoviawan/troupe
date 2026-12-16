import { act, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { FleetHostRecord } from '@/lib/troupe-connect/client'
import { savePersistedConnectSession } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { FLEET_LOADING, HostedFleetLobby } from './HostedFleetLobby'

const mocks = vi.hoisted(() => ({
  fetchConnectFleet: vi.fn(),
  fetchConnectGithubRepos: vi.fn(async () => []),
  fetchConnectMeta: vi.fn(async () => null)
}))

vi.mock('@/lib/troupe-connect/client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/troupe-connect/client')>()),
  fetchConnectFleet: mocks.fetchConnectFleet,
  fetchConnectGithubRepos: mocks.fetchConnectGithubRepos,
  fetchConnectMeta: mocks.fetchConnectMeta
}))
vi.mock('@/lib/troupe-connect/host-calls', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/troupe-connect/host-calls')>()),
  fetchActiveHostGithubRepos: vi.fn(async () => null),
  fetchHostConnectStatus: vi.fn(async () => null)
}))
vi.mock('@/lib/saved-hosts', () => ({
  savedHostsStore: () => ({ upsertHost: vi.fn(async () => {}) })
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('@/components/WebTokenGateScreen', () => ({
  WebTokenGateScreen: () => <div data-testid="sign-in-gate" />
}))

const SESSION = {
  connectUrl: 'https://connect.example.test',
  sessionToken: 'tcs_lobby',
  issuerPublicSpki: '',
  user: { githubUserId: 7, githubLogin: 'octo', avatarUrl: null }
}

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
  return {
    user: SESSION.user,
    entitlement: { plan: 'free', maxHosts: 3, activeHosts: hosts.length },
    issuerPublicSpki: '',
    hosts,
    pendingRequests: []
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  savePersistedConnectSession(SESSION)
  useTroupeConnectStore.setState({
    initialized: false,
    loading: false,
    session: null,
    entitlement: null,
    fleetHosts: [],
    fleetReadFor: null,
    pendingRequests: [],
    githubRepos: [],
    error: null,
    quotaExceeded: null
  })
})

afterEach(() => {
  savePersistedConnectSession(null)
})

describe('HostedFleetLobby computer list', () => {
  // #2983: after a reload the list said "0 of 3 · No computers linked yet" for seconds
  // before the real computers arrived.
  it('shows loading, not the empty state, until the first fleet read lands', async () => {
    let resolveFleet!: (value: ReturnType<typeof fleet>) => void
    mocks.fetchConnectFleet.mockReturnValue(
      new Promise((resolve) => {
        resolveFleet = resolve
      })
    )
    render(<HostedFleetLobby />)

    expect(await screen.findByText(FLEET_LOADING)).toBeTruthy()
    expect(FLEET_LOADING).toBe('Loading your computers…')
    expect(screen.queryByText('No computers linked yet')).toBeNull()
    expect(screen.queryByText('0 of 3')).toBeNull()
    expect(screen.queryByText('Free · 0 of 3 computers')).toBeNull()

    resolveFleet(fleet([host('host-a'), host('host-b')]))
    expect(await screen.findByText('host-a')).toBeTruthy()
    expect(screen.getByText('host-b')).toBeTruthy()
    expect(screen.getByText('2 of 3')).toBeTruthy()
    expect(screen.queryByText(FLEET_LOADING)).toBeNull()
  })

  it('shows the empty state once a read finds no computers', async () => {
    mocks.fetchConnectFleet.mockResolvedValue(fleet([]))
    render(<HostedFleetLobby />)

    expect(await screen.findByText('No computers linked yet')).toBeTruthy()
    expect(screen.getByText('0 of 3')).toBeTruthy()
    expect(screen.queryByText(FLEET_LOADING)).toBeNull()
  })

  it('a failed first read shows why without claiming there are no computers', async () => {
    mocks.fetchConnectFleet.mockRejectedValueOnce(new Error('Connect is down'))
    render(<HostedFleetLobby />)

    expect(await screen.findByText(/Could not refresh your computers/)).toBeTruthy()
    expect(screen.getByText(FLEET_LOADING)).toBeTruthy()
    expect(screen.queryByText('No computers linked yet')).toBeNull()
    expect(screen.queryByText('0 of 3')).toBeNull()

    mocks.fetchConnectFleet.mockResolvedValueOnce(fleet([host('host-a')]))
    await act(() => useTroupeConnectStore.getState().refresh())
    expect(await screen.findByText('host-a')).toBeTruthy()
    expect(screen.getByText('1 of 3')).toBeTruthy()
    expect(screen.queryByText(/Could not refresh your computers/)).toBeNull()
  })
})
