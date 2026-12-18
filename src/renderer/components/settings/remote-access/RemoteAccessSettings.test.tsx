import type { ConnectLinkStatus } from '@shared/types/generated/protocol'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { withDesktopRemoteLock } from '@/hooks/use-host-remote-writes'
import type { FleetHostRecord } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { useRemoteStatusStore } from '@/stores/remote-status-store'
import {
  REMOTE_ACCESS_REFRESH_MS,
  RemoteAccessSettings,
  restartDesktopRemote
} from './RemoteAccessSettings'
import { statusCardState } from './StatusCard'
import { requestRemoteAccessPageIntent, useRemoteAccessSetupStore } from './setup-store'

const {
  tauriRef,
  remotePolicyRef,
  hostWritesRef,
  approvalRef,
  tunnelRef,
  setWritesMock,
  remoteApi,
  remoteStatusRef
} = vi.hoisted(() => ({
  remoteApi: { start: vi.fn(), stop: vi.fn(), status: vi.fn() },
  remoteStatusRef: { current: null as unknown },
  tauriRef: { current: false },
  remotePolicyRef: {
    current: 'unrestricted' as 'unrestricted' | 'view-only' | 'off' | 'unresolved'
  },
  hostWritesRef: { current: false as boolean | null },
  approvalRef: { current: false as boolean | null },
  tunnelRef: {
    current: {
      saved: { mode: 'quick' as const },
      shareUrl: null as string | null,
      publicUrl: null as string | null,
      connectTunnel: null,
      loading: false,
      error: null as string | null
    }
  },
  setWritesMock: vi.fn(async (_allow: boolean) => {})
}))

