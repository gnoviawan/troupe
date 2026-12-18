import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { FleetHostRecord, PendingHeadlessHostRequest } from '@/lib/troupe-connect/client'
import { savePersistedConnectSession } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { FLEET_LOADING, HostedFleetLobby } from './HostedFleetLobby'

const mocks = vi.hoisted(() => ({
  fetchConnectFleet: vi.fn(),
  deleteConnectFleetHost: vi.fn(async () => {}),
  fetchConnectGithubRepos: vi.fn(async () => []),
  fetchConnectMeta: vi.fn(async () => null),
  switchHost: vi.fn()
}))

vi.mock('@/lib/troupe-connect/client', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/troupe-connect/client')>()),
  fetchConnectFleet: mocks.fetchConnectFleet,
  deleteConnectFleetHost: mocks.deleteConnectFleetHost,
  fetchConnectGithubRepos: mocks.fetchConnectGithubRepos,
  fetchConnectMeta: mocks.fetchConnectMeta
}))
vi.mock('@/lib/troupe-connect/host-calls', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/troupe-connect/host-calls')>()),
  fetchActiveHostGithubRepos: vi.fn(async () => null),
  fetchHostConnectStatus: vi.fn(async () => null)
}))
vi.mock('@/lib/host-context', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/host-context')>()),
  switchHost: mocks.switchHost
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

const TEN_MINUTES_AGO = Date.now() - 10 * 60_000

function host(hostId: string, patch: Partial<FleetHostRecord> = {}): FleetHostRecord {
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
    repos: [],
    ...patch
  }
}

function fleet(hosts: FleetHostRecord[], pendingRequests: PendingHeadlessHostRequest[] = []) {
  return {
    user: SESSION.user,
    entitlement: { plan: 'free', maxHosts: 3, activeHosts: hosts.length },
    issuerPublicSpki: '',
    hosts,
    pendingRequests
  }
}

const CONTABO = host('contabo', { repos: Array.from({ length: 8 }, (_, i) => `octo/repo-${i}`) })
const HOME = host('HOME', { online: false, relayConnected: false, lastSeenAtMs: TEN_MINUTES_AGO })

function openMenu(name: string): void {
  fireEvent.pointerDown(screen.getByRole('button', { name }), { button: 0, ctrlKey: false })
}

