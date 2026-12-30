import type { DeviceAccess, PairingCreateReply } from '@shared/types/generated/protocol'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { AcpTransportError } from '@/lib/acp-transport/types'
import { ServerQrPanel } from './ServerQrPanel'

vi.mock('qrcode.react', () => ({
  QRCodeSVG: ({ value, marginSize }: { value: string; marginSize?: number }) => (
    <div data-testid="server-qr" data-value={value} data-margin={marginSize} />
  )
}))

const { mockCreatePairing, mockLog } = vi.hoisted(() => ({
  mockCreatePairing: vi.fn<(access: DeviceAccess) => Promise<PairingCreateReply>>(),
  mockLog: vi.fn(() => Promise.resolve())
}))

vi.mock('@/lib/acp-transport', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/acp-transport')>()),
  getAcpTransport: () => ({
    createPairing: (access: DeviceAccess) => mockCreatePairing(access)
  })
}))

vi.mock('@/lib/log-api', () => ({
  logFrontendError: (...args: unknown[]) => mockLog(...args)
}))

describe('ServerQrPanel', () => {
  const writeTextMock = vi.fn(() => Promise.resolve())
  const originalExecCommand = document.execCommand

  beforeEach(() => {
    vi.clearAllMocks()
    writeTextMock.mockImplementation(() => Promise.resolve())
    document.execCommand = originalExecCommand
    mockCreatePairing.mockResolvedValue({
      url: 'http://192.168.1.42:8080/#pair=secret-pair-99&host=host-1&key=fp-1',
      expiresAt: Date.now() + 120_000
    })
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: writeTextMock }
    })
  })

  afterEach(() => {
    vi.useRealTimers()
    document.execCommand = originalExecCommand
    vi.restoreAllMocks()
  })

  it('fails closed in a loading state when remotePolicy is omitted or unresolved', () => {
    const { rerender } = render(<ServerQrPanel allowWrites={true} />)
    expect(screen.getByLabelText('Checking remote access policy')).toBeInTheDocument()
    expect(mockCreatePairing).not.toHaveBeenCalled()
    expect(screen.queryByRole('radio', { name: 'Full control' })).toBeNull()
    expect(screen.queryByTestId('server-qr')).toBeNull()

    rerender(<ServerQrPanel allowWrites={true} remotePolicy="unresolved" />)
    expect(screen.getByLabelText('Checking remote access policy')).toBeInTheDocument()
    expect(mockCreatePairing).not.toHaveBeenCalled()
  })

  it('renders a pairing QR from pairing.create without printing the pairing secret in visible text', async () => {
    render(<ServerQrPanel allowWrites={true} remotePolicy="unrestricted" />)

    const qr = await screen.findByTestId('server-qr')
    expect(mockCreatePairing).toHaveBeenCalledWith('full-control')
    expect(qr.getAttribute('data-value')).toBe(
      'http://192.168.1.42:8080/#pair=secret-pair-99&host=host-1&key=fp-1'
    )
    expect(qr.getAttribute('data-margin')).toBe('4')
    expect(screen.getByText('http://192.168.1.42:8080/')).toBeInTheDocument()
    expect(screen.getByText(/prompt agents, run commands, and edit files/)).toBeInTheDocument()
    expect(screen.queryByText(/secret-pair-99/)).toBeNull()
  })

  it('allows switching between Full control and View only and requests matching access', async () => {
    render(<ServerQrPanel allowWrites={true} remotePolicy="unrestricted" />)
    await screen.findByTestId('server-qr')
    expect(mockCreatePairing).toHaveBeenLastCalledWith('full-control')

    fireEvent.click(screen.getByRole('radio', { name: 'View only' }))

    await waitFor(() => expect(mockCreatePairing).toHaveBeenLastCalledWith('view-only'))
    expect(screen.getByText(/view-only access to live sessions/)).toBeInTheDocument()
  })

  it('shows expiry countdown and automatically regenerates when expired', async () => {
    vi.useFakeTimers()
    const baseNow = 1_700_000_000_000
    vi.setSystemTime(baseNow)
    mockCreatePairing
      .mockResolvedValueOnce({
        url: 'https://troupe.example/#pair=first-code&host=h1&key=k1',
        expiresAt: baseNow + 3_000
      })
      .mockResolvedValueOnce({
        url: 'https://troupe.example/#pair=second-code&host=h1&key=k1',
        expiresAt: baseNow + 123_000
      })

    render(<ServerQrPanel allowWrites={true} remotePolicy="unrestricted" />)
    await act(async () => {
      await Promise.resolve()
    })

    expect(screen.getByTestId('server-qr').getAttribute('data-value')).toBe(
      'https://troupe.example/#pair=first-code&host=h1&key=k1'
    )
    expect(screen.getByText('Expires in 0:03')).toBeInTheDocument()

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_000)
    })
    expect(screen.getByText('Expires in 0:02')).toBeInTheDocument()

    await act(async () => {
      await vi.advanceTimersByTimeAsync(2_000)
    })

    expect(mockCreatePairing).toHaveBeenCalledTimes(2)
    expect(screen.getByTestId('server-qr').getAttribute('data-value')).toBe(
      'https://troupe.example/#pair=second-code&host=h1&key=k1'
    )
    expect(screen.getByText('Expires in 2:00')).toBeInTheDocument()
  })

  it('shows view-only warning when allowWrites is false and copies full pairing URL', async () => {
    mockCreatePairing.mockResolvedValue({
      url: 'http://10.0.0.5:8080/#pair=secret-view-code&host=h1&key=k1',
      expiresAt: Date.now() + 120_000
    })
    render(<ServerQrPanel allowWrites={false} remotePolicy="unrestricted" />)

    await screen.findByTestId('server-qr')
    expect(mockCreatePairing).toHaveBeenCalledWith('view-only')
    expect(screen.getByRole('radio', { name: 'Full control' })).toBeDisabled()
    expect(screen.getByText(/view-only access to live sessions/)).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Copy server link' }))

    await waitFor(() =>
      expect(writeTextMock).toHaveBeenCalledWith(
        'http://10.0.0.5:8080/#pair=secret-view-code&host=h1&key=k1'
      )
    )
    expect(mockLog).toHaveBeenCalledWith(
      expect.objectContaining({
        level: 'info',
        source: 'ServerQrPanel',
        message: 'copied pairing link (access=view-only)'
      })
    )
  })

  it('shows clear error states for administrator-off, not-allowed, and network failures', async () => {
    mockCreatePairing.mockRejectedValueOnce(new AcpTransportError('REMOTE_POLICY_OFF', 'off'))
    const first = render(<ServerQrPanel allowWrites={true} remotePolicy="unrestricted" />)
    expect(await screen.findByText('Turned off by your administrator')).toBeInTheDocument()
    expect(screen.queryByTestId('server-qr')).toBeNull()
    expect(screen.getByRole('button', { name: 'Copy server link' })).toBeDisabled()
    first.unmount()

    mockCreatePairing.mockRejectedValueOnce(
      new AcpTransportError('PAIRING_NOT_AUTHORIZED', 'forbidden')
    )
    const second = render(<ServerQrPanel allowWrites={false} remotePolicy="unrestricted" />)
    expect(
      await screen.findByText("This device isn't allowed to pair new devices.")
    ).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull()
    second.unmount()

    mockCreatePairing.mockRejectedValueOnce(new AcpTransportError('closed', 'socket closed'))
    const third = render(<ServerQrPanel allowWrites={true} remotePolicy="unrestricted" />)
    expect(
      await screen.findByText('Could not reach the server to create a pairing code.')
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
    third.unmount()
  })

  it('shows loading spinner and external retryable error states', () => {
    const { rerender } = render(
      <ServerQrPanel loading allowWrites={false} remotePolicy="unrestricted" />
    )
    expect(screen.getByLabelText('Loading server address')).toBeInTheDocument()

    const onRetry = vi.fn()
    rerender(
      <ServerQrPanel
        error="Could not load."
        onRetry={onRetry}
        allowWrites={false}
        remotePolicy="unrestricted"
      />
    )
    expect(screen.getByText('Could not load.')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(onRetry).toHaveBeenCalledTimes(1)
  })

  it('copies through the HTTP fallback when the Clipboard API is missing', async () => {
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: undefined })
    const exec = vi.fn(() => true)
    document.execCommand = exec
    render(<ServerQrPanel allowWrites={false} remotePolicy="unrestricted" />)

    await screen.findByTestId('server-qr')
    fireEvent.click(screen.getByRole('button', { name: 'Copy server link' }))

    await waitFor(() => expect(exec).toHaveBeenCalledWith('copy'))
    expect(screen.getByText('Copied')).toBeInTheDocument()
    expect(screen.queryByRole('alert')).toBeNull()
  })

  it('shows an error when the Clipboard API and the HTTP fallback both fail', async () => {
    writeTextMock.mockRejectedValue(new Error('denied'))
    document.execCommand = vi.fn(() => false)
    render(<ServerQrPanel allowWrites={false} remotePolicy="unrestricted" />)

    await screen.findByTestId('server-qr')
    fireEvent.click(screen.getByRole('button', { name: 'Copy server link' }))

    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent('Could not copy the link.')
    )
    expect(mockLog).toHaveBeenCalledWith(
      expect.objectContaining({
        level: 'warn',
        source: 'ServerQrPanel',
        message: 'copy pairing link failed'
      })
    )
  })
})