vi.mock('@/lib/tauri-runtime', async () => {
  const actual = await vi.importActual<typeof import('@/lib/tauri-runtime')>('@/lib/tauri-runtime')
  return { ...actual, isTauriContext: () => tauriRef.current }
})
vi.mock('@/hooks/use-server-remote-policy', async () => {
  const actual = await vi.importActual<typeof import('@/hooks/use-server-remote-policy')>(
    '@/hooks/use-server-remote-policy'
  )
  return { ...actual, useServerRemotePolicy: () => remotePolicyRef.current }
})
vi.mock('@/hooks/use-server-admits-remote-writes', () => ({
  useServerAdmitsRemoteWrites: () => true
}))
vi.mock('@/hooks/use-host-remote-writes', async () => ({
  withDesktopRemoteLock: (
    await vi.importActual<typeof import('@/hooks/use-host-remote-writes')>(
      '@/hooks/use-host-remote-writes'
    )
  ).withDesktopRemoteLock,
  useHostRemoteWrites: () => hostWritesRef.current,
  useSetHostRemoteWrites: () => ({
    saving: false,
    error: null,
    unavailableReason: null,
    setAllowWrites: setWritesMock
  })
}))
vi.mock('@/hooks/use-host-device-approval', () => ({
  useHostDeviceApproval: () => approvalRef.current,
  useSetHostDeviceApproval: () => ({
    supported: true,
    saving: false,
    error: null,
    unavailableReason: null,
    setRequireApproval: vi.fn()
  })
}))
vi.mock('@/hooks/use-tunnel-address', () => ({
  useTunnelAddress: () => ({ ...tunnelRef.current, save: vi.fn(), retry: vi.fn() })
}))
vi.mock('@/stores/remote-status-store', async () => {
  const actual = await vi.importActual<typeof import('@/stores/remote-status-store')>(
    '@/stores/remote-status-store'
  )
  return { ...actual, useRemoteStatus: () => remoteStatusRef.current }
})
vi.mock('@/lib/tauri-remote-api', () => ({ remoteServerApi: remoteApi }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('@/lib/host-context', async () => {
  const actual = await vi.importActual<typeof import('@/lib/host-context')>('@/lib/host-context')
  return { ...actual, switchHost: vi.fn() }
})
vi.mock('qrcode.react', () => ({
  QRCodeSVG: ({ value }: { value: string }) => <div data-testid="qr" data-value={value} />
}))
vi.mock('../SettingsLayout', () => ({
  SETTINGS_REVEAL_EVENT: 'settings:reveal',
  useSettingsSectionVisible: () => true,
  SettingsSection: ({ children }: { children: React.ReactNode }) => <div>{children}</div>
}))
// Devices has its own test; here it only needs its anchor and its Change link.
vi.mock('./DevicesGroup', () => ({
  DevicesGroup: (props: { onFocus: (anchor: string) => void }) => (
    <section aria-labelledby="devices-title">
      <h3 id="devices-title">Devices</h3>
      <div id="remote-access-devices" />
      <button type="button" onClick={() => props.onFocus('remote-access-device-writes')}>
        Change
      </button>
    </section>
  )
}))

const HOST: ConnectLinkStatus = {
  linked: false,
  connectUrl: 'https://connect.usetroupe.dev',
  hostId: 'host-local',
  displayName: 'HOME',
  e2eeOnly: false,
  relayConnected: false,
  workspaceRoot: '/Users/ana/Troupe'
}

const fleet = (over: Partial<FleetHostRecord>): FleetHostRecord => ({
  hostId: 'h',
  displayName: 'h',
  publicSpki: 'spki',
  e2eeOnly: false,
  online: true,
  relayConnected: true,
  lastSeenAtMs: Date.now() - 3 * 3_600_000,
  managedHostname: null,
  routes: [],
  repos: [],
  ...over
})

const SESSION = {
  connectUrl: 'https://connect.usetroupe.dev',
  sessionToken: 't',
  issuerPublicSpki: 'spki',
  user: { githubUserId: 1, githubLogin: 'ana-dev', avatarUrl: null }
}

const actions = {
  initialize: vi.fn().mockResolvedValue(undefined),
  refresh: vi.fn().mockResolvedValue(undefined),
  setConnectUrl: vi.fn(),
  saveConnectUrl: vi.fn().mockResolvedValue(undefined),
  signInDevOrToken: vi.fn().mockResolvedValue(true),
  signInViaSystemBrowser: vi.fn().mockResolvedValue(true),
  cancelSignIn: vi.fn(),
  signOut: vi.fn().mockResolvedValue(undefined),
  linkCurrentHost: vi.fn().mockResolvedValue(true),
  unlinkCurrentHost: vi.fn().mockResolvedValue(undefined),
  updateCurrentHostSettings: vi.fn().mockResolvedValue(undefined),
  approvePendingHost: vi.fn().mockResolvedValue(true),
  removeFleetHost: vi.fn().mockResolvedValue(undefined),
  setComposerTargetHostId: vi.fn(),
  setComposerTargetRepo: vi.fn(),
  clearError: vi.fn()
}

function signedInLinked(over: Partial<ConnectLinkStatus> = {}): void {
  useTroupeConnectStore.setState({
    session: SESSION,
    entitlement: { plan: 'free', maxHosts: 3, activeHosts: 3 },
    hostStatus: { ...HOST, linked: true, relayConnected: true, githubLogin: 'ana-dev', ...over },
    fleetHosts: [
      fleet({ hostId: 'build-box', displayName: 'build-box', online: false }),
      fleet({ hostId: 'studio-mac', displayName: 'studio-mac', repos: ['a/b', 'c/d'] }),
      fleet({ hostId: 'host-local', displayName: 'HOME', repos: ['x/y'] })
    ]
  })
}

describe('Remote access page', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    tauriRef.current = false
    remotePolicyRef.current = 'unrestricted'
    hostWritesRef.current = false
    approvalRef.current = false
    tunnelRef.current = { ...tunnelRef.current, publicUrl: null }
    useTroupeConnectStore.setState({
      initialized: true,
      loading: false,
      linkingHost: false,
      connectUrl: 'https://connect.usetroupe.dev',
      meta: {
        connectPublicUrl: 'https://connect.usetroupe.dev',
        appPublicUrl: 'https://app.usetroupe.dev',
        issuerPublicSpki: 'spki',
        defaultMaxHosts: 3,
        proMaxHosts: 15,
        devAuthEnabled: false
      },
      session: null,
      entitlement: null,
      fleetHosts: [],
      pendingRequests: [],
      githubRepos: [],
      hostStatus: HOST,
      savingConnectUrl: false,
      error: null,
      quotaExceeded: null,
      composerTargetHostId: null,
      composerTargetRepo: null,
      ...actions
    })
  })
  afterEach(() => vi.useRealTimers())

  it('lays the page out as the mockup does: hero, Devices, Your computers, Account, Advanced', () => {
    signedInLinked()
    render(<RemoteAccessSettings />)
    const headings = screen.getAllByRole('heading', { level: 3 }).map((h) => h.textContent)
    expect(headings).toEqual(['Devices', 'Your computers', 'Account'])
    const page = screen.getByTestId('remote-access-settings')
    const ids = [
      'remote-access-status',
      'remote-access-devices',
      'remote-access-computers',
      'remote-access-account',
      'remote-access-advanced'
    ].map((id) => page.querySelector(`#${id}`))
    for (let i = 1; i < ids.length; i++) {
      expect(
        ids[i - 1]!.compareDocumentPosition(ids[i]!) & Node.DOCUMENT_POSITION_FOLLOWING
      ).toBeTruthy()
    }
    expect(screen.queryByText('This computer', { selector: 'h3' })).toBeNull()
    expect(screen.queryByText('How devices connect')).toBeNull()
    expect(screen.queryByRole('button', { name: /Refresh/ })).toBeNull()
  })

  it('not set up: Remote access is off, with Set up as the one action', () => {
    render(<RemoteAccessSettings />)
    const card = document.getElementById('remote-access-status')!
    expect(within(card).getByRole('status')).toHaveTextContent('Remote access is off')
    expect(
      within(card).getByText(
        'Open HOME from your phone or another computer. Two steps, about a minute.'
      )
    ).toBeInTheDocument()
    expect(within(card).getAllByRole('button')).toHaveLength(1)
    expect(within(card).queryByRole('switch')).toBeNull()
    fireEvent.click(within(card).getByRole('button', { name: 'Set up' }))
    // The guided flow opens (#2840 spec 3.1); it signs in and links from there.
    expect(useRemoteAccessSetupStore.getState()).toMatchObject({
      open: true,
      source: 'status-card'
    })
    expect(actions.signInDevOrToken).not.toHaveBeenCalled()
  })

  it('shared: one line whatever devices may do, Connect a device and the Share switch', () => {
    signedInLinked()
    for (const writes of [false, true, null]) {
      hostWritesRef.current = writes
      const { unmount } = render(<RemoteAccessSettings />)
      const card = document.getElementById('remote-access-status')!
      expect(within(card).getByRole('status')).toHaveTextContent('HOME is shared')
      unmount()
    }
    render(<RemoteAccessSettings />)
    const card = document.getElementById('remote-access-status')!
    const share = within(card).getByRole('switch', { name: 'Share this computer' })
    expect(share).toBeChecked()
    fireEvent.click(share)
    expect(actions.unlinkCurrentHost).toHaveBeenCalled()
    fireEvent.click(within(card).getByRole('button', { name: 'Connect a device' }))
    const dialog = screen.getByRole('dialog', { name: 'Add a device' })
    expect(within(dialog).getByText('Sign in as @ana-dev, then pick HOME.')).toBeInTheDocument()
    expect(within(dialog).getByTestId('qr')).toHaveAttribute(
      'data-value',
      'https://app.usetroupe.dev/c/host-local'
    )
  })

  it('shared: says new devices ask first only while Ask before a new device joins is on', () => {
    signedInLinked()
    approvalRef.current = false
    const { unmount } = render(<RemoteAccessSettings />)
    let card = document.getElementById('remote-access-status')!
    expect(card).toHaveTextContent('Your devices open it at app.usetroupe.dev.')
    expect(card).not.toHaveTextContent('New devices ask you first.')
    unmount()
    approvalRef.current = true
    render(<RemoteAccessSettings />)
    card = document.getElementById('remote-access-status')!
    expect(
      within(card).getByText(
        'Your devices open it at app.usetroupe.dev. New devices ask you first.'
      )
    ).toBeInTheDocument()
  })

  it('reached only by its web address: Share links it to the account', () => {
    useTroupeConnectStore.setState({ session: SESSION })
    tunnelRef.current = { ...tunnelRef.current, publicUrl: 'https://x.trycloudflare.com' }
    render(<RemoteAccessSettings />)
    const card = document.getElementById('remote-access-status')!
    expect(within(card).getByRole('status')).toHaveTextContent('HOME is shared')
    expect(
      within(card).getByText('Devices you pair can open it at https://x.trycloudflare.com.')
    ).toBeInTheDocument()
    const share = within(card).getByRole('switch', { name: 'Share this computer' })
    expect(share).not.toBeChecked()
    fireEvent.click(share)
    expect(actions.linkCurrentHost).toHaveBeenCalledWith({ displayName: 'HOME' })
  })

  it('a link Connect forgot shows Link lost and Link again relinks this computer', () => {
    signedInLinked({
      relayConnected: false,
      linkLost: true,
      lastError: 'Troupe Connect no longer has this computer linked. Link it again.'
    })
    render(<RemoteAccessSettings />)
    const card = document.getElementById('remote-access-status')!
    expect(card).toHaveAttribute('data-state', 'link-lost')
    expect(within(card).getByRole('status')).toHaveTextContent("Troupe Connect lost HOME's link")
    fireEvent.click(within(card).getByRole('button', { name: 'Link again' }))
    expect(actions.linkCurrentHost).toHaveBeenCalledWith({ displayName: 'HOME' })
    expect(actions.unlinkCurrentHost).not.toHaveBeenCalled()
  })

  it('computer limit: the one action points at Your computers', () => {
    useTroupeConnectStore.setState({
      session: SESSION,
      entitlement: { plan: 'free', maxHosts: 3, activeHosts: 3 },
      quotaExceeded: { plan: 'free', maxHosts: 3, activeHosts: 3, message: 'limit' },
      error: 'limit'
    })
    render(<RemoteAccessSettings />)
    const card = document.getElementById('remote-access-status')!
    expect(within(card).getByRole('status')).toHaveTextContent('3 of 3 computers')
    fireEvent.click(within(card).getByRole('button', { name: 'Remove one, or go Pro' }))
    expect(document.getElementById('remote-access-computers')!.className).toContain(
      'ring-foreground/[0.12]'
    )
  })

  it('administrator off: the hero says who to ask, and Your computers goes', () => {
    remotePolicyRef.current = 'off'
    render(<RemoteAccessSettings />)
    const card = document.getElementById('remote-access-status')!
    expect(within(card).getByRole('status')).toHaveTextContent('Turned off by your admin')
    expect(within(card).getByText('Ask your admin')).toBeInTheDocument()
    expect(within(card).queryByRole('button')).toBeNull()
    expect(document.getElementById('remote-access-computers')).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: /Advanced/ }))
    expect(screen.getByText('Your administrator turned off remote access.')).toBeInTheDocument()
    expect(screen.queryByRole('switch', { name: 'End-to-end encrypted only' })).toBeNull()
    expect(screen.getByRole('switch', { name: 'Let my devices make changes' })).toBeDisabled()
  })

  it('opens Add a device when the popover asked for it, once (#2859 review)', () => {
    requestRemoteAccessPageIntent({ kind: 'add-device' })
    render(<RemoteAccessSettings />)
    expect(screen.getByRole('dialog', { name: 'Add a device' })).toBeInTheDocument()
    expect(useRemoteAccessSetupStore.getState().pageIntent).toBeNull()
  })

  it("not set up, Add a device's Change for GitHub lands on Set up", async () => {
    useTroupeConnectStore.setState({ session: SESSION })
    requestRemoteAccessPageIntent({ kind: 'add-device' })
    render(<RemoteAccessSettings />)
    const dialog = screen.getByRole('dialog', { name: 'Add a device' })
    expect(
      within(dialog).getByText('Turn on Reachable through Troupe Connect first.')
    ).toBeInTheDocument()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Change' }))
    await waitFor(() => expect(screen.getByRole('button', { name: 'Set up' })).toHaveFocus())
  })

  it('focuses Your computers when the popover asked for it', () => {
    signedInLinked()
    requestRemoteAccessPageIntent({ kind: 'focus', anchor: 'remote-access-computers' })
    render(<RemoteAccessSettings />)
    const computers = document.getElementById('remote-access-computers')!
    expect(computers.className).toContain('ring-foreground/[0.12]')
    expect(useRemoteAccessSetupStore.getState().pageIntent).toBeNull()
  })

  it('Your computers: this computer first and once, then online A–Z, then offline with why', () => {
    signedInLinked()
    render(<RemoteAccessSettings />)
    const list = document.getElementById('remote-access-computers')!
    const self = within(list).getByTestId('this-computer-row')
    expect(within(self).getByText('HOME')).toBeInTheDocument()
    expect(within(self).getByText('This computer')).toBeInTheDocument()
    expect(within(self).getByText('Online · 1 project')).toBeInTheDocument()
    const rows = within(list).getAllByTestId(/^computer-row-/)
    expect(rows.map((r) => r.dataset.testid)).toEqual([
      'computer-row-studio-mac',
      'computer-row-build-box'
    ])
    expect(within(rows[0]).getByText('Online · 2 projects')).toBeInTheDocument()
    expect(within(rows[0]).getByRole('button', { name: 'Open' })).toBeInTheDocument()
    expect(
      within(rows[1]).getByText(/^Offline · Troupe isn't running there · Last seen/)
    ).toBeInTheDocument()
    expect(within(rows[1]).queryByRole('button', { name: 'Open' })).toBeNull()
    expect(screen.getByText('3 of 3')).toBeInTheDocument()
  })

  it('signed out, Your computers still holds this computer and says how others appear', () => {
    render(<RemoteAccessSettings />)
    const list = document.getElementById('remote-access-computers')!
    expect(within(list).getByTestId('this-computer-row')).toHaveTextContent('HOME')
    expect(
      within(list).getByText('Sign in during setup and your other computers appear here.')
    ).toBeInTheDocument()
  })

  it('renames this computer from its menu: Enter saves, Escape cancels', async () => {
    signedInLinked()
    render(<RemoteAccessSettings />)
    const self = screen.getByTestId('this-computer-row')
    const openMenu = (): void =>
      fireEvent.pointerDown(within(self).getByRole('button', { name: 'More for HOME' }), {
        button: 0,
        ctrlKey: false
      })
    openMenu()
    expect(
      await screen.findByRole('menuitem', { name: 'Disconnect from my account' })
    ).toBeVisible()
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }))
    const input = within(self).getByRole('textbox', { name: 'Name' })
    expect(input).toHaveValue('HOME')
    fireEvent.keyDown(input, { key: 'Escape' })
    expect(within(self).queryByRole('textbox')).toBeNull()
    expect(actions.updateCurrentHostSettings).not.toHaveBeenCalled()
    openMenu()
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    const again = within(self).getByRole('textbox', { name: 'Name' })
    fireEvent.change(again, { target: { value: 'studio' } })
    fireEvent.submit(again)
    await waitFor(() =>
      expect(actions.updateCurrentHostSettings).toHaveBeenCalledWith({ displayName: 'studio' })
    )
  })

  it('+ Add a computer opens the shared steps in a dialog with the free spots left', async () => {
    signedInLinked()
    render(<RemoteAccessSettings />)
    fireEvent.click(screen.getByRole('button', { name: 'Add a computer' }))
    const dialog = screen.getByRole('dialog', { name: 'Add a computer' })
    expect(within(dialog).getByText('Open it from here like HOME.')).toBeInTheDocument()
    expect(within(dialog).getByText('Free plan: 0 of 3 spots left.')).toBeInTheDocument()
    expect(within(dialog).getByRole('tab', { name: 'It has a screen' })).toBeInTheDocument()
    fireEvent.click(within(dialog).getByText('Close', { selector: 'button' }))
    expect(screen.queryByRole('dialog', { name: 'Add a computer' })).toBeNull()
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Add a computer' })).toHaveFocus()
    )
  })

  it('Advanced holds how devices connect, your own server, the folder and the write level, in order', () => {
    render(<RemoteAccessSettings />)
    fireEvent.click(screen.getByRole('button', { name: /Advanced/ }))
    const card = document.getElementById('remote-access-advanced')!
    const ids = [
      'remote-access-web-address',
      'remote-access-e2ee-only',
      'remote-access-server-url',
      'remote-access-token-sign-in',
      'remote-access-workspace-folder',
      'remote-access-device-writes'
    ].map((id) => card.querySelector(`#${id}`))
    for (let i = 1; i < ids.length; i++) {
      expect(
        ids[i - 1]!.compareDocumentPosition(ids[i]!) & Node.DOCUMENT_POSITION_FOLLOWING
      ).toBeTruthy()
    }
    expect(
      within(card).getByText(
        'Troupe Connect works everywhere with no setup. Change these only for a direct address, a private network or your own server.'
      )
    ).toBeInTheDocument()
    fireEvent.click(within(card).getByRole('switch', { name: 'Let my devices make changes' }))
    expect(setWritesMock).toHaveBeenCalledWith(true)
  })

  it("Devices' Change opens Advanced and focuses Let my devices make changes", async () => {
    render(<RemoteAccessSettings />)
    fireEvent.click(screen.getByRole('button', { name: 'Change' }))
    await waitFor(() =>
      expect(document.activeElement).toBe(
        screen.getByRole('switch', { name: 'Let my devices make changes' })
      )
    )
  })

  it('signed out, End-to-end encrypted only is off with Sign in', () => {
    render(<RemoteAccessSettings />)
    fireEvent.click(screen.getByRole('button', { name: /Advanced/ }))
    expect(screen.getByRole('switch', { name: 'End-to-end encrypted only' })).toBeDisabled()
    expect(screen.getByText('Sign in with GitHub first.')).toBeInTheDocument()
  })

  it('End-to-end encrypted only disables Web address in place; Change focuses the switch', () => {
    signedInLinked({ e2eeOnly: true })
    render(<RemoteAccessSettings />)
    fireEvent.click(screen.getByRole('button', { name: /Advanced/ }))
    expect(screen.getByText('Off while End-to-end encrypted only is on.')).toBeInTheDocument()
    expect(screen.getByRole('combobox', { name: 'Web address' })).toBeDisabled()
    const row = document.getElementById('remote-access-web-address')!
    fireEvent.click(within(row).getByRole('button', { name: 'Change' }))
    expect(document.activeElement).toBe(
      screen.getByRole('switch', { name: 'End-to-end encrypted only' })
    )
  })

  it('Add a device: Pair without GitHub works through the relay under end-to-end encrypted only (H3)', () => {
    signedInLinked({ e2eeOnly: true })
    render(<RemoteAccessSettings />)
    fireEvent.click(screen.getByRole('button', { name: 'Connect a device' }))
    const dialog = screen.getByRole('dialog', { name: 'Add a device' })
    expect(within(dialog).getByRole('radio', { name: /Pair without GitHub/ })).toBeEnabled()
  })

  it('Add a device: Pair without GitHub waits for Troupe Connect under end-to-end encrypted only, with a reason', () => {
    signedInLinked({ e2eeOnly: true, relayConnected: false })
    requestRemoteAccessPageIntent({ kind: 'add-device' })
    render(<RemoteAccessSettings />)
    const dialog = screen.getByRole('dialog', { name: 'Add a device' })
    expect(within(dialog).getByRole('radio', { name: /Pair without GitHub/ })).toBeDisabled()
    expect(
      within(dialog).getByText(
        "Needs Troupe Connect online: End-to-end encrypted only pairs through it. Devices signed in with GitHub don't need this."
      )
    ).toBeInTheDocument()
  })

  it('Add a device: pairing offers only View only while "Let my devices make changes" is off', async () => {
    signedInLinked()
    hostWritesRef.current = false
    const createPairing = vi.fn(async () => ({
      code: 'c',
      url: 'https://x.example/pair#c',
      expiresAt: Date.now() + 60_000,
      access: 'view-only' as const
    }))
    render(<RemoteAccessSettings transport={{ createPairing }} />)
    fireEvent.click(screen.getByRole('button', { name: 'Connect a device' }))
    const dialog = screen.getByRole('dialog', { name: 'Add a device' })
    fireEvent.click(within(dialog).getByRole('radio', { name: /Pair without GitHub/ }))
    expect(await within(dialog).findByRole('radio', { name: 'Full control' })).toBeDisabled()
  })

  it('Add a device: a view-only browser cannot pair another device', () => {
    signedInLinked()
    render(<RemoteAccessSettings transport={{ getAuthenticatedDeviceAccess: () => 'view-only' }} />)
    fireEvent.click(screen.getByRole('button', { name: 'Connect a device' }))
    const dialog = screen.getByRole('dialog', { name: 'Add a device' })
    expect(within(dialog).getByRole('radio', { name: /Pair without GitHub/ })).toBeDisabled()
  })

  it('re-reads every 30 s while open', async () => {
    vi.useFakeTimers()
    render(<RemoteAccessSettings />)
    expect(actions.initialize).toHaveBeenCalled()
    expect(actions.refresh).not.toHaveBeenCalled()
    await act(async () => {
      vi.advanceTimersByTime(REMOTE_ACCESS_REFRESH_MS)
    })
    expect(actions.refresh).toHaveBeenCalledTimes(1)
  })

  it('signing in shows the browser wait, and Cancel stops it', async () => {
    tauriRef.current = true
    actions.signInViaSystemBrowser.mockImplementationOnce(async () => {
      useTroupeConnectStore.setState({ loading: true })
      return false
    })
    render(<RemoteAccessSettings />)
    const account = document.getElementById('remote-access-account')!
    fireEvent.click(within(account).getByRole('button', { name: 'Sign in with GitHub' }))
    expect(await screen.findByText('Finish signing in in your browser…')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(actions.cancelSignIn).toHaveBeenCalled()
  })

  it('a failed sign-in shows the danger notice with Try again', async () => {
    tauriRef.current = true
    actions.signInViaSystemBrowser.mockImplementationOnce(async () => {
      useTroupeConnectStore.setState({ loading: false, error: 'boom' })
      return false
    })
    render(<RemoteAccessSettings />)
    const account = document.getElementById('remote-access-account')!
    fireEvent.click(within(account).getByRole('button', { name: 'Sign in with GitHub' }))
    expect(await screen.findByText("Couldn't sign in. Try again.")).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })

  it('saves the Connect URL through the host write, from Advanced', async () => {
    render(<RemoteAccessSettings />)
    fireEvent.click(screen.getByRole('button', { name: /Advanced/ }))
    fireEvent.change(screen.getByLabelText('Troupe Connect server'), {
      target: { value: 'https://connect.self.test:8443' }
    })
    const row = document.getElementById('remote-access-server-url')!
    fireEvent.click(within(row).getByRole('button', { name: 'Save' }))
    await waitFor(() =>
      expect(actions.saveConnectUrl).toHaveBeenCalledWith('https://connect.self.test:8443')
    )
  })

  it('keeps sign-in disabled, with a reason, while the host saves the Connect URL', () => {
    useTroupeConnectStore.setState({ savingConnectUrl: true })
    render(<RemoteAccessSettings />)
    const account = document.getElementById('remote-access-account')!
    expect(within(account).getByRole('button', { name: 'Sign in with GitHub' })).toBeDisabled()
    expect(within(account).getByRole('status')).toHaveTextContent(
      'Saving the Troupe Connect server on this computer'
    )
  })
})

