import type {
  ConnectLinkStatus,
  DeviceAccess,
  DevicePublic
} from '@shared/types/generated/protocol'
import type { RemoteStatus } from '@shared/types/ipc.types'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useRemoteAccessSetupStore } from '@/components/settings/remote-access/setup-store'
import { TooltipProvider } from '@/components/ui/tooltip'
import {
  _resetDeviceTrustStoreForTesting,
  recordPendingApprovalCode
} from '@/hooks/use-device-trust'
import type { AcpTransport } from '@/lib/acp-transport'
import { type SavedHost, savedHostsStore } from '@/lib/saved-hosts'
import type { FleetHostRecord } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { useShownConnectionStore } from '@/stores/connection-status-store'
import { useRemoteStatusStore } from '@/stores/remote-status-store'
import { useSettingsModalStore } from '@/stores/settings-modal-store'
import { RemoteAccessPopover } from './RemoteAccessPopover'

const { desktopRef, transportRef, saved, switchHost } = vi.hoisted(() => ({
  desktopRef: { current: true },
  transportRef: { current: null as Partial<AcpTransport> | null },
  saved: new Map<string, SavedHost>(),
  switchHost: vi.fn()
}))

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('@/lib/tauri-runtime', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/tauri-runtime')>()),
  isTauriContext: () => desktopRef.current
}))
vi.mock('@/hooks/use-server-remote-policy', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/hooks/use-server-remote-policy')>()),
  useServerRemotePolicy: () => 'unrestricted'
}))
vi.mock('@/hooks/use-server-admits-remote-writes', () => ({
  useServerAdmitsRemoteWrites: () => true
}))
vi.mock('@/lib/acp-transport', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/acp-transport')>()),
  getAcpTransport: () => transportRef.current
}))
vi.mock('@/lib/host-context', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/host-context')>()),
  switchHost
}))
vi.mock('@/lib/saved-hosts', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/saved-hosts')>()
  // One store, as the app's singleton is: the picker's effects key on it.
  const store = actual.createSavedHostStore({
    getAll: async () => [...saved.values()],
    put: async (host) => {
      saved.set(host.id, host)
    },
    delete: async (id) => {
      saved.delete(id)
    },
    clear: async () => saved.clear()
  })
  return { ...actual, savedHostsStore: () => store }
})

const RUNNING: RemoteStatus = {
  running: true,
  url: 'http://127.0.0.1:5123',
  port: 5123,
  bindMode: 'localhost',
  bindHost: '127.0.0.1',
  tunnelUrl: null,
  allowWrites: true,
  remotePolicy: 'unrestricted'
}

const HOST: ConnectLinkStatus = {
  connectUrl: 'https://connect.usetroupe.dev',
  displayName: 'contabo',
  e2eeOnly: false,
  hostId: 'host-contabo',
  linked: false,
  relayConnected: false,
  workspaceRoot: '/w'
}

const SESSION = {
  connectUrl: 'https://connect.usetroupe.dev',
  sessionToken: 't',
  issuerPublicSpki: 'spki',
  user: { githubUserId: 1, githubLogin: 'gnoviawan', avatarUrl: null }
}

const PHONE: DevicePublic = {
  id: 'dev-phone',
  name: 'Safari on iPhone',
  platform: 'iOS',
  firstSeen: 1_700_000_000_000,
  lastSeen: 1_700_000_000_000,
  access: 'view-only',
  approval: 'pending',
  revoked: false
}

const HOME: FleetHostRecord = {
  hostId: 'host-home',
  displayName: 'HOME',
  publicSpki: 'spki-home',
  e2eeOnly: false,
  online: false,
  relayConnected: false,
  lastSeenAtMs: 1_700_000_000_000,
  managedHostname: null,
  routes: [],
  repos: []
}

/** HOME, saved on this device as a paired computer. */
async function saveHome(): Promise<void> {
  await savedHostsStore().upsertHost(
    { id: 'host-home', displayName: 'HOME', publicSpki: 'spki-home', generation: 1 },
    [{ url: 'https://home.example.com', kind: 'tunnel', source: 'advertised' }]
  )
}

