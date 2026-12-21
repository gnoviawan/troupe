import type {
  ConnectLinkStatus,
  DeviceAccess,
  DevicePublic
} from '@shared/types/generated/protocol'
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { _resetDeviceTrustStoreForTesting } from '@/hooks/use-device-trust'
import { type AcpTransport, AcpTransportError } from '@/lib/acp-transport'
import type { FleetHostRecord } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { useRemoteStatusStore } from '@/stores/remote-status-store'
import {
  RemoteAccessSetupHost,
  SetupRemoteAccessDialog,
  setupPhoneState
} from './SetupRemoteAccessDialog'
import {
  closeRemoteAccessSetup,
  SETUP_RESUME_KEY,
  takeSetupIntent,
  useRemoteAccessSetupStore
} from './setup-store'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

vi.mock('qrcode.react', () => ({
  QRCodeSVG: ({ value }: { value: string }) => <div data-testid="qr-value" data-value={value} />
}))

const { desktop } = vi.hoisted(() => ({ desktop: { current: true } }))
vi.mock('@/lib/tauri-runtime', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/tauri-runtime')>()),
  isTauriContext: () => desktop.current
}))

const { hostWritesRef, writesSavingRef, setAllowWrites } = vi.hoisted(() => ({
  hostWritesRef: { current: false as boolean | null },
  /** A change to "Let my devices make changes" is out from this window. */
  writesSavingRef: { current: false },
  setAllowWrites: vi.fn(async (_allow: boolean) => true)
}))
const { remoteStart } = vi.hoisted(() => ({ remoteStart: vi.fn() }))
vi.mock('@/lib/tauri-remote-api', () => ({
  remoteServerApi: { start: remoteStart, stop: vi.fn(), status: vi.fn() }
}))
vi.mock('@/hooks/use-host-remote-writes', () => ({
  withDesktopRemoteLock: <T,>(run: () => Promise<T>) => run(),
  useHostRemoteWrites: () => hostWritesRef.current,
  useSetHostRemoteWrites: () => ({
    saving: writesSavingRef.current,
    error: null,
    unavailableReason: null,
    setAllowWrites
  })
}))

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

const fleet = (over: Partial<FleetHostRecord>): FleetHostRecord => ({
  hostId: 'h',
  displayName: 'h',
  publicSpki: 'spki',
  e2eeOnly: false,
  online: true,
  relayConnected: true,
  lastSeenAtMs: Date.now(),
  managedHostname: null,
  routes: [],
  repos: [],
  ...over
})

const actions = {
  initialize: vi.fn(async () => {}),
  refresh: vi.fn(async () => {}),
  signInViaSystemBrowser: vi.fn(async () => true),
  signInDevOrToken: vi.fn(async () => true),
  cancelSignIn: vi.fn(),
  linkCurrentHost: vi.fn(async () => true),
  unlinkCurrentHost: vi.fn(async () => {}),
  updateCurrentHostSettings: vi.fn(async () => {}),
  removeFleetHost: vi.fn(async () => {}),
  saveConnectUrl: vi.fn(async () => {}),
  clearError: vi.fn()
}

function connect(over: {
  signedIn?: boolean
  host?: Partial<ConnectLinkStatus>
  fleetHosts?: FleetHostRecord[]
  quotaExceeded?: { plan: string; maxHosts: number; activeHosts: number; message: string }
}): void {
  useTroupeConnectStore.setState({
    ...actions,
    initialized: true,
    loading: false,
    linkingHost: false,
    error: null,
    signInContinueUrl: null,
    signingIn: false,
    savingConnectUrl: false,
    connectUrl: 'https://connect.usetroupe.dev',
    meta: null,
    session: over.signedIn ? SESSION : null,
    entitlement: null,
    hostStatus: { ...HOST, ...over.host },
    fleetHosts: over.fleetHosts ?? [],
    quotaExceeded: over.quotaExceeded ?? null
  })
}

const reachable = (): void =>
  connect({ signedIn: true, host: { linked: true, relayConnected: true } })

/** A first setup: signed in on an unlinked computer, which the dialog's link links (relay up). */
function linksHere(): void {
  connect({ signedIn: true })
  actions.linkCurrentHost.mockImplementationOnce(async () => {
    useTroupeConnectStore.setState({ hostStatus: { ...HOST, linked: true, relayConnected: true } })
    return true
  })
}

function phoneDevice(over: Partial<DevicePublic> = {}): DevicePublic {
  return {
    id: 'pixel',
    name: 'Pixel 8',
    platform: 'Android',
    firstSeen: Date.now(),
    lastSeen: Date.now(),
    access: 'view-only',
    approval: 'pending',
    revoked: false,
    origin: 'connect',
    ...over
  }
}

