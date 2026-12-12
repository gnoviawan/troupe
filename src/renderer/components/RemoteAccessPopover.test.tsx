import type { DeviceAccess, PairingCreateReply } from '@shared/types/generated/protocol'
import type { RemoteStatus } from '@shared/types/ipc.types'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { AcpTransportError } from '@/lib/acp-transport/types'
import { RemoteAccessPopover } from './RemoteAccessPopover'

// QR mock: expose the encoded value so tests assert the URL the QR would draw,
// without depending on qrcode.react's SVG internals under jsdom.
vi.mock('qrcode.react', () => ({
  QRCodeSVG: ({ value }: { value: string }) => <div data-testid="qr" data-value={value} />
}))

const createPairingMock = vi.hoisted(() =>
  vi.fn<(access: DeviceAccess) => Promise<PairingCreateReply>>()
)

vi.mock('@/lib/acp-transport', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/acp-transport')>()),
  getAcpTransport: () => ({
    createPairing: createPairingMock
  })
}))

vi.mock('@/lib/log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

// Remote status store: `useRemoteStatus` is configurable per test; `getState`
// is used only on the toggle-success path.
vi.mock('@/hooks/use-server-remote-policy', () => ({
  remotePolicyAdminText: (policy: string) =>
    policy === 'off'
      ? 'Turned off by your administrator'
      : policy === 'view-only'
        ? 'Limited to view-only by your administrator'
        : null
}))

const setStatus = vi.fn()
vi.mock('@/stores/remote-status-store', () => ({
  useRemoteStatus: vi.fn((): RemoteStatus | null => null),
  useRemoteStatusStore: { getState: () => ({ setStatus }) }
}))

const startMock = vi.fn()
const stopMock = vi.fn()
vi.mock('@/lib/api', () => ({
  remoteServerApi: {
    start: (...args: unknown[]) => startMock(...args),
    stop: () => stopMock(),
    status: vi.fn()
  }
}))

vi.mock('@/lib/acp-history-persistence', () => ({
  toPersistedSessionSummaries: vi.fn(() => [])
}))

// Silence sonner toasts in test output.
vi.mock('sonner', () => ({ toast: { error: vi.fn() } }))

import { useRemoteStatus } from '@/stores/remote-status-store'

const RUNNING: RemoteStatus = {
  running: true,
  url: 'http://127.0.0.1:5123',
  port: 5123,
  bindMode: 'localhost',
  bindHost: '127.0.0.1',
  // The host appends the bearer token as a `#token=` fragment (the form
  // web-auth-token.ts reads); the QR and copy-link carry it verbatim.
  tunnelUrl: 'https://foo-bar.trycloudflare.com#token=abc123',
  allowWrites: false,
  remotePolicy: 'unrestricted'
}

const STOPPED: RemoteStatus = {
  ...RUNNING,
  running: false,
  tunnelUrl: null
}

function renderPopover(): ReturnType<typeof render> {
  return render(
    <TooltipProvider>
      <RemoteAccessPopover />
    </TooltipProvider>
  )
}

/** Click the StatusBar trigger to open the Radix popover, then wait for the
 * toggle switch to mount (the content is portalled into document.body). */
async function openPopover(): Promise<HTMLElement> {
  const trigger = screen.getByLabelText('Remote terminal access')
  await fireEvent.click(trigger)
  return screen.findByRole('switch', { name: 'Toggle remote terminal access' })
}

const FULL_CONTROL_LABEL = 'Allow remote devices full control'

beforeEach(() => {
  vi.clearAllMocks()
  vi.mocked(useRemoteStatus).mockReturnValue(null)
  createPairingMock.mockImplementation(async (access: DeviceAccess) => ({
    url: `https://foo-bar.trycloudflare.com/#pair=desktop-${access}&host=host-desktop&key=fp-desktop`,
    expiresAt: Date.now() + 120_000
  }))
})

afterEach(() => {
  vi.useRealTimers()
  vi.mocked(useRemoteStatus).mockReturnValue(null)
})

describe('RemoteAccessPopover', () => {
  it('shows the globe trigger with the toggle off when no status', () => {
    renderPopover()
    const trigger = screen.getByLabelText('Remote terminal access')
    expect(trigger.getAttribute('aria-pressed')).toBe('false')
    // Popover is closed → no QR / copy-link in the DOM yet.
    expect(screen.queryByTestId('qr')).toBeNull()
    expect(screen.queryByText('Copy link')).toBeNull()
  })

  it('renders a single-use pairing QR from pairing.create (never the legacy #token= link)', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
    vi.mocked(useRemoteStatus).mockReturnValue(RUNNING)
    renderPopover()
    await openPopover()

    const qr = await screen.findByTestId('qr')
    expect(createPairingMock).toHaveBeenCalledWith('view-only')
    expect(qr.getAttribute('data-value')).toBe(
      'https://foo-bar.trycloudflare.com/#pair=desktop-view-only&host=host-desktop&key=fp-desktop'
    )
    expect(qr.getAttribute('data-value')).not.toContain('#token=')
    expect(screen.getByText(/Expires in \d+:\d{2}/)).toBeDefined()
    // The simplify goal: no bind selector, no open-in-browser text row.
    expect(screen.queryByText('Listen on')).toBeNull()
    expect(screen.queryByText('Open in browser')).toBeNull()
    const copyButton = screen.getByRole('button', { name: 'Copy server link' })
    fireEvent.click(copyButton)
    await waitFor(() =>
      expect(writeText).toHaveBeenCalledWith(
        'https://foo-bar.trycloudflare.com/#pair=desktop-view-only&host=host-desktop&key=fp-desktop'
      )
    )
  })

  it('lets the desktop host switch Full control / View only and regenerates the pairing QR on expiry', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval', 'Date'] })
    const startMs = 1_750_000_000_000
    vi.setSystemTime(startMs)
    let call = 0
    createPairingMock.mockImplementation(async (access: DeviceAccess) => {
      call += 1
      return {
        url: `https://foo-bar.trycloudflare.com/#pair=code-${call}-${access}&host=host-desktop&key=fp-desktop`,
        expiresAt: Date.now() + 2_000
      }
    })

    vi.mocked(useRemoteStatus).mockReturnValue({ ...RUNNING, allowWrites: true })
    renderPopover()
    await openPopover()

    await waitFor(() => expect(createPairingMock).toHaveBeenCalledWith('full-control'))
    expect(screen.getByTestId('qr').getAttribute('data-value')).toContain(
      '#pair=code-1-full-control'
    )
    expect(screen.getByText('Expires in 0:02')).toBeDefined()

    // Switch access to View only
    fireEvent.click(screen.getByRole('radio', { name: 'View only' }))
    await waitFor(() => expect(createPairingMock).toHaveBeenCalledWith('view-only'))
    await waitFor(() =>
      expect(screen.getByTestId('qr').getAttribute('data-value')).toContain(
        '#pair=code-2-view-only'
      )
    )

    // Advance past expiry and verify automatic regeneration
    await act(async () => {
      vi.advanceTimersByTime(3_000)
      await Promise.resolve()
    })
    await waitFor(() => expect(createPairingMock).toHaveBeenCalledTimes(3))
    expect(screen.getByTestId('qr').getAttribute('data-value')).toContain('#pair=code-3-view-only')
  })

  it('fails closed in a loading state until remote_server_status resolves, then unlocks on unrestricted', async () => {
    vi.mocked(useRemoteStatus).mockReturnValue(null)
    const { rerender } = renderPopover()

    const toggle = await openPopover()
    expect(toggle).toBeDisabled()
    expect(screen.getByRole('switch', { name: FULL_CONTROL_LABEL })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Save and start tunnel' })).toBeDisabled()
    expect(screen.getByText('Checking remote access status…')).toBeInTheDocument()
    expect(screen.queryByText('Turned off by your administrator')).toBeNull()
    expect(createPairingMock).not.toHaveBeenCalled()

    vi.mocked(useRemoteStatus).mockReturnValue(STOPPED)
    rerender(
      <TooltipProvider>
        <RemoteAccessPopover />
      </TooltipProvider>
    )
    expect(screen.getByRole('switch', { name: 'Toggle remote terminal access' })).toBeEnabled()
    expect(screen.getByRole('switch', { name: FULL_CONTROL_LABEL })).toBeEnabled()
    expect(screen.queryByText('Checking remote access status…')).toBeNull()
  })

  it('calls pairing.create even when tunnelUrl is missing and renders server LAN route or PAIRING_UNAVAILABLE', async () => {
    createPairingMock.mockResolvedValueOnce({
      url: 'http://192.168.1.42:5123/#pair=lan-code&host=host-desktop&key=fp-desktop',
      expiresAt: Date.now() + 120_000
    })
    vi.mocked(useRemoteStatus).mockReturnValue({ ...RUNNING, tunnelUrl: null })
    const first = renderPopover()
    await openPopover()

    const qr = await screen.findByTestId('qr')
    expect(createPairingMock).toHaveBeenCalledWith('view-only')
    expect(qr.getAttribute('data-value')).toBe(
      'http://192.168.1.42:5123/#pair=lan-code&host=host-desktop&key=fp-desktop'
    )
    first.unmount()

    createPairingMock.mockRejectedValueOnce(
      new AcpTransportError('PAIRING_UNAVAILABLE', 'no LAN listener or tunnel')
    )
    renderPopover()
    await openPopover()
    expect(
      await screen.findByText('Pairing is unavailable until a LAN listener or tunnel is running.')
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })

  it('shows an inline error when start fails (no QR)', async () => {
    vi.mocked(useRemoteStatus).mockReturnValue(STOPPED)
    startMock.mockResolvedValueOnce({ success: false, error: 'tunnel down' })
    renderPopover()

    const toggle = await openPopover()
    await fireEvent.click(toggle)

    expect(await screen.findByText('tunnel down')).toBeDefined()
    expect(screen.queryByTestId('qr')).toBeNull()
  })

  it('wraps a long unbroken error path inside the popover instead of overflowing', async () => {
    vi.mocked(useRemoteStatus).mockReturnValue(STOPPED)
    const longPath =
      "failed to read web auth token file 'C:\\Users\\User\\AppData\\Roaming\\com.termul-manager.app\\web-auth-token'"
    startMock.mockResolvedValueOnce({ success: false, error: longPath })
    renderPopover()

    const toggle = await openPopover()
    await fireEvent.click(toggle)

    const message = await screen.findByText(longPath)
    expect(message).toHaveClass('min-w-0', '[overflow-wrap:anywhere]')
  })

  it('starts remote access with no bind-mode arg on toggle on', async () => {
    vi.mocked(useRemoteStatus).mockReturnValue(STOPPED)
    startMock.mockResolvedValueOnce({ success: true, data: RUNNING })
    renderPopover()

    const toggle = await openPopover()
    await fireEvent.click(toggle)

    // start() is called with no bindMode — the tunnel forces localhost.
    await waitFor(() => {
      expect(startMock).toHaveBeenCalledTimes(1)
    })
    expect(startMock).toHaveBeenCalledWith()
    expect(setStatus).toHaveBeenCalledWith(RUNNING)
  })

  it('stops remote access on toggle off', async () => {
    vi.mocked(useRemoteStatus).mockReturnValue(RUNNING)
    stopMock.mockResolvedValueOnce({ success: true, data: { ...RUNNING, running: false } })
    renderPopover()

    const toggle = await openPopover()
    await fireEvent.click(toggle)

    await waitFor(() => {
      expect(stopMock).toHaveBeenCalledTimes(1)
    })
    expect(setStatus).toHaveBeenCalledWith({ ...RUNNING, running: false })
  })

  it('starts with full control when the user opts in first', async () => {
    vi.mocked(useRemoteStatus).mockReturnValue(STOPPED)
    startMock.mockResolvedValueOnce({ success: true, data: { ...RUNNING, allowWrites: true } })
    renderPopover()

    const toggle = await openPopover()
    const fullControl = screen.getByRole('switch', { name: FULL_CONTROL_LABEL })
    expect(fullControl.getAttribute('aria-checked')).toBe('false')
    await fireEvent.click(fullControl)
    expect(fullControl.getAttribute('aria-checked')).toBe('true')
    await fireEvent.click(toggle)

    await waitFor(() => {
      expect(startMock).toHaveBeenCalledWith({ allowWrites: true })
    })
  })

  it('locks the access level while sharing runs and shows the running level', async () => {
    vi.mocked(useRemoteStatus).mockReturnValue({ ...RUNNING, allowWrites: true })
    renderPopover()
    await openPopover()

    const fullControl = screen.getByRole('switch', { name: FULL_CONTROL_LABEL })
    expect(fullControl.getAttribute('aria-checked')).toBe('true')
    expect(fullControl).toBeDisabled()
    expect(screen.getByText('Turn remote access off to change this.')).toBeDefined()
    expect(
      await screen.findByText(/grants full control: prompt agents, run commands, and edit files/)
    ).toBeDefined()
  })

  it('disables remote access with the exact administrator text when policy is off', async () => {
    vi.mocked(useRemoteStatus).mockReturnValue({ ...RUNNING, running: false, remotePolicy: 'off' })
    renderPopover()
    await openPopover()

    expect(screen.getAllByText('Turned off by your administrator')[0]).toBeDefined()
    expect(screen.getByRole('switch', { name: 'Toggle remote terminal access' })).toBeDisabled()
    expect(screen.getByRole('switch', { name: FULL_CONTROL_LABEL })).toBeDisabled()
    expect(createPairingMock).not.toHaveBeenCalled()
  })

  it('disables full control with the exact administrator text when policy is view-only', async () => {
    vi.mocked(useRemoteStatus).mockReturnValue({
      ...RUNNING,
      running: false,
      remotePolicy: 'view-only'
    })
    renderPopover()
    await openPopover()

    expect(screen.getAllByText('Limited to view-only by your administrator')[0]).toBeDefined()
    expect(screen.getByRole('switch', { name: 'Toggle remote terminal access' })).toBeDisabled()
    const fullControl = screen.getByRole('switch', { name: FULL_CONTROL_LABEL })
    expect(fullControl).toBeDisabled()
    expect(fullControl.getAttribute('aria-checked')).toBe('false')
  })

  it('caps the popover to the available viewport height and scrolls its content', async () => {
    vi.mocked(useRemoteStatus).mockReturnValue(STOPPED)
    renderPopover()
    const toggle = await openPopover()
    const panel = toggle.closest('[role="dialog"]')
    expect(panel).not.toBeNull()
    // Layout (clipping, scrolling) is not computed under jsdom, so this pins the
    // contract: the scroll container is the popover panel itself, and it holds
    // the panel content rather than a detached copy.
    expect(panel).toHaveClass(
      'max-h-[var(--radix-popover-content-available-height)]',
      'overflow-y-auto'
    )
    expect(panel as HTMLElement).toContainElement(toggle)
    expect(within(panel as HTMLElement).getByText('Remote Agent Access')).toBeInTheDocument()
  })

  it('warns that a view-only link lets the holder watch, not control', async () => {
    vi.mocked(useRemoteStatus).mockReturnValue(RUNNING)
    renderPopover()
    await openPopover()

    expect(await screen.findByText(/grants view-only access to live sessions/)).toBeDefined()
    expect(screen.queryByText(/prompt agents, run commands, and edit files/)).toBeNull()
  })
})

it.each([
  ['off', 'Turned off by your administrator'],
  ['view-only', 'Limited to view-only by your administrator']
] as const)('locks tunnel administration for %s', async (policy, copy) => {
  vi.mocked(useRemoteStatus).mockReturnValue({ ...RUNNING, running: false, remotePolicy: policy })
  renderPopover()
  await openPopover()
  expect(screen.getByRole('button', { name: 'Save and start tunnel' })).toBeDisabled()
  expect(screen.getAllByText(copy).length).toBeGreaterThan(0)
})

it('locks unresolved tunnel administration without an administrator message', async () => {
  vi.mocked(useRemoteStatus).mockReturnValue(null)
  renderPopover()
  await openPopover()
  expect(screen.getByRole('button', { name: 'Save and start tunnel' })).toBeDisabled()
  expect(screen.queryByText('Turned off by your administrator')).toBeNull()
})