/** A host with `devices`; Allow and Deny change them as the server would. */
function deviceHost(devices: DevicePublic[]) {
  let list = devices
  const update = (id: string, patch: Partial<DevicePublic>): DevicePublic => {
    list = list.map((d) => (d.id === id ? { ...d, ...patch } : d))
    return list.find((d) => d.id === id) as DevicePublic
  }
  return {
    listDevices: vi.fn(async () => list),
    approveDevice: vi.fn(async (id: string, _code: string, access: DeviceAccess) =>
      update(id, { approval: 'approved', access })
    ),
    setDeviceAccess: vi.fn(async (id: string, access: DeviceAccess) => update(id, { access })),
    rejectDevice: vi.fn(async (id: string) => update(id, { approval: 'rejected' })),
    getAuthenticatedDeviceId: () => null,
    onEvent: () => () => {}
  } satisfies Partial<AcpTransport>
}

const initialize = vi.fn(async () => {})

function given(over: {
  host?: Partial<ConnectLinkStatus>
  signedIn?: boolean
  fleet?: FleetHostRecord[]
}): void {
  useRemoteStatusStore.setState({ status: RUNNING })
  useTroupeConnectStore.setState({
    initialize,
    refresh: vi.fn(async () => {}),
    loading: false,
    linkingHost: false,
    session: over.signedIn ? SESSION : null,
    hostStatus: { ...HOST, ...over.host },
    entitlement: over.signedIn ? { plan: 'free', maxHosts: 3, activeHosts: 2 } : null,
    fleetHosts: over.fleet ?? [],
    quotaExceeded: null,
    meta: null
  })
}

function renderRemote(): void {
  render(
    <TooltipProvider>
      <RemoteAccessPopover />
    </TooltipProvider>
  )
}

function remoteButton(): HTMLElement {
  return screen.getByTestId('remote-button')
}

function openPopover(): HTMLElement {
  fireEvent.click(remoteButton())
  return screen.getByTestId('remote-popover')
}

const share = (popover: HTMLElement) =>
  within(popover).getByRole('region', { name: 'Share this computer' })
const openList = (popover: HTMLElement) =>
  within(popover).getByRole('region', { name: 'Open another computer' })

const SHARED = { signedIn: true, host: { linked: true, relayConnected: true } }

/** Open a saved computer's … menu the way a pointer does (Radix). */
function openMenu(popover: HTMLElement, name: string): void {
  fireEvent.pointerDown(within(popover).getByRole('button', { name: `More for ${name}` }), {
    button: 0,
    ctrlKey: false
  })
}

beforeEach(() => {
  vi.clearAllMocks()
  desktopRef.current = true
  transportRef.current = deviceHost([])
  saved.clear()
  useShownConnectionStore.setState({ controlChannel: 'connected', terminalChannel: 'connected' })
  useRemoteAccessSetupStore.setState({
    open: false,
    startStep: null,
    source: null,
    pageIntent: null
  })
  useSettingsModalStore.setState({ view: null, appPage: null })
})

afterEach(() => {
  _resetDeviceTrustStoreForTesting()
})