/** The host's device list, changed by the calls the dialog makes, and its live events. */
function host(initial: DevicePublic[] = []) {
  let devices = initial
  const handlers = new Map<string, (payload: unknown) => void>()
  const update = (id: string, change: Partial<DevicePublic>): DevicePublic => {
    devices = devices.map((d) => (d.id === id ? { ...d, ...change } : d))
    return devices.find((d) => d.id === id)!
  }
  const transport = {
    listDevices: vi.fn(async () => devices),
    approveDevice: vi.fn(async (id: string, _code: string, access: DeviceAccess) =>
      update(id, { approval: 'approved', access })
    ),
    setDeviceAccess: vi.fn(async (id: string, access: DeviceAccess) => update(id, { access })),
    rejectDevice: vi.fn(async (id: string) => update(id, { approval: 'rejected' })),
    getAuthenticatedDeviceId: () => null,
    getAuthenticatedDeviceAccess: () => null,
    onEvent: (name: string, handler: (payload: unknown) => void) => {
      handlers.set(name, handler)
      return () => handlers.delete(name)
    }
  }
  /** A phone signs in and asks to join, showing `code`. */
  const asks = (device: DevicePublic, code: string): void => {
    devices = [...devices, device]
    act(() => handlers.get('device.paired')?.({ device, approvalCode: code }))
  }
  return { transport: transport as Partial<AcpTransport> & typeof transport, asks }
}

function renderFlow(
  props: { startStep?: 'sign-in' | 'open' | null; transport?: Partial<AcpTransport> } = {}
): { onClose: ReturnType<typeof vi.fn> } {
  const onClose = vi.fn()
  render(
    <SetupRemoteAccessDialog
      open
      startStep={props.startStep ?? null}
      onClose={onClose}
      transport={props.transport ?? host().transport}
    />
  )
  return { onClose }
}

const dialog = (): HTMLElement => screen.getByTestId('remote-access-setup')
const stepLine = (text: string): HTMLElement =>
  within(dialog()).getByText(text, { selector: 'span' })
const WAITING = 'Waiting for your phone. This updates by itself.'

/** The dialog's Tab stops in order, by the words a user reads on each. */
function tabOrder(): string[] {
  return [...dialog().querySelectorAll<HTMLElement>('input, button, a[href]')]
    .filter((el) => !el.hasAttribute('disabled'))
    .map(
      (el) =>
        el.getAttribute('aria-label') ??
        (el.id ? document.querySelector(`label[for="${el.id}"]`)?.textContent : null) ??
        el.querySelector('span.block')?.textContent ??
        el.textContent ??
        ''
    )
}