beforeEach(() => {
  vi.clearAllMocks()
  savePersistedConnectSession(SESSION)
  useTroupeConnectStore.setState({
    initialized: false,
    loading: false,
    connectUrl: SESSION.connectUrl,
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

describe('Your computers', () => {
  it('an online computer with one project says "1 project", not "1 projects"', async () => {
    const solo = host('solo', { repos: ['octo/only'] })
    mocks.fetchConnectFleet.mockResolvedValue(fleet([solo]))
    render(<HostedFleetLobby />)

    const row = await screen.findByTestId('home-computer-solo')
    expect(within(row).getByText('Online · 1 project')).toBeTruthy()
    expect(within(row).queryByText('Online · 1 projects')).toBeNull()
  })

  it('an online computer has one Open; an offline one says why and has no Open', async () => {
    mocks.fetchConnectFleet.mockResolvedValue(fleet([HOME, CONTABO]))
    render(<HostedFleetLobby />)

    expect(await screen.findByRole('heading', { name: 'Your computers' })).toBeTruthy()
    expect(screen.getByText('Every computer you sign in to Troupe on shows up here.')).toBeTruthy()
    const online = await screen.findByTestId('home-computer-contabo')
    expect(within(online).getByText('Online · 8 projects')).toBeTruthy()
    expect(within(online).getByRole('button', { name: 'Open' })).toBeTruthy()
    expect(within(online).getByRole('button', { name: 'More for contabo' })).toBeTruthy()
    expect(within(online).getAllByRole('button')).toHaveLength(2)
    expect(screen.queryByText('Disconnect from my account')).toBeNull()

    const offline = screen.getByTestId('home-computer-HOME')
    expect(within(offline).getByText('Offline · last seen 10m ago')).toBeTruthy()
    expect(
      within(offline).getByText(
        "Troupe isn't running on HOME. Start it there and Open comes back here."
      )
    ).toBeTruthy()
    expect(within(offline).queryByRole('button', { name: 'Open' })).toBeNull()

    // Online computers come first.
    const rows = screen.getAllByRole('listitem').map((row) => row.dataset.testid)
    expect(rows).toEqual(['home-computer-contabo', 'home-computer-HOME'])
    expect(
      screen.getByText("Free plan · 2 of 3 computers · phones and browsers don't count")
    ).toBeTruthy()
  })

  it('Open opens that computer', async () => {
    mocks.fetchConnectFleet.mockResolvedValue(fleet([CONTABO]))
    render(<HostedFleetLobby />)

    fireEvent.click(await screen.findByRole('button', { name: 'Open' }))
    expect(mocks.switchHost).toHaveBeenCalledWith('contabo')
  })

  it("Disconnect is in the row's menu and removes the computer from the account", async () => {
    mocks.fetchConnectFleet.mockResolvedValue(fleet([CONTABO, HOME]))
    // The account forgets the computer once it is disconnected.
    mocks.deleteConnectFleetHost.mockImplementationOnce(async () => {
      mocks.fetchConnectFleet.mockResolvedValue(fleet([CONTABO]))
    })
    render(<HostedFleetLobby />)
    await screen.findByTestId('home-computer-HOME')

    openMenu('More for HOME')
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Disconnect from my account' }))

    expect(mocks.deleteConnectFleetHost).toHaveBeenCalledWith(
      expect.objectContaining({ sessionToken: SESSION.sessionToken }),
      'HOME'
    )
    await vi.waitFor(() => expect(screen.queryByTestId('home-computer-HOME')).toBeNull())
    expect(screen.getByTestId('home-computer-contabo')).toBeTruthy()
  })

  // #2983: after a reload the list said "0 of 3" with no computers for seconds
  // before the real computers arrived.
  it('shows loading, not an empty account, until the first read lands', async () => {
    let resolveFleet!: (value: ReturnType<typeof fleet>) => void
    mocks.fetchConnectFleet.mockReturnValue(
      new Promise((resolve) => {
        resolveFleet = resolve
      })
    )
    render(<HostedFleetLobby />)

    expect(await screen.findByText(FLEET_LOADING)).toBeTruthy()
    expect(screen.queryByText(/of 3 computers/)).toBeNull()
    expect(screen.queryByRole('tablist')).toBeNull()

    resolveFleet(fleet([CONTABO]))
    expect(await screen.findByTestId('home-computer-contabo')).toBeTruthy()
    expect(screen.queryByText(FLEET_LOADING)).toBeNull()
  })

  it('a failed first read shows why without claiming there are no computers', async () => {
    mocks.fetchConnectFleet.mockRejectedValueOnce(new Error('Connect is down'))
    render(<HostedFleetLobby />)

    expect(await screen.findByText(/Could not refresh your computers/)).toBeTruthy()
    expect(screen.getByText(FLEET_LOADING)).toBeTruthy()

    mocks.fetchConnectFleet.mockResolvedValueOnce(fleet([CONTABO]))
    await act(() => useTroupeConnectStore.getState().refresh())
    expect(await screen.findByTestId('home-computer-contabo')).toBeTruthy()
    expect(screen.queryByText(/Could not refresh your computers/)).toBeNull()
  })

  it('an account with no computer opens Add a computer; Close folds it into a button', async () => {
    mocks.fetchConnectFleet.mockResolvedValue(fleet([]))
    render(<HostedFleetLobby />)

    const tabs = await screen.findByRole('tablist', { name: 'Add a computer' })
    expect(within(tabs).getByRole('tab', { name: 'It has a screen' })).toHaveAttribute(
      'aria-selected',
      'true'
    )
    expect(screen.getByText('Sign in with GitHub as @octo when it asks.')).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: 'Close' }))
    expect(screen.queryByRole('tablist')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: 'Add a computer' }))
    expect(screen.getByRole('tablist', { name: 'Add a computer' })).toBeTruthy()
  })

  it("a server waiting to join opens Add a computer on It's a server", async () => {
    const request: PendingHeadlessHostRequest = {
      requestId: 'req-1',
      code: '123456',
      hostId: 'vps',
      displayName: 'vps',
      createdAtMs: Date.now(),
      expiresAtMs: Date.now() + 600_000
    }
    mocks.fetchConnectFleet.mockResolvedValue(fleet([CONTABO], [request]))
    render(<HostedFleetLobby />)

    const tab = await screen.findByRole('tab', { name: "It's a server" })
    expect(tab).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByText('troupe-server connect request --for octo')).toBeTruthy()
  })

  it("a server that asks to join after Add a computer opened brings It's a server forward", async () => {
    const request: PendingHeadlessHostRequest = {
      requestId: 'req-1',
      code: '123456',
      hostId: 'vps',
      displayName: 'vps',
      createdAtMs: Date.now(),
      expiresAtMs: Date.now() + 600_000
    }
    mocks.fetchConnectFleet.mockResolvedValue(fleet([]))
    render(<HostedFleetLobby />)
    const tabs = await screen.findByRole('tablist', { name: 'Add a computer' })
    const server = within(tabs).getByRole('tab', { name: "It's a server" })
    expect(server).toHaveAttribute('aria-selected', 'false')

    mocks.fetchConnectFleet.mockResolvedValue(fleet([], [request]))
    await act(() => useTroupeConnectStore.getState().refresh())
    expect(server).toHaveAttribute('aria-selected', 'true')
  })

  it('a tab the user picked stays when a server asks to join later', async () => {
    const request: PendingHeadlessHostRequest = {
      requestId: 'req-1',
      code: '123456',
      hostId: 'vps',
      displayName: 'vps',
      createdAtMs: Date.now(),
      expiresAtMs: Date.now() + 600_000
    }
    mocks.fetchConnectFleet.mockResolvedValue(fleet([]))
    render(<HostedFleetLobby />)
    const tabs = await screen.findByRole('tablist', { name: 'Add a computer' })
    const screenTab = within(tabs).getByRole('tab', { name: 'It has a screen' })
    fireEvent.click(screenTab)

    mocks.fetchConnectFleet.mockResolvedValue(fleet([], [request]))
    await act(() => useTroupeConnectStore.getState().refresh())
    expect(screenTab).toHaveAttribute('aria-selected', 'true')
  })

  it('at the plan limit says so and what to do', async () => {
    mocks.fetchConnectFleet.mockResolvedValue(fleet([CONTABO, HOME]))
    render(<HostedFleetLobby />)
    await screen.findByTestId('home-computer-contabo')

    act(() =>
      useTroupeConnectStore.setState({
        quotaExceeded: { activeHosts: 3, maxHosts: 3, message: 'Host limit reached' }
      })
    )
    expect(screen.getByText('3 of 3 computers. Remove one, or go Pro')).toBeTruthy()
  })

  it('the account menu signs out to the sign-in screen', async () => {
    mocks.fetchConnectFleet.mockResolvedValue(fleet([CONTABO]))
    render(<HostedFleetLobby />)
    await screen.findByTestId('home-computer-contabo')

    openMenu('@octo')
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Sign out' }))
    expect(await screen.findByTestId('sign-in-gate')).toBeTruthy()
  })

  it('the own-server link takes a server address and signs in there', async () => {
    mocks.fetchConnectFleet.mockResolvedValue(fleet([CONTABO]))
    render(<HostedFleetLobby />)
    await screen.findByTestId('home-computer-contabo')

    const link = screen.getByRole('button', { name: 'Using your own Troupe Connect server?' })
    expect(link).toHaveAttribute('aria-expanded', 'false')
    fireEvent.click(link)
    expect(link).toHaveAttribute('aria-expanded', 'true')
    const save = screen.getByRole('button', { name: 'Save' })
    expect(save).toBeDisabled()

    fireEvent.change(screen.getByLabelText('Troupe Connect server'), {
      target: { value: 'https://connect.mine.test' }
    })
    fireEvent.click(save)
    expect(await screen.findByTestId('sign-in-gate')).toBeTruthy()
    expect(useTroupeConnectStore.getState().connectUrl).toBe('https://connect.mine.test')
  })

  it("signing in on your own server uses that server's sign-in metadata, not the last one's", async () => {
    const hosted = { appPublicUrl: 'https://app.troupe.test', devAuthEnabled: false }
    const mine = { appPublicUrl: 'https://troupe.mine.test', devAuthEnabled: false }
    mocks.fetchConnectFleet.mockResolvedValue(fleet([CONTABO]))
    mocks.fetchConnectMeta.mockImplementation(async (url: string) =>
      url === 'https://connect.mine.test' ? mine : hosted
    )
    useTroupeConnectStore.setState({ meta: hosted as never })
    render(<HostedFleetLobby />)
    await screen.findByTestId('home-computer-contabo')

    fireEvent.click(screen.getByRole('button', { name: 'Using your own Troupe Connect server?' }))
    fireEvent.change(screen.getByLabelText('Troupe Connect server'), {
      target: { value: 'https://connect.mine.test' }
    })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(await screen.findByTestId('sign-in-gate')).toBeTruthy()
    expect(useTroupeConnectStore.getState().meta).toEqual(mine)
  })
})
