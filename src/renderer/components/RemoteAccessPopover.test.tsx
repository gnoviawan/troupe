import type { ConnectLinkStatus } from '@shared/types/generated/protocol'
import type { RemoteStatus } from '@shared/types/ipc.types'
import { fireEvent, render, screen, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useRemoteAccessSetupStore } from '@/components/settings/remote-access/setup-store'
import { TooltipProvider } from '@/components/ui/tooltip'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { useRemoteStatusStore } from '@/stores/remote-status-store'
import { useSettingsModalStore } from '@/stores/settings-modal-store'
import { RemoteAccessPopover } from './RemoteAccessPopover'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

vi.mock('@/lib/tauri-runtime', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/tauri-runtime')>()),
  isTauriContext: () => true
}))

const { hostWritesRef, setAllowWrites } = vi.hoisted(() => ({
  hostWritesRef: { current: false as boolean | null },
  setAllowWrites: vi.fn(async () => {})
}))
vi.mock('@/hooks/use-host-remote-writes', () => ({
  withDesktopRemoteLock: <T,>(run: () => Promise<T>) => run(),
  useHostRemoteWrites: () => hostWritesRef.current,
  useSetHostRemoteWrites: () => ({
    saving: false,
    error: null,
    unavailableReason: null,
    setAllowWrites
  })
}))

const STOPPED: RemoteStatus = {
  running: false,
  url: 'http://127.0.0.1:5123',
  port: 5123,
  bindMode: 'localhost',
  bindHost: '127.0.0.1',
  tunnelUrl: null,
  allowWrites: false,
  remotePolicy: 'unrestricted'
}

const HOST: ConnectLinkStatus = {
  connectUrl: 'https://connect.usetroupe.dev',
  displayName: 'HOME',
  e2eeOnly: false,
  hostId: 'host-local',
  linked: false,
  relayConnected: false,
  workspaceRoot: '/w'
}

const SESSION = {
  connectUrl: 'https://connect.usetroupe.dev',
  sessionToken: 't',
  issuerPublicSpki: 'spki',
  user: { githubUserId: 1, githubLogin: 'ana-dev', avatarUrl: null }
}

const initialize = vi.fn(async () => {})

function state(over: {
  remote?: Partial<RemoteStatus>
  host?: Partial<ConnectLinkStatus>
  signedIn?: boolean
}): void {
  useRemoteStatusStore.setState({ status: { ...STOPPED, ...over.remote } })
  useTroupeConnectStore.setState({
    initialize,
    loading: false,
    linkingHost: false,
    session: over.signedIn ? SESSION : null,
    hostStatus: { ...HOST, ...over.host },
    entitlement: null,
    fleetHosts: [],
    quotaExceeded: null,
    meta: null
  })
}

function renderPopover(): HTMLElement {
  render(
    <TooltipProvider>
      <RemoteAccessPopover />
    </TooltipProvider>
  )
  fireEvent.click(screen.getByRole('button', { name: 'Remote access' }))
  return screen.getByTestId('remote-access-popover')
}

const ONLINE = { signedIn: true, host: { linked: true, relayConnected: true } }