describe('Set up remote access: two steps, then allow on join', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    desktop.current = true
    hostWritesRef.current = false
    writesSavingRef.current = false
    setAllowWrites.mockResolvedValue(true)
    remoteStart.mockImplementation(async ({ allowWrites }: { allowWrites: boolean }) => ({
      success: true,
      data: { ...useRemoteStatusStore.getState().status, running: true, allowWrites }
    }))
    _resetDeviceTrustStoreForTesting()
    useRemoteStatusStore.setState({
      status: {
        running: false,
        url: '',
        port: 0,
        bindMode: 'localhost',
        bindHost: '127.0.0.1',
        tunnelUrl: null,
        allowWrites: false,
        remotePolicy: 'unrestricted'
      }
    })
  })
  afterEach(() => vi.restoreAllMocks())

  describe('step 1: sign in', () => {
    it("signed out: Step 1 of 2, the computer's name to edit, and Sign in with GitHub", () => {
      connect({})
      renderFlow()
      expect(dialog()).toHaveAttribute('data-step', 'sign-in')
      expect(stepLine('Step 1 of 2')).toBeInTheDocument()
      expect(screen.getByRole('heading', { name: 'Open HOME from anywhere' })).toBeInTheDocument()
      expect(dialog()).toHaveTextContent(
        "Sign in with GitHub so your phone and your other computers can find HOME. Connections are end-to-end encrypted, and GitHub is only used to know it's you."
      )
      expect(screen.getByLabelText("This computer's name")).toHaveValue('HOME')
      expect(screen.getByLabelText("This computer's name")).toHaveFocus()
      expect(tabOrder()).toEqual([
        "This computer's name",
        'Sign in with GitHub',
        'Not now',
        'I run my own server',
        'Close'
      ])
      expect(actions.initialize).toHaveBeenCalled()
    })

    it('Enter in the name field signs in, and the computer links under the typed name', async () => {
      connect({})
      renderFlow()
      const field = screen.getByLabelText("This computer's name")
      fireEvent.change(field, { target: { value: 'studio' } })
      fireEvent.submit(field.closest('form')!)
      expect(actions.signInViaSystemBrowser).toHaveBeenCalled()
      act(() => useTroupeConnectStore.setState({ session: SESSION }))
      await waitFor(() =>
        expect(actions.linkCurrentHost).toHaveBeenCalledWith({ displayName: 'studio' })
      )
    })

    it('signed in before the host status arrives: links under its name, not "This computer"', async () => {
      // A web sign-in's return, or a saved session landing on #setup=remote-access.
      connect({ signedIn: true })
      useTroupeConnectStore.setState({ hostStatus: null })
      renderFlow()
      expect(actions.linkCurrentHost).not.toHaveBeenCalled()
      act(() => useTroupeConnectStore.setState({ hostStatus: HOST }))
      await waitFor(() => expect(actions.linkCurrentHost).toHaveBeenCalled())
      expect(actions.linkCurrentHost.mock.calls).toEqual([[{ displayName: 'HOME' }]])
    })

    it('a name typed before a web sign-in redirect is kept, and the computer links under it on return', async () => {
      window.sessionStorage.clear()
      desktop.current = false
      // jsdom does not navigate; the redirect is only its remembered state.
      vi.spyOn(console, 'error').mockImplementation(() => {})
      connect({})
      useTroupeConnectStore.setState({
        meta: {
          connectPublicUrl: 'https://connect.usetroupe.dev',
          appPublicUrl: window.location.origin,
          issuerPublicSpki: 's',
          defaultMaxHosts: 3,
          proMaxHosts: 15,
          devAuthEnabled: false
        }
      })
      renderFlow()
      fireEvent.change(screen.getByLabelText("This computer's name"), {
        target: { value: 'studio' }
      })
      fireEvent.click(screen.getByRole('button', { name: 'Sign in with GitHub' }))

      // The page comes back signed in, and the flow opens again.
      cleanup()
      useRemoteAccessSetupStore.setState({ open: false, startStep: null, source: null })
      connect({ signedIn: true })
      render(<RemoteAccessSetupHost />)
      await waitFor(() => expect(actions.linkCurrentHost).toHaveBeenCalled())
      expect(actions.linkCurrentHost.mock.calls).toEqual([[{ displayName: 'studio' }]])
      expect(screen.getByLabelText("This computer's name")).toHaveValue('studio')
    })

    it('waits for the browser with Cancel', async () => {
      connect({})
      actions.signInViaSystemBrowser.mockImplementationOnce(async () => {
        useTroupeConnectStore.setState({ loading: true })
        return false
      })
      renderFlow()
      fireEvent.click(screen.getByRole('button', { name: 'Sign in with GitHub' }))
      expect(await screen.findByText('Finish signing in in your browser…')).toBeInTheDocument()
      expect(screen.queryByLabelText("This computer's name")).toBeNull()
      fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
      expect(actions.cancelSignIn).toHaveBeenCalled()
    })

    it('offers Continue to GitHub while it waits when the sign-in tab was blocked', async () => {
      connect({})
      const url = 'https://connect.usetroupe.dev/v1/auth/github/start?poll_ticket=t1'
      actions.signInViaSystemBrowser.mockImplementationOnce(async () => {
        useTroupeConnectStore.setState({ loading: true, signInContinueUrl: url })
        return false
      })
      renderFlow()
      fireEvent.click(screen.getByRole('button', { name: 'Sign in with GitHub' }))
      const link = await screen.findByRole('link', { name: 'Continue to GitHub' })
      expect(link).toHaveAttribute('href', url)
      expect(link).toHaveAttribute('target', '_blank')
      expect(link).toHaveAttribute('rel', 'noopener noreferrer')
      // The opened tab spent the single-use start ticket, so the link goes away.
      fireEvent.click(link)
      await waitFor(() =>
        expect(screen.queryByRole('link', { name: 'Continue to GitHub' })).toBeNull()
      )
      expect(screen.getByText('Finish signing in in your browser…')).toBeInTheDocument()
    })

    it('opened while a sign-in started elsewhere still waits, and Not now cancels it', () => {
      connect({})
      useTroupeConnectStore.setState({ signingIn: true })
      renderFlow()
      expect(screen.getByText('Finish signing in in your browser…')).toBeInTheDocument()
      expect(screen.queryByRole('button', { name: 'Sign in with GitHub' })).toBeNull()
      fireEvent.click(screen.getByRole('button', { name: 'Not now' }))
      expect(actions.cancelSignIn).toHaveBeenCalled()
    })

    it('D14: once signed in, this computer links automatically, then step 2 shows', async () => {
      connect({ signedIn: true })
      actions.linkCurrentHost.mockImplementationOnce(async () => {
        useTroupeConnectStore.setState({ linkingHost: true })
        return true
      })
      renderFlow()
      await waitFor(() =>
        expect(actions.linkCurrentHost).toHaveBeenCalledWith({ displayName: 'HOME' })
      )
      expect(await screen.findByText('Linking HOME…')).toBeInTheDocument()
      act(() => {
        useTroupeConnectStore.setState({
          linkingHost: false,
          hostStatus: { ...HOST, linked: true, relayConnected: true }
        })
      })
      expect(await screen.findByRole('heading', { name: 'Connect your phone' })).toBeVisible()
      expect(stepLine('Step 2 of 2')).toBeInTheDocument()
      expect(actions.linkCurrentHost).toHaveBeenCalledTimes(1)
    })

    it('a failed link says so with Try again, which links again', async () => {
      connect({ signedIn: true })
      actions.linkCurrentHost.mockResolvedValueOnce(false)
      renderFlow()
      expect(await screen.findByText("Couldn't link HOME. Try again.")).toBeInTheDocument()
      fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
      await waitFor(() => expect(actions.linkCurrentHost).toHaveBeenCalledTimes(2))
    })

    it('at the computer limit: the account computers with Disconnect, then it links', async () => {
      connect({
        signedIn: true,
        quotaExceeded: { plan: 'free', maxHosts: 3, activeHosts: 3, message: 'limit' },
        fleetHosts: [
          fleet({ hostId: 'studio', displayName: 'studio-mac' }),
          fleet({ hostId: 'build', displayName: 'build-box' })
        ]
      })
      renderFlow()
      expect(dialog()).toHaveTextContent('Disconnect one to link HOME, or upgrade to Pro.')
      expect(actions.linkCurrentHost).not.toHaveBeenCalled()
      fireEvent.click(screen.getByRole('button', { name: 'Disconnect build-box' }))
      await waitFor(() => expect(actions.removeFleetHost).toHaveBeenCalledWith('build'))
      expect(actions.clearError).toHaveBeenCalled()
    })

    it('I run my own server expands a URL field', () => {
      connect({})
      renderFlow()
      fireEvent.click(screen.getByRole('button', { name: 'I run my own server' }))
      fireEvent.change(screen.getByLabelText('Troupe Connect server'), {
        target: { value: 'https://connect.example.com' }
      })
      fireEvent.click(screen.getByRole('button', { name: 'Save' }))
      expect(actions.saveConnectUrl).toHaveBeenCalledWith('https://connect.example.com')
    })

    it('Not now closes and never unlinks; Esc closes too', () => {
      connect({})
      const { onClose } = renderFlow()
      fireEvent.click(screen.getByRole('button', { name: 'Not now' }))
      expect(onClose).toHaveBeenCalledTimes(1)
      fireEvent.keyDown(dialog(), { key: 'Escape' })
      expect(onClose).toHaveBeenCalledTimes(2)
      expect(actions.unlinkCurrentHost).not.toHaveBeenCalled()
    })
  })

  describe('step 2: connect your phone', () => {
    it('is where a linked computer starts: the QR, the three steps, and it waits', async () => {
      reachable()
      renderFlow()
      expect(dialog()).toHaveAttribute('data-step', 'open')
      expect(stepLine('Step 2 of 2')).toBeInTheDocument()
      expect(screen.getByRole('heading', { name: 'Connect your phone' })).toBeInTheDocument()
      expect(screen.getByTestId('qr-value')).toHaveAttribute(
        'data-value',
        'https://app.usetroupe.dev/c/host-local'
      )
      const lines = within(dialog())
        .getAllByRole('listitem')
        .map((li) => li.textContent)
      expect(lines).toEqual([
        "1Point your phone's camera at the code, or open app.usetroupe.dev",
        '2Sign in as @ana-dev',
        '3Tap HOME'
      ])
      expect(await screen.findByText(WAITING)).toBeVisible()
      expect(tabOrder()).toEqual(['Copy link', "I'll do this later", 'Close'])
      expect(screen.queryByText('What can your devices do?')).toBeNull()
    })

    it('shows no code until the relay is up, then the QR', () => {
      connect({ signedIn: true, host: { linked: true, relayConnected: false } })
      renderFlow()
      expect(screen.getByTestId('setup-connecting')).toHaveTextContent('Connecting HOME…')
      expect(dialog()).toHaveTextContent('This takes a few seconds.')
      expect(screen.queryByTestId('qr-value')).toBeNull()
      expect(screen.queryByRole('button', { name: 'Copy link' })).toBeNull()
      act(() => {
        useTroupeConnectStore.setState({
          hostStatus: { ...HOST, linked: true, relayConnected: true }
        })
      })
      expect(screen.getByTestId('qr-value')).toBeInTheDocument()
      expect(screen.queryByTestId('setup-connecting')).toBeNull()
    })

    it('a self-hosted Connect app address is the QR link and the address to open', () => {
      reachable()
      useTroupeConnectStore.setState({
        meta: {
          connectPublicUrl: 'https://connect.example.com',
          appPublicUrl: 'https://app.example.com/',
          issuerPublicSpki: 's',
          defaultMaxHosts: 3,
          proMaxHosts: 15,
          devAuthEnabled: false
        }
      })
      renderFlow()
      expect(screen.getByTestId('qr-value')).toHaveAttribute(
        'data-value',
        'https://app.example.com/c/host-local'
      )
      expect(dialog()).toHaveTextContent('open app.example.com')
    })

    it("I'll do this later closes", () => {
      reachable()
      const { onClose } = renderFlow()
      fireEvent.click(screen.getByRole('button', { name: "I'll do this later" }))
      expect(onClose).toHaveBeenCalled()
    })

    it('a first setup lets devices make changes and starts remote access, once', async () => {
      linksHere()
      renderFlow()
      expect(await screen.findByRole('heading', { name: 'Connect your phone' })).toBeVisible()
      await waitFor(() => expect(remoteStart).toHaveBeenCalledWith({ allowWrites: true }))
      expect(setAllowWrites).toHaveBeenCalledWith(true)
      expect(useRemoteStatusStore.getState().status?.running).toBe(true)
      expect(remoteStart).toHaveBeenCalledTimes(1)
    })

    it('reopened on a linked computer: Let my devices make changes stays off when the user turned it off', async () => {
      hostWritesRef.current = false
      reachable()
      renderFlow()
      await screen.findByText(WAITING)
      await waitFor(() => expect(remoteStart).toHaveBeenCalledWith({ allowWrites: false }))
      expect(setAllowWrites).not.toHaveBeenCalled()
    })

    it('a first setup waits for a writes change already out, then lets devices make changes', async () => {
      // Turning "Let my devices make changes" off is still out; the host still reads on.
      hostWritesRef.current = true
      writesSavingRef.current = true
      linksHere()
      renderFlow()
      expect(await screen.findByRole('heading', { name: 'Connect your phone' })).toBeVisible()
      expect(setAllowWrites).not.toHaveBeenCalled()

      // It lands: devices may no longer make changes.
      hostWritesRef.current = false
      writesSavingRef.current = false
      act(() => useTroupeConnectStore.setState({ error: null }))
      await waitFor(() => expect(setAllowWrites).toHaveBeenCalledWith(true))
    })

    it('desktop: running remote access with changes allowed is left alone', async () => {
      hostWritesRef.current = true
      useRemoteStatusStore.setState((st) => ({
        status: st.status ? { ...st.status, running: true, allowWrites: true } : st.status
      }))
      reachable()
      renderFlow()
      await screen.findByText(WAITING)
      expect(setAllowWrites).not.toHaveBeenCalled()
      expect(remoteStart).not.toHaveBeenCalled()
    })

    it('desktop: a refused start shows the reason with Try again, which starts it again', async () => {
      remoteStart.mockResolvedValueOnce({ success: false, error: 'Port in use', code: 'X' })
      connect({ signedIn: true, host: { linked: true } })
      renderFlow()
      expect(await screen.findByText('Port in use')).toBeInTheDocument()
      fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
      await waitFor(() => expect(remoteStart).toHaveBeenCalledTimes(2))
      await waitFor(() => expect(screen.queryByText('Port in use')).toBeNull())
    })

    it('administrator view only: devices stay view only and remote access starts so', async () => {
      useRemoteStatusStore.setState((s) => ({
        status: s.status ? { ...s.status, remotePolicy: 'view-only' } : s.status
      }))
      reachable()
      renderFlow()
      await waitFor(() => expect(remoteStart).toHaveBeenCalledWith({ allowWrites: false }))
      expect(setAllowWrites).not.toHaveBeenCalled()
    })
  })

  describe('a device asks to join', () => {
    it('the same dialog asks: the code to check, Full control or View only, Allow and Deny', async () => {
      reachable()
      const { transport, asks } = host()
      renderFlow({ transport })
      await screen.findByText(WAITING)

      asks(phoneDevice(), '482913')
      expect(
        await screen.findByRole('heading', { name: 'Pixel 8 wants to open HOME' })
      ).toBeVisible()
      expect(stepLine('Step 2 of 2')).toBeInTheDocument()
      expect(dialog()).toHaveTextContent('Check that it shows 482 913, then choose what it can do.')
      expect(screen.getByTestId('setup-approval-code')).toHaveTextContent('482 913')
      const full = screen.getByRole('button', { name: /^Full control/ })
      expect(full).toHaveAttribute('aria-pressed', 'true')
      expect(full).toHaveTextContent('Prompt agents, run commands and edit files.')
      expect(full).toHaveFocus()
      expect(screen.getByRole('button', { name: /^View only/ })).toHaveTextContent(
        'Watch chats and terminals, browse files.'
      )
      expect(tabOrder()).toEqual(['Full control', 'View only', 'Allow', 'Deny', 'Close'])
    })

    it('Allow with View only lets it in view only: approved, never raised, then Done', async () => {
      reachable()
      const { transport, asks } = host()
      const { onClose } = renderFlow({ transport })
      await screen.findByText(WAITING)
      asks(phoneDevice(), '482913')
      fireEvent.click(await screen.findByRole('button', { name: /^View only/ }))
      expect(screen.getByRole('button', { name: /^View only/ })).toHaveAttribute(
        'aria-pressed',
        'true'
      )
      fireEvent.click(screen.getByRole('button', { name: 'Allow' }))

      expect(await screen.findByRole('heading', { name: 'Pixel 8 is connected' })).toBeVisible()
      expect(transport.approveDevice).toHaveBeenCalledWith('pixel', '482913', 'view-only')
      expect(transport.setDeviceAccess).not.toHaveBeenCalled()
      expect(dialog()).toHaveTextContent(
        'It can open HOME whenever Troupe runs here, view only. Closing the window keeps sharing on Mac; Quit Troupe stops sharing. Change that or remove it any time in Remote access settings.'
      )
      expect(screen.getByRole('button', { name: 'Done' })).toHaveFocus()
      expect(tabOrder()).toEqual(['Done', 'Connect another device', 'Close'])
      fireEvent.click(screen.getByRole('button', { name: 'Done' }))
      expect(onClose).toHaveBeenCalled()
    })

    it('Allow with Full control lets it in, then raises it to full control', async () => {
      reachable()
      const { transport, asks } = host()
      renderFlow({ transport })
      await screen.findByText(WAITING)
      asks(phoneDevice(), '482913')
      fireEvent.click(await screen.findByRole('button', { name: 'Allow' }))

      expect(await screen.findByRole('heading', { name: 'Pixel 8 is connected' })).toBeVisible()
      expect(transport.approveDevice).toHaveBeenCalledWith('pixel', '482913', 'view-only')
      expect(transport.setDeviceAccess).toHaveBeenCalledWith('pixel', 'full-control')
      expect(dialog()).toHaveTextContent(
        'It can open HOME whenever Troupe runs here, with full control. Closing the window keeps sharing on Mac; Quit Troupe stops sharing. Change that or remove it any time in Remote access settings.'
      )
    })

    it('a failed raise leaves it connected view only, and says why', async () => {
      reachable()
      const { transport, asks } = host()
      transport.setDeviceAccess.mockRejectedValueOnce(new Error('The host refused the change'))
      renderFlow({ transport })
      await screen.findByText(WAITING)
      asks(phoneDevice(), '482913')
      fireEvent.click(await screen.findByRole('button', { name: 'Allow' }))

      expect(await screen.findByRole('heading', { name: 'Pixel 8 is connected' })).toBeVisible()
      expect(dialog()).toHaveTextContent('It can open HOME whenever Troupe runs here, view only.')
      expect(within(dialog()).getByRole('alert')).toBeInTheDocument()
    })

    it('a failed raise still shows a device that enrolled before setup as connected, view only', async () => {
      reachable()
      const { transport } = host([phoneDevice({ firstSeen: 1 })])
      transport.setDeviceAccess.mockRejectedValueOnce(new Error('The host refused the change'))
      renderFlow({ transport })
      fireEvent.change(await screen.findByLabelText('Code shown on Pixel 8'), {
        target: { value: '482913' }
      })
      fireEvent.click(screen.getByRole('button', { name: 'Allow' }))

      expect(await screen.findByRole('heading', { name: 'Pixel 8 is connected' })).toBeVisible()
      expect(dialog()).toHaveTextContent('It can open HOME whenever Troupe runs here, view only.')
      expect(within(dialog()).getByRole('alert')).toBeInTheDocument()
    })

    it('Done waits until Full control is set', async () => {
      reachable()
      const { transport, asks } = host()
      const raiseNow = transport.setDeviceAccess.getMockImplementation()!
      let raise = (): void => {}
      transport.setDeviceAccess.mockImplementationOnce(
        (id, access) =>
          new Promise((resolve) => {
            raise = () => resolve(raiseNow(id, access))
          })
      )
      renderFlow({ transport })
      await screen.findByText(WAITING)
      asks(phoneDevice(), '482913')
      fireEvent.click(await screen.findByRole('button', { name: 'Allow' }))
      await waitFor(() => expect(transport.setDeviceAccess).toHaveBeenCalled())

      // The list reads the device approved, View only, while Full control is still out.
      const reads = transport.listDevices.mock.calls.length
      act(() => window.dispatchEvent(new Event('focus')))
      await waitFor(() => expect(transport.listDevices).toHaveBeenCalledTimes(reads + 1))
      await act(async () => {})
      expect(screen.getByRole('heading', { name: 'Pixel 8 wants to open HOME' })).toBeVisible()
      expect(screen.getByRole('button', { name: 'Allow' })).toBeDisabled()

      await act(async () => raise())
      expect(await screen.findByRole('heading', { name: 'Pixel 8 is connected' })).toBeVisible()
      expect(dialog()).toHaveTextContent('with full control')
    })

    it('a refused Allow does not count: approved elsewhere later, it is not shown as connected here', async () => {
      reachable()
      const { transport } = host([phoneDevice({ firstSeen: 1 })])
      transport.approveDevice.mockRejectedValueOnce(
        new AcpTransportError('INVALID_CODE', 'wrong code')
      )
      renderFlow({ transport })
      fireEvent.change(await screen.findByLabelText('Code shown on Pixel 8'), {
        target: { value: '000000' }
      })
      fireEvent.click(screen.getByRole('button', { name: 'Allow' }))
      expect(await within(dialog()).findByRole('alert')).toBeInTheDocument()

      // Another window approves it with the right code.
      transport.listDevices.mockResolvedValue([phoneDevice({ firstSeen: 1, approval: 'approved' })])
      act(() => window.dispatchEvent(new Event('focus')))
      expect(await screen.findByRole('heading', { name: 'Connect your phone' })).toBeVisible()
      expect(screen.queryByRole('heading', { name: 'Pixel 8 is connected' })).toBeNull()
    })

    it('Deny rejects it, and the dialog waits for a phone again', async () => {
      reachable()
      const { transport, asks } = host()
      renderFlow({ transport })
      await screen.findByText(WAITING)
      asks(phoneDevice(), '482913')
      fireEvent.click(await screen.findByRole('button', { name: 'Deny' }))

      await waitFor(() => expect(transport.rejectDevice).toHaveBeenCalledWith('pixel'))
      expect(await screen.findByRole('heading', { name: 'Connect your phone' })).toBeVisible()
      expect(screen.getByText(WAITING)).toBeVisible()
      expect(transport.approveDevice).not.toHaveBeenCalled()
    })

    it('without a live code it asks for the six digits; Enter in the field allows', async () => {
      reachable()
      const { transport } = host([phoneDevice({ firstSeen: 1 })])
      renderFlow({ transport })
      const field = await screen.findByLabelText('Code shown on Pixel 8')
      expect(field).toHaveFocus()
      expect(dialog()).toHaveTextContent('Check that it shows …, then choose what it can do.')
      expect(screen.getByRole('button', { name: 'Allow' })).toBeDisabled()
      fireEvent.change(field, { target: { value: '48-29 13' } })
      expect(field).toHaveValue('482913')
      fireEvent.submit(field.closest('form')!)
      await waitFor(() =>
        expect(transport.approveDevice).toHaveBeenCalledWith('pixel', '482913', 'view-only')
      )
    })

    it('administrator view only: Full control is locked with the reason', async () => {
      useRemoteStatusStore.setState((s) => ({
        status: s.status ? { ...s.status, remotePolicy: 'view-only' } : s.status
      }))
      reachable()
      const { transport, asks } = host()
      renderFlow({ transport })
      await screen.findByText(WAITING)
      asks(phoneDevice(), '482913')
      const full = await screen.findByRole('button', { name: /^Full control/ })
      expect(full).toBeDisabled()
      expect(full).toHaveTextContent('Set to view only by your administrator.')
      expect(screen.getByRole('button', { name: /^View only/ })).toHaveAttribute(
        'aria-pressed',
        'true'
      )
    })

    it('Connect another device goes back to the code and waits for the next one', async () => {
      reachable()
      const { transport, asks } = host()
      renderFlow({ transport })
      await screen.findByText(WAITING)
      asks(phoneDevice(), '482913')
      fireEvent.click(await screen.findByRole('button', { name: /^View only/ }))
      fireEvent.click(screen.getByRole('button', { name: 'Allow' }))
      fireEvent.click(await screen.findByRole('button', { name: 'Connect another device' }))

      expect(await screen.findByRole('heading', { name: 'Connect your phone' })).toBeVisible()
      expect(screen.getByTestId('qr-value')).toBeInTheDocument()
      asks(phoneDevice({ id: 'ipad', name: 'Safari on iPad' }), '111222')
      expect(
        await screen.findByRole('heading', { name: 'Safari on iPad wants to open HOME' })
      ).toBeVisible()
      // Each device starts on Full control again.
      expect(screen.getByRole('button', { name: /^Full control/ })).toHaveAttribute(
        'aria-pressed',
        'true'
      )
    })

    it('Connect another device shows a second phone that already joined', async () => {
      reachable()
      const opened = Date.now()
      const { transport } = host([
        phoneDevice({ approval: 'approved', firstSeen: opened + 1_000 }),
        phoneDevice({
          id: 'ipad',
          name: 'Safari on iPad',
          approval: 'approved',
          firstSeen: opened + 2_000
        })
      ])
      renderFlow({ transport })
      expect(await screen.findByRole('heading', { name: 'Pixel 8 is connected' })).toBeVisible()
      // A minute later.
      vi.spyOn(Date, 'now').mockReturnValue(opened + 60_000)
      fireEvent.click(screen.getByRole('button', { name: 'Connect another device' }))
      expect(
        await screen.findByRole('heading', { name: 'Safari on iPad is connected' })
      ).toBeVisible()
    })

    it('a device that joins without asking shows as connected with its access', async () => {
      reachable()
      const { transport } = host([
        phoneDevice({ approval: 'approved', access: 'full-control', firstSeen: Date.now() + 1_000 })
      ])
      renderFlow({ transport })
      expect(await screen.findByRole('heading', { name: 'Pixel 8 is connected' })).toBeVisible()
      expect(dialog()).toHaveTextContent('with full control')
    })
  })
})

