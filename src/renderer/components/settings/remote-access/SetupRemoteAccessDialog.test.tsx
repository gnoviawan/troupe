import type {
  ConnectLinkStatus,
  DeviceAccess,
  DevicePublic
} from '@shared/types/generated/protocol'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  _resetDeviceTrustStoreForTesting,
  recordPendingApprovalCode
} from '@/hooks/use-device-trust'
import type { AcpTransport } from '@/lib/acp-transport'
import type { FleetHostRecord } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { useRemoteStatusStore } from '@/stores/remote-status-store'
import { newestJoinedDevice, SetupRemoteAccessDialog } from './SetupRemoteAccessDialog'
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

vi.mock('@/lib/tauri-runtime', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/tauri-runtime')>()),
  isTauriContext: () => true
}))

const { hostWritesRef, setAllowWrites } = vi.hoisted(() => ({
  hostWritesRef: { current: false as boolean | null },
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
    saving: false,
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

function deviceTransport(list: () => DevicePublic[]): Partial<AcpTransport> & {
  approveDevice: ReturnType<typeof vi.fn>
} {
  return {
    listDevices: vi.fn(async () => list()),
    approveDevice: vi.fn(async (id: string, _code: string, access: DeviceAccess) => ({
      ...list().find((d) => d.id === id)!,
      access,
      changesRequested: false
    })),
    getAuthenticatedDeviceId: () => null,
    getAuthenticatedDeviceAccess: () => null,
    onEvent: () => () => {}
  }
}

function renderFlow(
  props: {
    startStep?: 'sign-in' | 'access' | 'open' | null
    transport?: Partial<AcpTransport>
  } = {}
): { onClose: ReturnType<typeof vi.fn> } {
  const onClose = vi.fn()
  render(
    <SetupRemoteAccessDialog
      open
      startStep={props.startStep ?? null}
      onClose={onClose}
      transport={props.transport ?? deviceTransport(() => [])}
    />
  )
  return { onClose }
}

const dialog = (): HTMLElement => screen.getByTestId('remote-access-setup')

describe('Set up remote access (#2840 spec section 3.2)', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    hostWritesRef.current = false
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

  describe('step 1: sign in', () => {
    it('signed out: Step 1 of 3, Open {name} from anywhere, and Sign in with GitHub', () => {
      connect({})
      renderFlow()
      expect(dialog()).toHaveAttribute('data-step', 'sign-in')
      expect(within(dialog()).getByText('Step 1 of 3', { selector: 'span' })).toBeInTheDocument()
      expect(screen.getByRole('heading', { name: 'Open HOME from anywhere' })).toBeInTheDocument()
      expect(dialog()).toHaveTextContent(
        "Sign in with GitHub so your phone and your other computers can find HOME. Connections are end-to-end encrypted, and GitHub is only used to know it's you."
      )
      expect(actions.initialize).toHaveBeenCalled()
    })

    it('waits for the browser with Cancel', async () => {
      connect({})
      actions.signInViaSystemBrowser.mockImplementationOnce(async () => {
        useTroupeConnectStore.setState({ loading: true })
        return false
      })
      renderFlow()
      fireEvent.click(screen.getByRole('button', { name: 'Sign in with GitHub' }))
      expect(actions.signInViaSystemBrowser).toHaveBeenCalled()
      expect(await screen.findByText('Finish signing in in your browser…')).toBeInTheDocument()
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
      expect(screen.getByText('Finish signing in in your browser…')).toBeInTheDocument()
      // The opened tab spent the single-use start ticket, so the link goes away.
      fireEvent.click(link)
      await waitFor(() =>
        expect(screen.queryByRole('link', { name: 'Continue to GitHub' })).toBeNull()
      )
      expect(screen.getByText('Finish signing in in your browser…')).toBeInTheDocument()
    })

    it('opened while a sign-in started elsewhere still waits: Continue, and closing cancels it', async () => {
      connect({})
      const url = 'https://connect.usetroupe.dev/v1/auth/github/start?poll_ticket=t2'
      useTroupeConnectStore.setState({ signingIn: true, signInContinueUrl: url })
      renderFlow()
      expect(screen.getByText('Finish signing in in your browser…')).toBeInTheDocument()
      expect(screen.getByRole('link', { name: 'Continue to GitHub' })).toHaveAttribute('href', url)
      expect(screen.queryByRole('button', { name: 'Sign in with GitHub' })).toBeNull()
      fireEvent.click(screen.getByRole('button', { name: 'Not now' }))
      expect(actions.cancelSignIn).toHaveBeenCalled()
    })

    it('D14: once signed in, this computer links automatically, then the flow moves on', async () => {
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
      expect(
        await screen.findByRole('heading', { name: 'What can your devices do?' })
      ).toBeVisible()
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

    it('Not now cancels and never unlinks', () => {
      connect({ signedIn: true, host: { linked: true } })
      const { onClose } = renderFlow()
      fireEvent.click(screen.getByRole('button', { name: 'Not now' }))
      expect(onClose).toHaveBeenCalled()
      expect(actions.unlinkCurrentHost).not.toHaveBeenCalled()
    })

    it('Esc cancels at any step', () => {
      connect({})
      const { onClose } = renderFlow()
      fireEvent.keyDown(dialog(), { key: 'Escape' })
      expect(onClose).toHaveBeenCalled()
    })
  })

  describe('step 2: name and access', () => {
    it('is where an already linked computer starts; Make changes is preselected', () => {
      connect({ signedIn: true, host: { linked: true } })
      renderFlow()
      expect(dialog()).toHaveAttribute('data-step', 'access')
      expect(within(dialog()).getByText('Step 2 of 3', { selector: 'span' })).toBeInTheDocument()
      expect(screen.getByLabelText('Computer name')).toHaveValue('HOME')
      expect(screen.getByRole('radio', { name: /Make changes/ })).toBeChecked()
      expect(dialog()).toHaveTextContent(
        'Prompt agents, run commands and edit files. You approve each new device once.'
      )
      expect(dialog()).toHaveTextContent('Watch chats and terminals, and browse files.')
    })

    it('Continue renames and sets Let my devices make changes, then shows the QR', async () => {
      connect({ signedIn: true, host: { linked: true } })
      renderFlow()
      fireEvent.change(screen.getByLabelText('Computer name'), { target: { value: 'studio' } })
      fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
      await waitFor(() =>
        expect(actions.updateCurrentHostSettings).toHaveBeenCalledWith({ displayName: 'studio' })
      )
      expect(setAllowWrites).toHaveBeenCalledWith(true)
      expect(await screen.findByText('Step 3 of 3', { selector: 'span' })).toBeInTheDocument()
      // Desktop: the relay runs with remote access, so setup starts it.
      expect(remoteStart).toHaveBeenCalledWith({ allowWrites: true })
      expect(useRemoteStatusStore.getState().status?.running).toBe(true)
    })

    it('a failed rename keeps step 2 with the error (#2859 review)', async () => {
      connect({ signedIn: true, host: { linked: true } })
      actions.updateCurrentHostSettings.mockImplementationOnce(async () => {
        useTroupeConnectStore.setState({ error: 'Name taken' })
      })
      renderFlow()
      fireEvent.change(screen.getByLabelText('Computer name'), { target: { value: 'studio' } })
      fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
      expect(await screen.findByText('Name taken')).toBeInTheDocument()
      expect(dialog()).toHaveAttribute('data-step', 'access')
      expect(screen.getByLabelText('Computer name')).toHaveValue('studio')
      expect(setAllowWrites).not.toHaveBeenCalled()
    })

    it('a failed access change keeps step 2 (#2859 review)', async () => {
      hostWritesRef.current = true
      setAllowWrites.mockResolvedValueOnce(false)
      connect({ signedIn: true, host: { linked: true } })
      renderFlow()
      fireEvent.click(screen.getByRole('radio', { name: /View only/ }))
      fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
      await waitFor(() => expect(setAllowWrites).toHaveBeenCalledWith(false))
      expect(dialog()).toHaveAttribute('data-step', 'access')
      expect(remoteStart).not.toHaveBeenCalled()
    })

    it('desktop: a refused start keeps step 2 with the reason', async () => {
      remoteStart.mockResolvedValueOnce({ success: false, error: 'Port in use', code: 'X' })
      connect({ signedIn: true, host: { linked: true } })
      renderFlow()
      fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
      expect(await screen.findByText('Port in use')).toBeInTheDocument()
      expect(dialog()).toHaveAttribute('data-step', 'access')
    })

    it('desktop: running remote access is not restarted by setup', async () => {
      useRemoteStatusStore.setState((st) => ({
        status: st.status ? { ...st.status, running: true } : st.status
      }))
      connect({ signedIn: true, host: { linked: true } })
      renderFlow()
      fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
      await screen.findByText('Step 3 of 3', { selector: 'span' })
      expect(remoteStart).not.toHaveBeenCalled()
    })

    it('View only leaves a view-only host alone', async () => {
      connect({ signedIn: true, host: { linked: true } })
      renderFlow()
      fireEvent.click(screen.getByRole('radio', { name: /View only/ }))
      fireEvent.click(screen.getByRole('button', { name: 'Continue' }))
      await screen.findByText('Step 3 of 3', { selector: 'span' })
      expect(setAllowWrites).not.toHaveBeenCalled()
      expect(actions.updateCurrentHostSettings).not.toHaveBeenCalled()
    })

    it('administrator view only: Make changes is disabled with the reason', () => {
      useRemoteStatusStore.setState((s) => ({
        status: s.status ? { ...s.status, remotePolicy: 'view-only' } : s.status
      }))
      connect({ signedIn: true, host: { linked: true } })
      renderFlow()
      expect(screen.getByRole('radio', { name: /Make changes/ })).toBeDisabled()
      expect(screen.getByRole('radio', { name: /View only/ })).toBeChecked()
      expect(dialog()).toHaveTextContent('Set to view only by your administrator.')
    })
  })

  describe('step 3: open it on another device', () => {
    afterEach(() => vi.useRealTimers())

    it('shows no code until the relay is up, then the QR (#2859 review)', async () => {
      connect({ signedIn: true, host: { linked: true, relayConnected: false } })
      renderFlow({ startStep: 'open' })
      expect(screen.getByTestId('setup-connecting')).toHaveTextContent('Connecting HOME…')
      expect(dialog()).toHaveTextContent(
        'The code shows once Troupe Connect reaches this computer.'
      )
      expect(screen.queryByTestId('qr-value')).toBeNull()
      expect(screen.getByText('Waiting for a device…')).not.toBeVisible()
      act(() => {
        useTroupeConnectStore.setState({
          hostStatus: { ...HOST, linked: true, relayConnected: true }
        })
      })
      expect(screen.getByTestId('qr-value')).toBeInTheDocument()
      expect(screen.queryByTestId('setup-connecting')).toBeNull()
    })

    it('a self-hosted Connect app address is the QR link and the typed address', () => {
      connect({ signedIn: true, host: { linked: true, relayConnected: true } })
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
      renderFlow({ startStep: 'open' })
      expect(screen.getByTestId('qr-value')).toHaveAttribute(
        'data-value',
        'https://app.example.com/c/host-local'
      )
      expect(dialog()).toHaveTextContent('Scan the code, or go to app.example.com.')
    })

    it('shows the QR for app.usetroupe.dev/c/{hostId}, the three lines, and waits', async () => {
      connect({ signedIn: true, host: { linked: true, relayConnected: true } })
      renderFlow({ startStep: 'open' })
      expect(screen.getByRole('heading', { name: 'Open HOME on your phone' })).toBeInTheDocument()
      expect(screen.getByTestId('qr-value')).toHaveAttribute(
        'data-value',
        'https://app.usetroupe.dev/c/host-local'
      )
      expect(dialog()).toHaveTextContent('app.usetroupe.dev/c/host-local')
      const lines = within(dialog())
        .getAllByRole('listitem')
        .map((li) => li.textContent)
      expect(lines).toEqual([
        '1Scan the code, or go to app.usetroupe.dev.',
        '2Sign in as @ana-dev.',
        '3Tap HOME.'
      ])
      expect(await screen.findByText('Waiting for a device…')).toBeInTheDocument()
      expect(screen.getByRole('button', { name: "I'll do this later" })).toBeInTheDocument()
    })

    it('a device that joins shows, with the approval row and its code, then Done', async () => {
      connect({ signedIn: true, host: { linked: true, relayConnected: true } })
      let devices: DevicePublic[] = []
      const transport = deviceTransport(() => devices)
      renderFlow({ startStep: 'open', transport })
      await screen.findByText('Waiting for a device…')

      devices = [
        {
          id: 'pixel',
          name: 'Pixel 8',
          platform: 'Android',
          firstSeen: Date.now(),
          lastSeen: Date.now(),
          access: 'view-only',
          approval: 'approved',
          revoked: false,
          origin: 'connect',
          changesRequested: true
        }
      ]
      recordPendingApprovalCode('pixel', '482913')
      expect(await screen.findByText('Pixel 8 connected', {}, { timeout: 5_000 })).toBeVisible()
      const approval = screen.getByTestId('setup-approval')
      expect(approval).toHaveTextContent('Does Pixel 8 show 482 913?')
      expect(dialog()).toHaveTextContent('View only')
      expect(screen.getByRole('button', { name: 'Done' })).toBeInTheDocument()

      fireEvent.click(within(approval).getByRole('button', { name: 'Approve' }))
      await waitFor(() =>
        expect(transport.approveDevice).toHaveBeenCalledWith('pixel', '482913', 'full-control')
      )
    })

    it('Not now hides the approval row; Done closes', async () => {
      connect({ signedIn: true, host: { linked: true, relayConnected: true } })
      const joined: DevicePublic = {
        id: 'pixel',
        name: 'Pixel 8',
        platform: 'Android',
        firstSeen: Date.now() + 1_000,
        lastSeen: Date.now(),
        access: 'view-only',
        approval: 'approved',
        revoked: false,
        origin: 'connect',
        changesRequested: true
      }
      const { onClose } = renderFlow({
        startStep: 'open',
        transport: deviceTransport(() => [joined])
      })
      const approval = await screen.findByTestId('setup-approval')
      fireEvent.click(within(approval).getByRole('button', { name: 'Not now' }))
      expect(screen.queryByTestId('setup-approval')).toBeNull()
      fireEvent.click(screen.getByRole('button', { name: 'Done' }))
      expect(onClose).toHaveBeenCalled()
    })
  })
})

describe('newestJoinedDevice', () => {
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

  it('picks the first device that joined after step 3 opened, never this one', () => {
    const old = { ...base, id: 'old', firstSeen: 900_000 }
    const mine = { ...base, id: 'mine', firstSeen: 1_000_500 }
    const revoked = { ...base, id: 'gone', firstSeen: 1_000_100, revoked: true }
    const rejected = { ...base, id: 'no', firstSeen: 1_000_100, approval: 'rejected' as const }
    const second = { ...base, id: 'second', firstSeen: 1_002_000 }
    const first = { ...base, id: 'first', firstSeen: 1_001_000 }
    expect(
      newestJoinedDevice([old, mine, revoked, rejected, second, first], 1_000_000, 'mine')?.id
    ).toBe('first')
    expect(newestJoinedDevice([old], 1_000_000, null)).toBeNull()
  })

  it('an earlier device that asks to make changes counts, whenever it enrolled', () => {
    const asking = { ...base, id: 'asking', firstSeen: 100, changesRequested: true }
    const pending = { ...base, id: 'pending', firstSeen: 200, approval: 'pending' as const }
    const fresh = { ...base, id: 'fresh', firstSeen: 1_001_000 }
    expect(newestJoinedDevice([fresh, asking], 1_000_000, null)?.id).toBe('asking')
    expect(newestJoinedDevice([fresh, pending], 1_000_000, null)?.id).toBe('pending')
  })
})

describe('setup intent across a page load', () => {
  afterEach(() => {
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