describe('RemoteAccessPopover (compact status popover, #2840)', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    hostWritesRef.current = false
    useRemoteAccessSetupStore.setState({
      open: false,
      startStep: null,
      source: null,
      pageIntent: null
    })
    useSettingsModalStore.setState({ view: null, appPage: null })
  })

  it('link lost: says so and Link again relinks this computer', () => {
    const linkCurrentHost = vi.fn(async () => true)
    state({ signedIn: true, host: { linked: true, relayConnected: false, linkLost: true } })
    useTroupeConnectStore.setState({ linkCurrentHost })
    const popover = renderPopover()
    expect(popover).toHaveAttribute('data-state-name', 'link-lost')
    expect(within(popover).getByRole('status')).toHaveTextContent("Troupe Connect lost HOME's link")
    fireEvent.click(within(popover).getByRole('button', { name: 'Link again' }))
    expect(linkCurrentHost).toHaveBeenCalledWith({ displayName: 'HOME' })
  })

  it('off: the status line and Set up remote access, which starts the guided flow', () => {
    state({})
    const popover = renderPopover()
    expect(initialize).toHaveBeenCalled()
    expect(popover).toHaveAttribute('data-state-name', 'not-set-up')
    expect(within(popover).getByRole('status')).toHaveTextContent('Remote access is off')
    // The tunnel form and the old switches left the popover.
    expect(within(popover).queryByRole('switch')).toBeNull()
    expect(within(popover).queryByText(/Web address|Quick|Enable remote access/)).toBeNull()

    fireEvent.click(within(popover).getByRole('button', { name: 'Set up remote access' }))
    expect(useRemoteAccessSetupStore.getState()).toMatchObject({
      open: true,
      source: 'popover',
      startStep: null
    })
  })

  it('online, view only: Open on another device jumps to the QR step', () => {
    state(ONLINE)
    const popover = renderPopover()
    expect(within(popover).getByRole('status')).toHaveTextContent('HOME is online')
    expect(popover).toHaveTextContent(
      'Your devices can open it at app.usetroupe.dev. They can only view.'
    )
    const writes = within(popover).getByRole('switch', { name: /Let my devices make changes/ })
    expect(writes).not.toBeChecked()
    expect(popover).toHaveTextContent('Applies right away.')

    fireEvent.click(within(popover).getByRole('button', { name: 'Open on another device' }))
    expect(useRemoteAccessSetupStore.getState()).toMatchObject({ open: true, startStep: 'open' })
  })

  it('the switch applies "Let my devices make changes" right away', () => {
    state(ONLINE)
    const popover = renderPopover()
    fireEvent.click(within(popover).getByRole('switch', { name: /Let my devices make changes/ }))
    expect(setAllowWrites).toHaveBeenCalledWith(true)
  })

  it('online, can make changes: the switch is on and the strip icon is lit', () => {
    hostWritesRef.current = true
    state(ONLINE)
    const popover = renderPopover()
    expect(popover).toHaveTextContent(
      'Your devices can open it at app.usetroupe.dev and make changes.'
    )
    expect(
      within(popover).getByRole('switch', { name: /Let my devices make changes/ })
    ).toBeChecked()
    const icon = screen.getByRole('button', { name: 'Remote access' }).querySelector('svg')
    expect(icon?.getAttribute('class')).toContain('text-connection')
  })

  it('administrator view only: the switch is off and disabled with the reason', () => {
    hostWritesRef.current = true
    state({ ...ONLINE, remote: { remotePolicy: 'view-only' } })
    const popover = renderPopover()
    const writes = within(popover).getByRole('switch', { name: /Let my devices make changes/ })
    expect(writes).toBeDisabled()
    expect(writes).not.toBeChecked()
    expect(popover).toHaveTextContent('Set to view only by your administrator.')
    // The status line follows the same value as the switch (#2983).
    expect(popover).toHaveTextContent(
      'Your devices can open it at app.usetroupe.dev. They can only view.'
    )
    expect(popover).not.toHaveTextContent('and make changes')
  })

  it('while the host setting is unknown, the status line makes no claim about changes', () => {
    hostWritesRef.current = null
    state(ONLINE)
    const popover = renderPopover()
    expect(popover).toHaveTextContent('Your devices can open it at app.usetroupe.dev.')
    expect(popover).not.toHaveTextContent('They can only view.')
    expect(popover).not.toHaveTextContent('and make changes')
    expect(
      within(popover).getByRole('switch', { name: /Let my devices make changes/ })
    ).not.toBeChecked()
  })

  it('signed out while linked: Sign in with GitHub opens the flow at sign-in', () => {
    state({ signedIn: false, host: { linked: true } })
    const popover = renderPopover()
    expect(within(popover).getByRole('status')).toHaveTextContent(
      'Sign in again to keep HOME online'
    )
    fireEvent.click(within(popover).getByRole('button', { name: 'Sign in with GitHub' }))
    expect(useRemoteAccessSetupStore.getState()).toMatchObject({ open: true, startStep: null })
  })

  it('web address only: Open on another device goes to the page (pairing needs it)', () => {
    state({ remote: { running: true, tunnelUrl: 'https://foo.trycloudflare.com#token=x' } })
    const popover = renderPopover()
    expect(popover).toHaveTextContent(
      'Devices you pair can open it at https://foo.trycloudflare.com.'
    )
    fireEvent.click(within(popover).getByRole('button', { name: 'Open on another device' }))
    expect(useRemoteAccessSetupStore.getState().open).toBe(false)
    expect(useSettingsModalStore.getState()).toMatchObject({
      view: 'app',
      appPage: 'remote-access'
    })
    // The page opens Add a device when it mounts (#2859 review).
    expect(useRemoteAccessSetupStore.getState().pageIntent).toEqual({ kind: 'add-device' })
  })

  it('at the computer limit, Show my computers asks the page to focus Your computers', () => {
    state({ signedIn: true })
    useTroupeConnectStore.setState({
      quotaExceeded: { plan: 'free', maxHosts: 3, activeHosts: 3, message: 'limit' }
    })
    const popover = renderPopover()
    expect(within(popover).getByRole('status')).toHaveTextContent("HOME isn't linked")
    fireEvent.click(within(popover).getByRole('button', { name: 'Show my computers' }))
    expect(useSettingsModalStore.getState()).toMatchObject({
      view: 'app',
      appPage: 'remote-access'
    })
    expect(useRemoteAccessSetupStore.getState().pageIntent).toEqual({
      kind: 'focus',
      anchor: 'remote-access-computers'
    })
  })

  it('administrator off: the status says so and offers only the settings link', () => {
    state({ remote: { remotePolicy: 'off' } })
    const popover = renderPopover()
    expect(within(popover).getByRole('status')).toHaveTextContent('Remote access is turned off')
    expect(within(popover).queryByRole('switch')).toBeNull()
    expect(
      within(popover)
        .getAllByRole('button')
        .map((b) => b.textContent)
    ).toEqual(['Remote access settings'])
  })

  it('Remote access settings opens the page', () => {
    state({})
    const popover = renderPopover()
    fireEvent.click(within(popover).getByRole('button', { name: 'Remote access settings' }))
    expect(useSettingsModalStore.getState()).toMatchObject({
      view: 'app',
      appPage: 'remote-access'
    })
  })
})
