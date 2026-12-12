import type { DeviceAccess, PairingCreateReply } from '@shared/types/generated/protocol'
import type { ServerSetupAnswers } from '@shared/types/server-setup.types'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { AcpTransportError } from '@/lib/acp-transport/types'

const {
  tauriRef,
  standaloneRef,
  getServerConfigMock,
  createPairingMock,
  remotePolicyRef,
  retryServerRemotePolicyMock
} = vi.hoisted(() => ({
  tauriRef: { current: false },
  standaloneRef: { current: true },
  getServerConfigMock: vi.fn(),
  createPairingMock: vi.fn<(access: DeviceAccess) => Promise<PairingCreateReply>>(),
  remotePolicyRef: {
    current: 'unrestricted' as 'unrestricted' | 'view-only' | 'off' | 'unresolved'
  },
  retryServerRemotePolicyMock: vi.fn()
}))

vi.mock('@/lib/tauri-runtime', () => ({
  isTauriContext: () => tauriRef.current,
  retryServerRemotePolicy: () => retryServerRemotePolicyMock()
}))
vi.mock('@/hooks/use-is-standalone-server', () => ({
  useIsStandaloneServer: () => !tauriRef.current && standaloneRef.current
}))
vi.mock('@/hooks/use-server-admits-remote-writes', () => ({
  useServerAdmitsRemoteWrites: () => true
}))
vi.mock('@/hooks/use-server-remote-policy', async () => {
  const actual = await import('@/hooks/use-server-remote-policy')
  return {
    ...actual,
    useServerRemotePolicy: () => remotePolicyRef.current
  }
})
vi.mock('@/lib/web-setup-api', () => ({
  webSetupApi: {
    getServerConfig: () => getServerConfigMock()
  }
}))
vi.mock('@/lib/acp-transport', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/acp-transport')>()),
  getAcpTransport: () => ({
    createPairing: (access: DeviceAccess) => createPairingMock(access)
  })
}))
vi.mock('@/lib/log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))
vi.mock('qrcode.react', () => ({
  QRCodeSVG: ({ value }: { value: string }) => <div data-testid="server-qr" data-value={value} />
}))

import { ServerQrPopover } from './ServerQrPopover'

const CONFIG: ServerSetupAnswers = {
  host: '0.0.0.0',
  port: 8080,
  sessionsDir: '/state/sessions',
  projectsFile: '/state/projects.json',
  allowRemoteWrites: true,
  updateChannel: null,
  updateIntervalSecs: 21600
}

function renderPopover(): ReturnType<typeof render> {
  return render(
    <TooltipProvider>
      <ServerQrPopover />
    </TooltipProvider>
  )
}

describe('ServerQrPopover', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    tauriRef.current = false
    standaloneRef.current = true
    remotePolicyRef.current = 'unrestricted'
    getServerConfigMock.mockResolvedValue({
      success: true,
      data: { config: CONFIG, lanHost: '192.168.1.42' }
    })
    createPairingMock.mockResolvedValue({
      url: 'http://192.168.1.42:8080/#pair=code-abc&host=host-1&key=fp-1',
      expiresAt: Date.now() + 120_000
    })
  })

  it('renders nothing on Tauri desktop (explicitly gated)', () => {
    tauriRef.current = true
    const { container } = renderPopover()
    expect(container).toBeEmptyDOMElement()
    expect(getServerConfigMock).not.toHaveBeenCalled()
    expect(createPairingMock).not.toHaveBeenCalled()
  })

  it('renders nothing on desktop shared-live remote (non-standalone web)', () => {
    standaloneRef.current = false
    const { container } = renderPopover()
    expect(container).toBeEmptyDOMElement()
    expect(getServerConfigMock).not.toHaveBeenCalled()
    expect(createPairingMock).not.toHaveBeenCalled()
  })

  it('lazy-fetches /server/config and calls pairing.create on open', async () => {
    renderPopover()
    expect(getServerConfigMock).not.toHaveBeenCalled()
    expect(createPairingMock).not.toHaveBeenCalled()

    fireEvent.click(screen.getByRole('button', { name: 'Show server QR code' }))

    await waitFor(() => expect(screen.getByTestId('server-qr')).toBeInTheDocument())
    expect(getServerConfigMock).toHaveBeenCalledTimes(1)
    expect(createPairingMock).toHaveBeenCalledWith('full-control')
    expect(screen.getByTestId('server-qr').getAttribute('data-value')).toBe(
      'http://192.168.1.42:8080/#pair=code-abc&host=host-1&key=fp-1'
    )
  })

  it('renders the pairing URL returned by the host (including stable tunnel routes)', async () => {
    createPairingMock.mockResolvedValue({
      url: 'https://troupe.example.com/#pair=stable-code&host=host-1&key=fp-1',
      expiresAt: Date.now() + 120_000
    })
    renderPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Show server QR code' }))
    await waitFor(() =>
      expect(screen.getByTestId('server-qr').getAttribute('data-value')).toBe(
        'https://troupe.example.com/#pair=stable-code&host=host-1&key=fp-1'
      )
    )
  })

  it('calls pairing.create even when /server/config fails and renders the server pairing URL', async () => {
    getServerConfigMock.mockResolvedValueOnce({ success: false, error: 'nope', code: 'HTTP 503' })
    renderPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Show server QR code' }))

    await waitFor(() =>
      expect(screen.getByTestId('server-qr').getAttribute('data-value')).toBe(
        'http://192.168.1.42:8080/#pair=code-abc&host=host-1&key=fp-1'
      )
    )
    expect(createPairingMock).toHaveBeenCalledWith('view-only')
  })

  it('shows PAIRING_UNAVAILABLE with clear copy and retries policy + pairing on Try again', async () => {
    createPairingMock.mockRejectedValue(new AcpTransportError('PAIRING_UNAVAILABLE', 'no listener'))
    renderPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Show server QR code' }))

    expect(
      await screen.findByText(
        'Pairing is unavailable until a LAN listener or tunnel is running. While End-to-end encrypted relay only is on in Troupe Connect, sign in to Troupe Connect on the other device instead.'
      )
    ).toBeInTheDocument()
    expect(screen.queryByTestId('server-qr')).toBeNull()

    createPairingMock.mockResolvedValueOnce({
      url: 'http://192.168.1.42:8080/#pair=recovered&host=host-1&key=fp-1',
      expiresAt: Date.now() + 120_000
    })
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))

    expect(retryServerRemotePolicyMock).toHaveBeenCalledTimes(1)
    await waitFor(() =>
      expect(screen.getByTestId('server-qr').getAttribute('data-value')).toBe(
        'http://192.168.1.42:8080/#pair=recovered&host=host-1&key=fp-1'
      )
    )
  })

  it('shows the exact view-only administrator text while keeping view pairing available', async () => {
    remotePolicyRef.current = 'view-only'
    renderPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Show server QR code' }))

    await waitFor(() =>
      expect(screen.getByText('Limited to view-only by your administrator')).toBeInTheDocument()
    )
    expect(createPairingMock).toHaveBeenCalledWith('view-only')
    expect(screen.getByTestId('server-qr')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Copy server link' })).toBeEnabled()
  })

  it('shows the exact off administrator text and disables copying the remote link', async () => {
    remotePolicyRef.current = 'off'
    renderPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Show server QR code' }))

    await waitFor(() =>
      expect(screen.getByText('Turned off by your administrator')).toBeInTheDocument()
    )
    expect(createPairingMock).not.toHaveBeenCalled()
    expect(screen.queryByTestId('server-qr')).toBeNull()
    expect(screen.getByRole('button', { name: 'Copy server link' })).toBeDisabled()
  })

  it('warns for view access when remote writes are disabled', async () => {
    getServerConfigMock.mockResolvedValue({
      success: true,
      data: { config: { ...CONFIG, allowRemoteWrites: false }, lanHost: '192.168.1.42' }
    })
    renderPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Show server QR code' }))

    await waitFor(() =>
      expect(screen.getByText(/view-only access to live sessions/)).toBeInTheDocument()
    )
    expect(createPairingMock).toHaveBeenCalledWith('view-only')
    expect(screen.queryByText(/prompt agents, run commands, and edit files/)).toBeNull()
  })
})