describe('setupPhoneState', () => {
  const base: DevicePublic = {
    id: 'a',
    name: 'A',
    platform: 'Android',
    firstSeen: 1_000_000,
    lastSeen: 1_000_000,
    access: 'view-only',
    approval: 'approved',
    revoked: false
  }
  const watch = { since: 1_000_000, allowed: [] as string[], settled: [] as string[] }
  const idle = new Set<string>()

  it('a device asking to join comes first, whenever it enrolled, never this one', () => {
    const fresh = { ...base, id: 'fresh', firstSeen: 1_001_000 }
    const asking = { ...base, id: 'asking', firstSeen: 100, approval: 'pending' as const }
    const mine = { ...base, id: 'mine', firstSeen: 50, approval: 'pending' as const }
    expect(setupPhoneState([fresh, asking, mine], watch, 'mine', idle)).toEqual({
      kind: 'asking',
      device: asking
    })
  })

  it('else the first one allowed here or joined since step 2 opened; denied ones drop out', () => {
    const old = { ...base, id: 'old', firstSeen: 900_000 }
    const rejected = { ...base, id: 'no', firstSeen: 1_000_100, approval: 'rejected' as const }
    const revoked = { ...base, id: 'gone', firstSeen: 1_000_100, revoked: true }
    const second = { ...base, id: 'second', firstSeen: 1_002_000 }
    const first = { ...base, id: 'first', firstSeen: 1_001_000 }
    const all = [old, rejected, revoked, second, first]
    expect(setupPhoneState(all, watch, null, idle)).toEqual({ kind: 'done', device: first })
    expect(setupPhoneState(all, { ...watch, allowed: ['old'] }, null, idle)).toEqual({
      kind: 'done',
      device: old
    })
    expect(setupPhoneState([old, rejected, revoked], watch, null, idle)).toEqual({
      kind: 'waiting'
    })
  })

  it('Connect another device moves past the one shown', () => {
    const first = { ...base, id: 'first', firstSeen: 1_001_000 }
    expect(setupPhoneState([first], { ...watch, settled: ['first'] }, null, idle)).toEqual({
      kind: 'waiting'
    })
  })
})