describe('statusCardState', () => {
  const base = {
    adminOff: false,
    signedIn: true,
    linked: true,
    relayConnected: true,
    linkLost: false,
    limitReached: false,
    webUrl: null,
    hostWrites: false
  }
  it.each([
    [{}, 'online-view-only'],
    [{ hostWrites: true }, 'online-changes'],
    [{ hostWrites: null }, 'online'],
    [{ relayConnected: false }, 'connecting'],
    [{ relayConnected: false, linkLost: true }, 'link-lost'],
    [{ signedIn: false, linkLost: true }, 'signed-out'],
    [{ signedIn: false }, 'signed-out'],
    [{ linked: false, limitReached: true }, 'limit'],
    [{ linked: false, webUrl: 'https://x.trycloudflare.com' }, 'online-web-only'],
    [{ linked: false, signedIn: false }, 'not-set-up'],
    [{ adminOff: true }, 'admin-off']
  ] as const)('%o -> %s', (patch, expected) => {
    expect(statusCardState({ ...base, ...patch })).toBe(expected)
  })
})

describe('restartDesktopRemote', () => {
  const RUNNING = {
    running: true,
    url: 'http://127.0.0.1:5123',
    port: 5123,
    bindMode: 'all' as const,
    bindHost: '0.0.0.0',
    tunnelUrl: 'https://old.example.com',
    tunnelMode: { mode: 'external' as const, url: 'https://old.example.com' },
    allowWrites: true,
    remotePolicy: 'unrestricted' as const
  }
  const STOPPED = { ...RUNNING, running: false, url: null, port: null, tunnelUrl: null }
  beforeEach(() => {
    remoteApi.start.mockReset()
    remoteApi.stop.mockReset()
    remoteApi.status.mockReset()
    remoteApi.status.mockResolvedValue({ success: false, error: 'not in this test' })
    remoteApi.stop.mockResolvedValue({ success: true, data: STOPPED })
    useRemoteStatusStore.setState({ status: RUNNING, allowWritesChoice: true })
  })

  it('a queued Same Wi-Fi change does nothing once remote access is off', async () => {
    useRemoteStatusStore.setState({ status: STOPPED })
    await restartDesktopRemote({ bindMode: 'all' })
    expect(remoteApi.stop).not.toHaveBeenCalled()
    expect(remoteApi.start).not.toHaveBeenCalled()
  })

  it('restores the tunnel selection captured before the change when status lacks it', async () => {
    const { tunnelMode: _drop, ...noMode } = RUNNING
    useRemoteStatusStore.setState({ status: noMode })
    remoteApi.start
      .mockResolvedValueOnce({ success: false, error: 'tunnel timed out' })
      .mockResolvedValueOnce({ success: true, data: RUNNING })
    await expect(
      restartDesktopRemote(
        { tunnelMode: { mode: 'quick' } },
        { mode: 'external', url: 'https://old.example.com' }
      )
    ).rejects.toThrow('tunnel timed out')
    expect(remoteApi.start).toHaveBeenLastCalledWith(
      expect.objectContaining({
        tunnelMode: { mode: 'external', url: 'https://old.example.com' }
      })
    )
  })

  it('restores the selection the host reports before the change, over a stale capture', async () => {
    const { tunnelMode: _drop, ...noMode } = RUNNING
    useRemoteStatusStore.setState({ status: noMode })
    remoteApi.status.mockResolvedValue({
      success: true,
      data: { ...RUNNING, tunnelMode: { mode: 'external', url: 'https://a.example.com' } }
    })
    remoteApi.start
      .mockResolvedValueOnce({ success: false, error: 'tunnel timed out' })
      .mockResolvedValueOnce({ success: true, data: RUNNING })
    await expect(
      restartDesktopRemote({ tunnelMode: { mode: 'quick' } }, { mode: 'quick' })
    ).rejects.toThrow('tunnel timed out')
    expect(remoteApi.status.mock.invocationCallOrder[0]).toBeLessThan(
      remoteApi.stop.mock.invocationCallOrder[0]
    )
    expect(remoteApi.start).toHaveBeenLastCalledWith(
      expect.objectContaining({ tunnelMode: { mode: 'external', url: 'https://a.example.com' } })
    )
  })

  it('starts the previous listener again when the new address fails', async () => {
    remoteApi.start
      .mockResolvedValueOnce({ success: false, error: 'tunnel timed out' })
      .mockResolvedValueOnce({ success: true, data: RUNNING })
    await expect(restartDesktopRemote({ tunnelMode: { mode: 'quick' } })).rejects.toThrow(
      'tunnel timed out'
    )
    expect(remoteApi.start).toHaveBeenLastCalledWith({
      bindMode: 'all',
      tunnelMode: { mode: 'external', url: 'https://old.example.com' },
      allowWrites: true
    })
    expect(useRemoteStatusStore.getState().status?.running).toBe(true)
  })

  it('names both failures when the previous listener cannot start again', async () => {
    remoteApi.start
      .mockResolvedValueOnce({ success: false, error: 'tunnel timed out' })
      .mockResolvedValueOnce({ success: false, error: 'port in use' })
    await expect(restartDesktopRemote({ tunnelMode: { mode: 'quick' } })).rejects.toThrow(
      /tunnel timed out.*port in use.*Remote access is off/
    )
    expect(useRemoteStatusStore.getState().status?.running).toBe(false)
  })

  it('waits for an earlier write-level change and restarts at the level it left', async () => {
    remoteApi.start.mockImplementation(async (opts: { allowWrites?: boolean }) => ({
      success: true,
      data: { ...RUNNING, allowWrites: Boolean(opts.allowWrites) }
    }))
    let release!: () => void
    const writesOff = withDesktopRemoteLock(async () => {
      await new Promise<void>((resolve) => {
        release = resolve
      })
      useRemoteStatusStore.setState({ status: { ...RUNNING, allowWrites: false } })
    })
    const restart = restartDesktopRemote({ bindMode: 'localhost' })
    await Promise.resolve()
    expect(remoteApi.stop).not.toHaveBeenCalled()
    release()
    await writesOff
    await restart
    expect(remoteApi.start).toHaveBeenCalledWith(
      expect.objectContaining({ bindMode: 'localhost', allowWrites: false })
    )
  })

  it('shows a Same Wi-Fi failure on the page and clears it on the next try', async () => {
    tauriRef.current = true
    remoteStatusRef.current = RUNNING
    remoteApi.start
      .mockResolvedValueOnce({ success: false, error: 'port in use' })
      .mockResolvedValueOnce({ success: false, error: 'still busy' })
    try {
      render(<RemoteAccessSettings />)
      fireEvent.click(screen.getByRole('button', { name: /Advanced/ }))
      fireEvent.click(screen.getByRole('switch', { name: 'Same Wi-Fi' }))
      expect(await screen.findByText(/port in use.*still busy/)).toBeInTheDocument()
      useRemoteStatusStore.setState({ status: RUNNING })
      remoteApi.start.mockResolvedValue({
        success: true,
        data: { ...RUNNING, bindMode: 'localhost' }
      })
      fireEvent.click(screen.getByRole('switch', { name: 'Same Wi-Fi' }))
      await waitFor(() => expect(screen.queryByText(/port in use/)).toBeNull())
    } finally {
      tauriRef.current = false
      remoteStatusRef.current = null
    }
  })
})