describe('Remote button and popover (build contract 2026-12-18, slice A)', () => {
  it('not set up: a grey Remote button; Set up starts the guided flow', () => {
    given({})
    renderRemote()
    expect(remoteButton()).toHaveAccessibleName('Remote')
    expect(remoteButton()).toHaveTextContent('Remote')
    expect(remoteButton()).toHaveAttribute('data-lamp', 'muted')

    const popover = openPopover()
    expect(initialize).toHaveBeenCalled()
    expect(within(popover).getByRole('heading', { name: 'Remote' })).toBeInTheDocument()
    expect(within(share(popover)).getByRole('status')).toHaveTextContent('Remote access is off')
    expect(share(popover)).toHaveTextContent(
      'Open contabo from your phone or another computer. Two steps, about a minute.'
    )
    expect(openList(popover)).toHaveTextContent(
      'Sign in during setup and your other computers appear here.'
    )
    expect(within(popover).queryByRole('button', { name: 'Add a computer' })).toBeNull()

    fireEvent.click(within(popover).getByRole('button', { name: 'Set up' }))
    expect(useRemoteAccessSetupStore.getState()).toMatchObject({ open: true, source: 'popover' })
  })

  it('connecting: the line waits, with no action', () => {
    given({ signedIn: true, host: { linked: true, relayConnected: false } })
    renderRemote()
    expect(remoteButton()).toHaveAttribute('data-lamp', 'spinner')
    const popover = openPopover()
    expect(within(share(popover)).getByRole('status')).toHaveTextContent('Connecting contabo…')
    expect(share(popover)).toHaveTextContent('This takes a few seconds.')
    expect(within(share(popover)).queryByRole('button')).toBeNull()
  })

  it('online: shared, the Share switch is on, and Connect a device opens Add a device', () => {
    given(SHARED)
    renderRemote()
    expect(remoteButton()).toHaveAttribute('data-lamp', 'connection')
    const popover = openPopover()
    expect(within(popover).getByText('@gnoviawan')).toBeInTheDocument()
    expect(within(share(popover)).getByRole('status')).toHaveTextContent('contabo is shared')
    expect(within(popover).getByRole('switch', { name: 'Share this computer' })).toBeChecked()

    fireEvent.click(within(popover).getByRole('button', { name: 'Connect a device' }))
    expect(useSettingsModalStore.getState()).toMatchObject({
      view: 'app',
      appPage: 'remote-access'
    })
    expect(useRemoteAccessSetupStore.getState().pageIntent).toEqual({ kind: 'add-device' })
  })

  it('turning the Share switch off unlinks this computer from the account', () => {
    const unlinkCurrentHost = vi.fn(async () => {})
    given(SHARED)
    useTroupeConnectStore.setState({ unlinkCurrentHost })
    renderRemote()
    const popover = openPopover()
    fireEvent.click(within(popover).getByRole('switch', { name: 'Share this computer' }))
    expect(unlinkCurrentHost).toHaveBeenCalled()
  })

  it('open another computer: this window, why HOME is offline, then Add a computer', async () => {
    given({ ...SHARED, fleet: [HOME] })
    await saveHome()
    renderRemote()
    const popover = openPopover()
    await within(openList(popover)).findByText('HOME')
    expect(
      within(openList(popover))
        .getAllByRole('listitem')
        .map((row) => row.textContent)
    ).toEqual(['contaboThis window', "HOMETroupe isn't running there"])

    fireEvent.click(within(popover).getByRole('button', { name: 'Add a computer' }))
    const sheet = await screen.findByRole('dialog', { name: 'Add a computer' })
    expect(sheet).toHaveTextContent('Open it from here like contabo.')
    expect(sheet).toHaveTextContent('Free plan: 1 of 3 spots left.')
    expect(within(sheet).getByRole('tab', { name: 'It has a screen' })).toBeInTheDocument()
    // The footer's Close, beside the corner ✕ every sheet has.
    const close = within(sheet)
      .getAllByRole('button', { name: 'Close' })
      .find((button) => button.textContent === 'Close')
    fireEvent.click(close as HTMLElement)
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Add a computer' })).toBeNull())
  })

  it('on the web, picking another computer opens it in this window', async () => {
    desktopRef.current = false
    given({ ...SHARED, fleet: [{ ...HOME, online: true }] })
    await saveHome()
    renderRemote()
    const popover = openPopover()
    fireEvent.click(await within(openList(popover)).findByRole('button', { name: 'HOME' }))
    expect(switchHost).toHaveBeenCalledWith('host-home')
  })

  it('a saved computer: its … menu renames it in place, Escape cancels and Enter saves', async () => {
    given({ ...SHARED, fleet: [HOME] })
    await saveHome()
    renderRemote()
    const popover = openPopover()
    await within(openList(popover)).findByText('HOME')
    expect(within(popover).queryByRole('button', { name: 'More for contabo' })).toBeNull()

    openMenu(popover, 'HOME')
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual([
      'Rename',
      'Archive',
      'Remove'
    ])
    fireEvent.click(screen.getByRole('menuitem', { name: 'Rename' }))
    const field = await within(popover).findByRole('textbox', { name: 'Host name' })
    expect(field).toHaveValue('HOME')
    await waitFor(() => expect(field).toHaveFocus())
    fireEvent.keyDown(field, { key: 'Escape' })
    expect(within(popover).queryByRole('textbox', { name: 'Host name' })).toBeNull()
    expect(screen.getByTestId('remote-popover')).toBeInTheDocument()
    expect(saved.get('host-home')?.displayName).toBe('HOME')

    openMenu(popover, 'HOME')
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    const again = await within(popover).findByRole('textbox', { name: 'Host name' })
    fireEvent.change(again, { target: { value: 'Studio' } })
    fireEvent.submit(again)
    expect(await within(openList(popover)).findByText('Studio')).toBeInTheDocument()
    expect(saved.get('host-home')?.displayName).toBe('Studio')
  })

  it('Archive moves a saved computer under Archived, where Unarchive brings it back', async () => {
    given({ ...SHARED, fleet: [HOME] })
    await saveHome()
    renderRemote()
    const popover = openPopover()
    await within(openList(popover)).findByText('HOME')

    openMenu(popover, 'HOME')
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Archive' }))
    const archived = await within(popover).findByRole('list', { name: 'Archived hosts' })
    expect(within(popover).getByText('Archived (local only)')).toBeInTheDocument()
    expect(within(archived).getByRole('button', { name: /^HOME/ })).toBeInTheDocument()
    expect(
      within(within(popover).getByRole('list', { name: 'Open another computer' })).queryByText(
        'HOME'
      )
    ).toBeNull()

    openMenu(popover, 'HOME')
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Unarchive' }))
    await waitFor(() =>
      expect(within(popover).queryByRole('list', { name: 'Archived hosts' })).toBeNull()
    )
    expect(
      within(within(popover).getByRole('list', { name: 'Open another computer' })).getByText('HOME')
    ).toBeInTheDocument()
  })

  it('Remove asks first, Cancel keeps the computer, and Remove deletes it from this device', async () => {
    given({ ...SHARED, fleet: [HOME] })
    await saveHome()
    renderRemote()
    let popover = openPopover()
    await within(openList(popover)).findByText('HOME')

    openMenu(popover, 'HOME')
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }))
    let dialog = await screen.findByRole('alertdialog')
    expect(within(dialog).getByText('Remove host')).toBeInTheDocument()
    expect(dialog).toHaveTextContent(
      'Remove "HOME" from this device? This deletes its saved record, cached chats, and device credential on this device only. Other hosts are not affected.'
    )
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(saved.has('host-home')).toBe(true)

    popover = openPopover()
    await within(openList(popover)).findByText('HOME')
    openMenu(popover, 'HOME')
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Remove' }))
    dialog = await screen.findByRole('alertdialog')
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove' }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(saved.has('host-home')).toBe(false)
    popover = openPopover()
    await waitFor(() => expect(within(openList(popover)).queryByText('HOME')).toBeNull())
  })

  it('a device asking: the button counts it, and Allow, full control lets it in', async () => {
    const transport = deviceHost([PHONE])
    transportRef.current = transport
    given(SHARED)
    renderRemote()
    await waitFor(() => expect(transport.listDevices).toHaveBeenCalled())
    act(() => recordPendingApprovalCode(PHONE.id, '482913'))

    expect(remoteButton()).toHaveAccessibleName('Remote · 1 asking')
    expect(remoteButton()).toHaveAttribute('data-lamp', 'warning')
    expect(screen.getByTestId('remote-button-asking')).toHaveTextContent('1')

    const popover = openPopover()
    const request = within(popover).getByTestId(`remote-request-${PHONE.id}`)
    expect(request).toHaveTextContent('Safari on iPhone wants to join. It should show 482 913.')
    fireEvent.click(within(request).getByRole('button', { name: 'Allow, full control' }))
    await waitFor(() =>
      expect(transport.setDeviceAccess).toHaveBeenCalledWith(PHONE.id, 'full-control')
    )
    expect(transport.approveDevice).toHaveBeenCalledWith(PHONE.id, '482913', 'view-only')
  })

  it('a device asking: View only lets it in as view only, and Deny turns it away', async () => {
    const tablet = { ...PHONE, id: 'dev-tablet', name: 'Chrome on iPad' }
    const transport = deviceHost([PHONE, tablet])
    transportRef.current = transport
    given(SHARED)
    renderRemote()
    await waitFor(() => expect(transport.listDevices).toHaveBeenCalled())
    act(() => {
      recordPendingApprovalCode(PHONE.id, '482913')
      recordPendingApprovalCode(tablet.id, '111222')
    })
    expect(remoteButton()).toHaveAccessibleName('Remote · 2 asking')

    const popover = openPopover()
    const phone = within(popover).getByTestId(`remote-request-${PHONE.id}`)
    fireEvent.click(within(phone).getByRole('button', { name: 'View only' }))
    const pad = within(popover).getByTestId(`remote-request-${tablet.id}`)
    fireEvent.click(within(pad).getByRole('button', { name: 'Deny' }))
    await waitFor(() => expect(transport.rejectDevice).toHaveBeenCalledWith(tablet.id))
    expect(transport.approveDevice).toHaveBeenCalledWith(PHONE.id, '482913', 'view-only')
    expect(transport.setDeviceAccess).not.toHaveBeenCalled()
  })

  it('offline computer: this window lost its computer, and the line says why', () => {
    desktopRef.current = false
    given(SHARED)
    useShownConnectionStore.setState({ controlChannel: 'host-offline' })
    renderRemote()
    expect(remoteButton()).toHaveAttribute('data-lamp', 'muted')
    const popover = openPopover()
    expect(within(share(popover)).getByRole('status')).toHaveTextContent('contabo is offline')
    expect(share(popover)).toHaveTextContent("Troupe isn't running on contabo. Start it there.")
    expect(within(share(popover)).queryByRole('button')).toBeNull()
  })

  it('signed out: Sign in again opens the guided flow', () => {
    given({ signedIn: false, host: { linked: true } })
    renderRemote()
    expect(remoteButton()).toHaveAttribute('data-lamp', 'warning')
    const popover = openPopover()
    expect(within(share(popover)).getByRole('status')).toHaveTextContent('You were signed out')
    fireEvent.click(within(popover).getByRole('button', { name: 'Sign in again' }))
    expect(useRemoteAccessSetupStore.getState()).toMatchObject({ open: true, source: 'popover' })
  })

  it('Remote access settings opens the page', () => {
    given({})
    renderRemote()
    const popover = openPopover()
    fireEvent.click(within(popover).getByRole('button', { name: 'Remote access settings' }))
    expect(useSettingsModalStore.getState()).toMatchObject({
      view: 'app',
      appPage: 'remote-access'
    })
  })

  it('keyboard: Tab follows the visual order and Escape closes back to the button', async () => {
    given(SHARED)
    renderRemote()
    const popover = openPopover()
    // Opening focuses the first control; Tab walks the rest in the order they show.
    await waitFor(() =>
      expect(within(popover).getByRole('switch', { name: 'Share this computer' })).toHaveFocus()
    )
    const order = Array.from(popover.querySelectorAll<HTMLElement>('button:not([disabled])')).map(
      (el) => el.getAttribute('aria-label') ?? el.textContent
    )
    expect(order).toEqual([
      'Share this computer',
      'Connect a device',
      'Add a computer',
      'Remote access settings'
    ])
    fireEvent.keyDown(popover, { key: 'Escape' })
    await waitFor(() => expect(screen.queryByTestId('remote-popover')).toBeNull())
    expect(remoteButton()).toHaveFocus()
  })
})