describe('setup intent across a page load', () => {
  beforeEach(() => {
    window.history.replaceState(null, '', '/')
    window.sessionStorage.clear()
    closeRemoteAccessSetup()
  })

  it('first run lands with #setup=remote-access, which is read once and stripped', () => {
    window.history.replaceState(null, '', '/#token=abc&setup=remote-access')
    expect(takeSetupIntent()).toBe(true)
    expect(window.location.hash).toBe('#token=abc')
    expect(takeSetupIntent()).toBe(false)
  })

  it('reads #setup=remote-access when the module loads, before the router sees it', async () => {
    window.history.replaceState(null, '', '/#token=abc&setup=remote-access')
    vi.resetModules()
    const fresh = await import('./setup-store')
    // Stripped at import time, so the hash router never gets it as a path.
    expect(window.location.hash).toBe('#token=abc')
    expect(fresh.consumeBootSetupIntent()).toBe(true)
    expect(fresh.consumeBootSetupIntent()).toBe(false)
  })

  it('a web sign-in that left from the flow resumes it once', () => {
    window.sessionStorage.setItem(SETUP_RESUME_KEY, '1')
    expect(takeSetupIntent()).toBe(true)
    expect(window.sessionStorage.getItem(SETUP_RESUME_KEY)).toBeNull()
  })

  it('closing the flow forgets a pending resume', () => {
    useRemoteAccessSetupStore.setState({ open: true })
    window.sessionStorage.setItem(SETUP_RESUME_KEY, '1')
    closeRemoteAccessSetup()
    expect(useRemoteAccessSetupStore.getState().open).toBe(false)
    expect(window.sessionStorage.getItem(SETUP_RESUME_KEY)).toBeNull()
  })
})
