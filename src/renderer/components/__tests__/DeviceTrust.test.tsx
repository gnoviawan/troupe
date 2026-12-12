import type {
  DeviceAccess,
  DevicePublic,
  PairingCreateReply
} from '@shared/types/generated/protocol'
import type { RemoteStatus } from '@shared/types/ipc.types'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { DevicePendingScreen } from '@/components/DevicePendingScreen'
import { ServerQrPanel } from '@/components/ServerQrPanel'
import {
  _resetDeviceTrustStoreForTesting,
  recordPendingApprovalCode
} from '@/hooks/use-device-trust'
import { type AcpTransport, AcpTransportError } from '@/lib/acp-transport'
import {
  _resetWebAuthGateForTesting,
  flagDeviceRejected,
  flagDeviceWaiting
} from '@/lib/web-auth-gate'
import { DevicesSection } from '@/pages/app-preferences/devices-section'

const { tauriRef, standaloneRef, admitsWritesRef, remotePolicyRef, remoteStatusRef } = vi.hoisted(
  () => ({
    tauriRef: { current: false },
    standaloneRef: { current: false },
    admitsWritesRef: { current: true },
    remotePolicyRef: {
      current: 'unrestricted' as 'unrestricted' | 'view-only' | 'off' | 'unresolved'
    },
    remoteStatusRef: { current: null as RemoteStatus | null }
  })
)

vi.mock('@/lib/tauri-runtime', () => ({
  isTauriContext: () => tauriRef.current
}))

vi.mock('@/hooks/use-is-standalone-server', () => ({
  useIsStandaloneServer: () => standaloneRef.current
}))

vi.mock('@/hooks/use-server-admits-remote-writes', () => ({
  useServerAdmitsRemoteWrites: () => admitsWritesRef.current
}))

vi.mock('@/stores/remote-status-store', () => ({
  useRemoteStatus: () => remoteStatusRef.current
}))

vi.mock('@/hooks/use-server-remote-policy', async () => {
  const actual = await import('@/hooks/use-server-remote-policy')
  return {
    ...actual,
    useServerRemotePolicy: () => remotePolicyRef.current
  }
})

vi.mock('@/lib/log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

vi.mock('qrcode.react', () => ({
  QRCodeSVG: ({ value }: { value: string }) => <div data-testid="pairing-qr" data-value={value} />
}))

vi.mock('framer-motion', async () => {
  const actual = await vi.importActual<typeof import('framer-motion')>('framer-motion')
  return {
    ...actual,
    useReducedMotion: () => true
  }
})

interface FakeTrustTransport extends Partial<AcpTransport> {
  createPairing: ReturnType<typeof vi.fn<(access: DeviceAccess) => Promise<PairingCreateReply>>>
  listDevices: ReturnType<typeof vi.fn<() => Promise<DevicePublic[]>>>
  approveDevice: ReturnType<
    typeof vi.fn<
      (deviceId: string, approvalCode: string, access: DeviceAccess) => Promise<DevicePublic>
    >
  >
  rejectDevice: ReturnType<
    typeof vi.fn<(deviceId: string) => Promise<{ deviceId: string; rejected: true }>>
  >
  revokeDevice: ReturnType<
    typeof vi.fn<(deviceId: string) => Promise<{ deviceId: string; revoked: true }>>
  >
  setDeviceAccess: ReturnType<
    typeof vi.fn<(deviceId: string, access: DeviceAccess) => Promise<DevicePublic>>
  >
  getAuthenticatedDeviceId: ReturnType<typeof vi.fn<() => string | null>>
  getAuthenticatedDeviceAccess: ReturnType<typeof vi.fn<() => DeviceAccess | null>>
  cancelPendingDevice: ReturnType<typeof vi.fn<() => Promise<void>>>
  emit: (eventName: string, payload: unknown) => void
}

function makeFakeTransport(
  devices: DevicePublic[] = [],
  currentDeviceId: string | null = null,
  currentDeviceAccess: DeviceAccess | null = null
): FakeTrustTransport {
  const listeners = new Map<string, Set<(payload: unknown) => void>>()
  let currentList = [...devices]

  return {
    createPairing: vi.fn(async (access: DeviceAccess) => ({
      url: `https://troupe.example/#pair=code-${access}&host=host-1&key=fp-1`,
      expiresAt: Date.now() + 120_000
    })),
    listDevices: vi.fn(async () => currentList),
    approveDevice: vi.fn(async (deviceId: string, _code: string, access: DeviceAccess) => {
      const updated: DevicePublic = {
        ...(currentList.find((d) => d.id === deviceId) ?? {
          id: deviceId,
          name: 'Phone',
          platform: 'iOS',
          firstSeen: 1_700_000_000_000,
          lastSeen: 1_700_000_000_000,
          access,
          approval: 'approved',
          revoked: false
        }),
        access,
        approval: 'approved'
      }
      currentList = currentList.map((d) => (d.id === deviceId ? updated : d))
      return updated
    }),
    rejectDevice: vi.fn(async (deviceId: string) => {
      currentList = currentList.map((d) =>
        d.id === deviceId ? { ...d, approval: 'rejected' as const } : d
      )
      return { deviceId, rejected: true as const }
    }),
    revokeDevice: vi.fn(async (deviceId: string) => {
      currentList = currentList.map((d) => (d.id === deviceId ? { ...d, revoked: true } : d))
      return { deviceId, revoked: true as const }
    }),
    setDeviceAccess: vi.fn(async (deviceId: string, access: DeviceAccess) => {
      currentList = currentList.map((d) => (d.id === deviceId ? { ...d, access } : d))
      const updated = currentList.find((d) => d.id === deviceId)
      if (!updated) throw new AcpTransportError('DEVICE_NOT_FOUND', 'device is not registered')
      return updated
    }),
    getAuthenticatedDeviceId: vi.fn(() => currentDeviceId),
    getAuthenticatedDeviceAccess: vi.fn(() => currentDeviceAccess),
    cancelPendingDevice: vi.fn(async () => {}),
    onEvent<T>(eventName: string, callback: (payload: T) => void): () => void {
      let set = listeners.get(eventName)
      if (!set) {
        set = new Set()
        listeners.set(eventName, set)
      }
      const wrapped = callback as (payload: unknown) => void
      set.add(wrapped)
      return () => {
        set?.delete(wrapped)
      }
    },
    emit(eventName: string, payload: unknown): void {
      for (const cb of listeners.get(eventName) ?? []) cb(payload)
    }
  }
}

const NOW = 1_700_000_600_000

const PENDING_PHONE: DevicePublic = {
  id: 'dev-pending-1',
  name: 'Pixel 9',
  platform: 'Android',
  firstSeen: NOW - 15_000,
  lastSeen: NOW - 5_000,
  access: 'full-control',
  approval: 'pending',
  revoked: false
}

const APPROVED_LAPTOP: DevicePublic = {
  id: 'dev-approved-1',
  name: 'MacBook Pro',
  platform: 'macOS',
  firstSeen: NOW - 3_600_000,
  lastSeen: NOW - 120_000,
  access: 'full-control',
  approval: 'approved',
  revoked: false
}

const APPROVED_TABLET: DevicePublic = {
  id: 'dev-approved-2',
  name: 'iPad Air',
  platform: 'iPadOS',
  firstSeen: NOW - 7_200_000,
  lastSeen: NOW - 300_000,
  access: 'view-only',
  approval: 'approved',
  revoked: false
}

const REVOKED_DEVICE: DevicePublic = {
  id: 'dev-revoked-1',
  name: 'Old Browser',
  platform: 'Linux',
  firstSeen: NOW - 86_400_000,
  lastSeen: NOW - 7_200_000,
  access: 'view-only',
  approval: 'approved',
  revoked: true
}

const CONNECT_VIEWER: DevicePublic = {
  id: 'dev-connect-1',
  name: 'Pixel 8',
  platform: 'Android',
  firstSeen: NOW - 60_000,
  lastSeen: NOW - 10_000,
  access: 'view-only',
  approval: 'approved',
  revoked: false,
  origin: 'connect',
  changesRequested: true
}

const DESKTOP_RUNNING_STATUS: RemoteStatus = {
  running: true,
  url: 'http://127.0.0.1:5123',
  port: 5123,
  bindMode: 'localhost',
  bindHost: '127.0.0.1',
  tunnelUrl: null,
  allowWrites: true,
  remotePolicy: 'unrestricted'
}

describe('Device trust UI (d8)', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    tauriRef.current = false
    standaloneRef.current = false
    admitsWritesRef.current = true
    remotePolicyRef.current = 'unrestricted'
    remoteStatusRef.current = null
    _resetDeviceTrustStoreForTesting()
    _resetWebAuthGateForTesting()
  })

  afterEach(() => {
    vi.useRealTimers()
    _resetDeviceTrustStoreForTesting()
    _resetWebAuthGateForTesting()
  })

  describe('Pairing QR (ServerQrPanel)', () => {
    it('shows the pairing code from pairing.create, counts down, and regenerates after expiry', async () => {
      vi.useFakeTimers()
      vi.setSystemTime(NOW)
      const createPairing = vi
        .fn<(access: DeviceAccess) => Promise<PairingCreateReply>>()
        .mockResolvedValueOnce({
          url: 'https://host.example/#pair=token-first&host=h1&key=k1',
          expiresAt: NOW + 2_000
        })
        .mockResolvedValueOnce({
          url: 'https://host.example/#pair=token-second&host=h1&key=k1',
          expiresAt: NOW + 122_000
        })

      render(
        <ServerQrPanel
          allowWrites={true}
          remotePolicy="unrestricted"
          createPairing={createPairing}
        />
      )
      await act(async () => {
        await Promise.resolve()
      })

      expect(createPairing).toHaveBeenCalledTimes(1)
      expect(createPairing).toHaveBeenLastCalledWith('full-control')
      expect(screen.getByTestId('pairing-qr')).toHaveAttribute(
        'data-value',
        'https://host.example/#pair=token-first&host=h1&key=k1'
      )
      expect(screen.getByText('Expires in 0:02')).toBeInTheDocument()

      await act(async () => {
        await vi.advanceTimersByTimeAsync(1_000)
      })
      expect(screen.getByText('Expires in 0:01')).toBeInTheDocument()

      await act(async () => {
        await vi.advanceTimersByTimeAsync(1_000)
      })
      expect(createPairing).toHaveBeenCalledTimes(2)
      expect(screen.getByTestId('pairing-qr')).toHaveAttribute(
        'data-value',
        'https://host.example/#pair=token-second&host=h1&key=k1'
      )
      expect(screen.getByText('Expires in 2:00')).toBeInTheDocument()
    })

    it('lets the operator choose View only or Full control', async () => {
      const createPairing = vi.fn(async (access: DeviceAccess) => ({
        url: `https://host.example/#pair=${access}&host=h1&key=k1`,
        expiresAt: NOW + 120_000
      }))

      render(
        <ServerQrPanel
          allowWrites={true}
          remotePolicy="unrestricted"
          createPairing={createPairing}
        />
      )
      await screen.findByTestId('pairing-qr')
      expect(createPairing).toHaveBeenLastCalledWith('full-control')

      fireEvent.click(screen.getByRole('radio', { name: 'View only' }))
      await waitFor(() => expect(createPairing).toHaveBeenLastCalledWith('view-only'))

      fireEvent.click(screen.getByRole('radio', { name: 'Full control' }))
      await waitFor(() => expect(createPairing).toHaveBeenLastCalledWith('full-control'))
    })

    it('hides the old full-control QR and prevents copying it while switching to View only', async () => {
      const writeText = vi.fn().mockResolvedValue(undefined)
      Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })

      let resolveViewOnly!: (reply: PairingCreateReply) => void
      const viewOnlyPromise = new Promise<PairingCreateReply>((resolve) => {
        resolveViewOnly = resolve
      })
      const createPairing = vi
        .fn<(access: DeviceAccess) => Promise<PairingCreateReply>>()
        .mockResolvedValueOnce({
          url: 'https://troupe.example/#pair=secret-full-control&host=host-1&key=fp-1',
          expiresAt: Date.now() + 120_000
        })
        .mockReturnValueOnce(viewOnlyPromise)

      render(
        <ServerQrPanel allowWrites remotePolicy="unrestricted" createPairing={createPairing} />
      )
      await waitFor(() =>
        expect(screen.getByTestId('pairing-qr')).toHaveAttribute(
          'data-value',
          'https://troupe.example/#pair=secret-full-control&host=host-1&key=fp-1'
        )
      )

      fireEvent.click(screen.getByRole('radio', { name: 'View only' }))

      // Immediately while the view-only link is still in flight, the old full-control QR
      // and copy button must NOT be shown or copyable.
      await waitFor(() => expect(screen.queryByTestId('pairing-qr')).toBeNull())
      expect(screen.queryByRole('button', { name: 'Copy server link' })).toBeNull()
      expect(writeText).not.toHaveBeenCalled()

      resolveViewOnly({
        url: 'https://troupe.example/#pair=secret-view-only&host=host-1&key=fp-1',
        expiresAt: Date.now() + 120_000
      })

      await waitFor(() =>
        expect(screen.getByTestId('pairing-qr')).toHaveAttribute(
          'data-value',
          'https://troupe.example/#pair=secret-view-only&host=host-1&key=fp-1'
        )
      )
      fireEvent.click(screen.getByRole('button', { name: 'Copy server link' }))
      await waitFor(() =>
        expect(writeText).toHaveBeenCalledWith(
          'https://troupe.example/#pair=secret-view-only&host=host-1&key=fp-1'
        )
      )
    })

    it('shows the exact administrator-off literal when pairing is turned off by policy', async () => {
      const createPairing = vi.fn()
      render(<ServerQrPanel allowWrites={true} remotePolicy="off" createPairing={createPairing} />)

      expect(screen.getByText('Turned off by your administrator')).toBeInTheDocument()
      expect(createPairing).not.toHaveBeenCalled()
      expect(screen.queryByTestId('pairing-qr')).toBeNull()
    })

    it('maps REMOTE_POLICY_OFF, PAIRING_NOT_AUTHORIZED, PAIRING_UNAVAILABLE, and network errors to clear copy', async () => {
      const policyOff = vi
        .fn()
        .mockRejectedValueOnce(new AcpTransportError('REMOTE_POLICY_OFF', 'off'))
      const first = render(
        <ServerQrPanel allowWrites={true} remotePolicy="unrestricted" createPairing={policyOff} />
      )
      expect(await screen.findByText('Turned off by your administrator')).toBeInTheDocument()
      first.unmount()

      const forbidden = vi
        .fn()
        .mockRejectedValueOnce(new AcpTransportError('PAIRING_NOT_AUTHORIZED', 'nope'))
      const second = render(
        <ServerQrPanel allowWrites={true} remotePolicy="unrestricted" createPairing={forbidden} />
      )
      expect(
        await screen.findByText("This device isn't allowed to pair new devices.")
      ).toBeInTheDocument()
      second.unmount()

      const unavailable = vi
        .fn()
        .mockRejectedValueOnce(new AcpTransportError('PAIRING_UNAVAILABLE', 'no listener'))
      const third = render(
        <ServerQrPanel allowWrites={true} remotePolicy="unrestricted" createPairing={unavailable} />
      )
      expect(
        await screen.findByText('Pairing is unavailable until a LAN listener or tunnel is running.')
      ).toBeInTheDocument()
      expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
      third.unmount()

      const network = vi.fn().mockRejectedValueOnce(new AcpTransportError('closed', 'dropped'))
      const fourth = render(
        <ServerQrPanel allowWrites={true} remotePolicy="unrestricted" createPairing={network} />
      )
      expect(
        await screen.findByText('Could not reach the server to create a pairing code.')
      ).toBeInTheDocument()
      expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
      fourth.unmount()
    })
  })

  describe('Paired devices list (DevicesSection)', () => {
    it('shows a Troupe Connect device that wants to make changes with its code, and Approve grants full control', async () => {
      recordPendingApprovalCode(CONNECT_VIEWER.id, '482913')
      const transport = makeFakeTransport([APPROVED_TABLET, CONNECT_VIEWER])
      render(<DevicesSection transport={transport} />)

      const request = await screen.findByTestId(`change-request-${CONNECT_VIEWER.id}`)
      expect(within(request).getByText('Pixel 8 wants to make changes')).toBeInTheDocument()
      expect(request).toHaveTextContent('Check that Pixel 8 shows 482 913.')
      expect(
        within(request).getByTestId(`change-request-code-${CONNECT_VIEWER.id}`)
      ).toHaveTextContent('482 913')
      // The device stays a normal, usable view-only row meanwhile.
      const row = screen.getByTestId(`device-row-${CONNECT_VIEWER.id}`)
      expect(within(row).getByText('Approved')).toBeInTheDocument()

      fireEvent.click(within(request).getByRole('button', { name: 'Approve' }))
      await waitFor(() =>
        expect(transport.approveDevice).toHaveBeenCalledWith(
          'dev-connect-1',
          '482913',
          'full-control'
        )
      )
    })

    it('Deny declines the request to make changes through devices.reject', async () => {
      recordPendingApprovalCode(CONNECT_VIEWER.id, '482913')
      const transport = makeFakeTransport([CONNECT_VIEWER])
      render(<DevicesSection transport={transport} />)
      const request = await screen.findByTestId(`change-request-${CONNECT_VIEWER.id}`)
      fireEvent.click(within(request).getByRole('button', { name: 'Deny' }))
      await waitFor(() => expect(transport.rejectDevice).toHaveBeenCalledWith('dev-connect-1'))
      expect(transport.approveDevice).not.toHaveBeenCalled()
    })

    it('asks for the code shown on the device when this computer missed the request event', async () => {
      const transport = makeFakeTransport([CONNECT_VIEWER])
      render(<DevicesSection transport={transport} />)
      const request = await screen.findByTestId(`change-request-${CONNECT_VIEWER.id}`)
      const approve = within(request).getByRole('button', { name: 'Approve' })
      expect(approve).toBeDisabled()
      fireEvent.change(within(request).getByLabelText('Code shown on Pixel 8'), {
        target: { value: '48 29 13' }
      })
      expect(approve).toBeEnabled()
      fireEvent.click(approve)
      await waitFor(() =>
        expect(transport.approveDevice).toHaveBeenCalledWith(
          'dev-connect-1',
          '482913',
          'full-control'
        )
      )
    })

    it('shows no request row for a view-only device that is not asking', async () => {
      const transport = makeFakeTransport([APPROVED_TABLET])
      render(<DevicesSection transport={transport} />)
      await screen.findByTestId(`device-row-${APPROVED_TABLET.id}`)
      expect(screen.queryByTestId(`change-request-${APPROVED_TABLET.id}`)).toBeNull()
    })

    it('shows pending device approval code and calls devices.approve and devices.reject with the device id', async () => {
      recordPendingApprovalCode(PENDING_PHONE.id, '482910')
      const transport = makeFakeTransport([PENDING_PHONE, APPROVED_TABLET])
      render(<DevicesSection transport={transport} />)

      const pendingRow = await screen.findByTestId(`device-row-${PENDING_PHONE.id}`)
      expect(within(pendingRow).getByText('Pixel 9')).toBeInTheDocument()
      expect(within(pendingRow).getByText('Pending approval')).toBeInTheDocument()
      expect(within(pendingRow).getByTestId(`approval-code-${PENDING_PHONE.id}`)).toHaveTextContent(
        '482910'
      )

      fireEvent.click(within(pendingRow).getByRole('button', { name: 'Approve' }))

      await waitFor(() =>
        expect(transport.approveDevice).toHaveBeenCalledWith(
          'dev-pending-1',
          '482910',
          'full-control'
        )
      )

      // Also verify Reject on a pending device row.
      const rejectTarget: DevicePublic = {
        ...PENDING_PHONE,
        id: 'dev-pending-2',
        name: 'Unknown Phone'
      }
      recordPendingApprovalCode(rejectTarget.id, '739104')
      const rejectTransport = makeFakeTransport([rejectTarget])
      const second = render(<DevicesSection transport={rejectTransport} />)
      const rejectRow = await screen.findByTestId('device-row-dev-pending-2')
      expect(within(rejectRow).getByTestId('approval-code-dev-pending-2')).toHaveTextContent(
        '739104'
      )
      fireEvent.click(within(rejectRow).getByRole('button', { name: 'Reject' }))

      await waitFor(() =>
        expect(rejectTransport.rejectDevice).toHaveBeenCalledWith('dev-pending-2')
      )
      second.unmount()
    })

    it('lets the user enter the 6-digit approval code manually when no live device.paired event was received', async () => {
      const transport = makeFakeTransport([PENDING_PHONE])
      render(<DevicesSection transport={transport} />)

      const pendingRow = await screen.findByTestId(`device-row-${PENDING_PHONE.id}`)
      const approveBtn = within(pendingRow).getByRole('button', { name: 'Approve' })
      expect(approveBtn).toBeDisabled()

      const codeInput = within(pendingRow).getByLabelText('Approval code for Pixel 9')
      fireEvent.change(codeInput, { target: { value: '123456' } })
      expect(approveBtn).toBeEnabled()

      fireEvent.click(approveBtn)
      await waitFor(() =>
        expect(transport.approveDevice).toHaveBeenCalledWith(
          'dev-pending-1',
          '123456',
          'full-control'
        )
      )
    })

    it('requires confirmation before calling devices.revoke and marks This device with a self-revoke warning', async () => {
      const transport = makeFakeTransport(
        [APPROVED_LAPTOP, APPROVED_TABLET, REVOKED_DEVICE],
        APPROVED_LAPTOP.id
      )
      render(<DevicesSection transport={transport} />)

      const selfRow = await screen.findByTestId(`device-row-${APPROVED_LAPTOP.id}`)
      expect(within(selfRow).getByText('MacBook Pro')).toBeInTheDocument()
      expect(within(selfRow).getByText('This device')).toBeInTheDocument()
      expect(within(selfRow).getByText('Approved')).toBeInTheDocument()

      const tabletRow = screen.getByTestId(`device-row-${APPROVED_TABLET.id}`)
      expect(within(tabletRow).getByText('iPad Air')).toBeInTheDocument()
      expect(within(tabletRow).getByText(/iPadOS · View only/)).toBeInTheDocument()

      const revokedRow = screen.getByTestId(`device-row-${REVOKED_DEVICE.id}`)
      expect(within(revokedRow).getByText('Revoked')).toBeInTheDocument()
      expect(within(revokedRow).queryByRole('button', { name: 'Revoke' })).toBeNull()

      // Revoking another device opens confirm dialog first (no immediate call).
      fireEvent.click(within(tabletRow).getByRole('button', { name: 'Revoke' }))
      expect(transport.revokeDevice).not.toHaveBeenCalled()
      const dialog = screen.getByRole('alertdialog')
      expect(within(dialog).getByText('Revoke device?')).toBeInTheDocument()
      fireEvent.click(within(dialog).getByRole('button', { name: 'Revoke' }))
      await waitFor(() => expect(transport.revokeDevice).toHaveBeenCalledWith('dev-approved-2'))

      // Revoking "This device" warns explicitly before allowing confirm.
      fireEvent.click(within(selfRow).getByRole('button', { name: 'Revoke' }))
      const selfDialog = screen.getByRole('alertdialog')
      expect(within(selfDialog).getByText('Revoke this device?')).toBeInTheDocument()
      expect(
        within(selfDialog).getByText(/Warning: MacBook Pro is this device/)
      ).toBeInTheDocument()
      fireEvent.click(within(selfDialog).getByRole('button', { name: 'Revoke this device' }))
      await waitFor(() => expect(transport.revokeDevice).toHaveBeenCalledWith('dev-approved-1'))
    })

    it('renders the empty state literal when no devices are paired', async () => {
      const transport = makeFakeTransport([])
      render(<DevicesSection transport={transport} />)

      expect(await screen.findByText('No paired devices')).toBeInTheDocument()
      expect(
        screen.getByText('Devices that scan a pairing QR code appear here.')
      ).toBeInTheDocument()
    })

    it('renders the error state literal with Try again when devices.list fails', async () => {
      const transport = makeFakeTransport([])
      transport.listDevices
        .mockRejectedValueOnce(new AcpTransportError('closed', 'disconnected'))
        .mockResolvedValueOnce([APPROVED_TABLET])

      render(<DevicesSection transport={transport} />)

      expect(await screen.findByText('Could not load paired devices.')).toBeInTheDocument()
      fireEvent.click(screen.getByRole('button', { name: 'Try again' }))

      await waitFor(() => expect(screen.getByText('iPad Air')).toBeInTheDocument())
      expect(transport.listDevices).toHaveBeenCalledTimes(2)
    })

    it('refreshes live on device.paired events and on window focus', async () => {
      const transport = makeFakeTransport([])
      render(<DevicesSection transport={transport} />)

      expect(await screen.findByText('No paired devices')).toBeInTheDocument()
      expect(transport.listDevices).toHaveBeenCalledTimes(1)

      transport.listDevices.mockResolvedValue([PENDING_PHONE])
      act(() => {
        transport.emit('device.paired', {
          device: PENDING_PHONE,
          approvalCode: '551122'
        })
      })

      expect(await screen.findByTestId('approval-code-dev-pending-1')).toHaveTextContent('551122')
      expect(transport.listDevices).toHaveBeenCalledTimes(2)

      act(() => {
        window.dispatchEvent(new Event('focus'))
      })
      await waitFor(() => expect(transport.listDevices).toHaveBeenCalledTimes(3))
    })

    it('fails closed on desktop while remote_server_status is unresolved, then renders Pair a device and approve/reject/revoke after unrestricted resolves', async () => {
      tauriRef.current = true
      remoteStatusRef.current = null
      recordPendingApprovalCode(PENDING_PHONE.id, '482910')
      const transport = makeFakeTransport([PENDING_PHONE, APPROVED_TABLET])
      const { rerender } = render(<DevicesSection transport={transport} />)

      // Before remote_server_status resolves: loading state only, no listDevices call,
      // no Pair a device button, and no Approve/Reject/Revoke controls.
      expect(screen.getByLabelText('Loading paired devices')).toBeInTheDocument()
      expect(transport.listDevices).not.toHaveBeenCalled()
      expect(screen.queryByRole('button', { name: 'Pair a device' })).toBeNull()
      expect(screen.queryByRole('button', { name: 'Approve' })).toBeNull()
      expect(screen.queryByRole('button', { name: 'Reject' })).toBeNull()
      expect(screen.queryByRole('button', { name: 'Revoke' })).toBeNull()
      expect(screen.queryByText('Turned off by your administrator')).toBeNull()

      // After remote_server_status resolves with unrestricted: controls and device rows appear.
      remoteStatusRef.current = DESKTOP_RUNNING_STATUS
      rerender(<DevicesSection transport={transport} />)

      const pendingRow = await screen.findByTestId(`device-row-${PENDING_PHONE.id}`)
      expect(within(pendingRow).getByRole('button', { name: 'Approve' })).toBeEnabled()
      expect(within(pendingRow).getByRole('button', { name: 'Reject' })).toBeEnabled()
      const approvedRow = screen.getByTestId(`device-row-${APPROVED_TABLET.id}`)
      expect(within(approvedRow).getByRole('button', { name: 'Revoke' })).toBeEnabled()

      fireEvent.click(screen.getByRole('button', { name: 'Pair a device' }))
      expect(await screen.findByTestId('pairing-qr')).toBeInTheDocument()
      expect(transport.createPairing).toHaveBeenCalledWith('full-control')
    })

    it('works on desktop (Tauri) and offers an inline Pair a device QR panel', async () => {
      tauriRef.current = true
      remoteStatusRef.current = DESKTOP_RUNNING_STATUS
      const transport = makeFakeTransport([APPROVED_TABLET])
      render(<DevicesSection transport={transport} />)

      expect(await screen.findByText('iPad Air')).toBeInTheDocument()
      fireEvent.click(screen.getByRole('button', { name: 'Pair a device' }))
      expect(await screen.findByTestId('pairing-qr')).toBeInTheDocument()
      expect(transport.createPairing).toHaveBeenCalledWith('full-control')
    })

    it('lets an approved full-control browser on a desktop shared-live host create a pairing and respects policy', async () => {
      tauriRef.current = false
      standaloneRef.current = false
      admitsWritesRef.current = true
      remotePolicyRef.current = 'unrestricted'
      const transport = makeFakeTransport(
        [APPROVED_LAPTOP, APPROVED_TABLET],
        APPROVED_LAPTOP.id,
        'full-control'
      )
      const { rerender } = render(<DevicesSection transport={transport} />)

      expect(await screen.findByText('MacBook Pro')).toBeInTheDocument()
      const pairBtn = screen.getByRole('button', { name: 'Pair a device' })
      fireEvent.click(pairBtn)
      expect(await screen.findByTestId('pairing-qr')).toHaveAttribute(
        'data-value',
        'https://troupe.example/#pair=code-full-control&host=host-1&key=fp-1'
      )
      expect(transport.createPairing).toHaveBeenCalledWith('full-control')

      // Policy view-only hides Pair a device on shared-live web
      remotePolicyRef.current = 'view-only'
      rerender(<DevicesSection transport={transport} />)
      expect(screen.queryByRole('button', { name: /Pair a device|Hide pairing QR/ })).toBeNull()
      expect(screen.queryByTestId('pairing-qr')).toBeNull()

      // Policy off hides Pair a device and renders admin-off copy
      remotePolicyRef.current = 'off'
      rerender(<DevicesSection transport={transport} />)
      expect(screen.queryByRole('button', { name: /Pair a device|Hide pairing QR/ })).toBeNull()
      expect(screen.getByText('Turned off by your administrator')).toBeInTheDocument()
    })

    it('hides Pair a device for a view-only browser on a desktop shared-live host', async () => {
      tauriRef.current = false
      standaloneRef.current = false
      admitsWritesRef.current = true
      remotePolicyRef.current = 'unrestricted'
      const viewOnlyTransport = makeFakeTransport(
        [APPROVED_LAPTOP, APPROVED_TABLET],
        APPROVED_TABLET.id,
        'view-only'
      )
      const { unmount } = render(<DevicesSection transport={viewOnlyTransport} />)

      expect(await screen.findByText('iPad Air')).toBeInTheDocument()
      expect(screen.queryByRole('button', { name: 'Pair a device' })).toBeNull()
      expect(viewOnlyTransport.createPairing).not.toHaveBeenCalled()
      unmount()

      // Also hidden when the host does not admit remote writes
      admitsWritesRef.current = false
      const writesOffTransport = makeFakeTransport(
        [APPROVED_LAPTOP],
        APPROVED_LAPTOP.id,
        'full-control'
      )
      render(<DevicesSection transport={writesOffTransport} />)
      expect(await screen.findByText('MacBook Pro')).toBeInTheDocument()
      expect(screen.queryByRole('button', { name: 'Pair a device' })).toBeNull()
    })

    it('changes an approved device between View only and Full control with devices.set_access', async () => {
      const { logFrontendError } = await import('@/lib/log-api')
      const transport = makeFakeTransport([
        APPROVED_LAPTOP,
        APPROVED_TABLET,
        REVOKED_DEVICE,
        PENDING_PHONE
      ])
      render(<DevicesSection transport={transport} />)

      const tabletRow = await screen.findByTestId(`device-row-${APPROVED_TABLET.id}`)
      fireEvent.click(within(tabletRow).getByRole('button', { name: 'Change to Full control' }))
      await waitFor(() =>
        expect(transport.setDeviceAccess).toHaveBeenCalledWith('dev-approved-2', 'full-control')
      )
      expect(await within(tabletRow).findByText(/iPadOS · Full control/)).toBeInTheDocument()
      expect(logFrontendError).toHaveBeenCalledWith(
        expect.objectContaining({
          source: 'useDeviceList',
          message: 'devices.set_access succeeded (access=full-control)'
        })
      )

      const laptopRow = screen.getByTestId(`device-row-${APPROVED_LAPTOP.id}`)
      fireEvent.click(within(laptopRow).getByRole('button', { name: 'Change to View only' }))
      await waitFor(() =>
        expect(transport.setDeviceAccess).toHaveBeenCalledWith('dev-approved-1', 'view-only')
      )

      // Revoked and pending rows have no access action.
      const revokedRow = screen.getByTestId(`device-row-${REVOKED_DEVICE.id}`)
      expect(within(revokedRow).queryByRole('button', { name: /Change to/ })).toBeNull()
      const pendingRow = screen.getByTestId(`device-row-${PENDING_PHONE.id}`)
      expect(within(pendingRow).queryByRole('button', { name: /Change to/ })).toBeNull()
    })

    it('asks for confirmation before This device changes itself to View only', async () => {
      const transport = makeFakeTransport([APPROVED_LAPTOP, APPROVED_TABLET], APPROVED_LAPTOP.id)
      render(<DevicesSection transport={transport} />)

      const selfRow = await screen.findByTestId(`device-row-${APPROVED_LAPTOP.id}`)
      fireEvent.click(within(selfRow).getByRole('button', { name: 'Change to View only' }))
      expect(transport.setDeviceAccess).not.toHaveBeenCalled()
      const dialog = screen.getByRole('alertdialog')
      expect(within(dialog).getByText('Change this device to View only?')).toBeInTheDocument()
      expect(
        within(dialog).getByText(
          'Warning: MacBook Pro is this device. Changing it to View only will reconnect your session and remove its full control, including managing paired devices. Only another full-control device can change it back.'
        )
      ).toBeInTheDocument()

      // Cancel sends nothing.
      fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }))
      await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
      expect(transport.setDeviceAccess).not.toHaveBeenCalled()

      // Confirm sends view-only and closes the dialog.
      fireEvent.click(within(selfRow).getByRole('button', { name: 'Change to View only' }))
      const confirmDialog = screen.getByRole('alertdialog')
      fireEvent.click(
        within(confirmDialog).getByRole('button', { name: 'Change this device to View only' })
      )
      await waitFor(() =>
        expect(transport.setDeviceAccess).toHaveBeenCalledWith('dev-approved-1', 'view-only')
      )
      await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())

      // Raising another device still sends at once.
      const tabletRow = screen.getByTestId(`device-row-${APPROVED_TABLET.id}`)
      fireEvent.click(within(tabletRow).getByRole('button', { name: 'Change to Full control' }))
      await waitFor(() =>
        expect(transport.setDeviceAccess).toHaveBeenCalledWith('dev-approved-2', 'full-control')
      )
    })

    it('disables raising a device to Full control with the admin text under a view-only policy', async () => {
      remotePolicyRef.current = 'view-only'
      const transport = makeFakeTransport([APPROVED_LAPTOP, APPROVED_TABLET])
      render(<DevicesSection transport={transport} />)

      const tabletRow = await screen.findByTestId(`device-row-${APPROVED_TABLET.id}`)
      const raise = within(tabletRow).getByRole('button', { name: 'Change to Full control' })
      expect(raise).toBeDisabled()
      expect(
        within(tabletRow).getByText('Limited to view-only by your administrator')
      ).toBeInTheDocument()
      fireEvent.click(raise)
      expect(transport.setDeviceAccess).not.toHaveBeenCalled()

      // Lowering a full-control device stays available.
      const laptopRow = screen.getByTestId(`device-row-${APPROVED_LAPTOP.id}`)
      const lower = within(laptopRow).getByRole('button', { name: 'Change to View only' })
      expect(lower).toBeEnabled()
      expect(within(laptopRow).queryByText('Limited to view-only by your administrator')).toBeNull()
    })

    it('shows the admin text when the host refuses full control by policy', async () => {
      const transport = makeFakeTransport([APPROVED_TABLET])
      transport.setDeviceAccess.mockRejectedValueOnce(
        new AcpTransportError(
          'REMOTE_POLICY_VIEW_ONLY',
          'Limited to view-only by your administrator'
        )
      )
      render(<DevicesSection transport={transport} />)
      const tabletRow = await screen.findByTestId(`device-row-${APPROVED_TABLET.id}`)
      fireEvent.click(within(tabletRow).getByRole('button', { name: 'Change to Full control' }))
      expect(await within(tabletRow).findByRole('alert')).toHaveTextContent(
        'Limited to view-only by your administrator'
      )
    })

    it('does not offer an access change for an approved legacy compatibility device', async () => {
      const compatDevice: DevicePublic = {
        ...APPROVED_TABLET,
        id: 'dev-compat-1',
        name: 'Legacy Browser',
        access: 'full-control',
        origin: 'compat',
        compat: true,
        requiresTokenRotation: true
      }
      const transport = makeFakeTransport([compatDevice, APPROVED_TABLET])
      render(<DevicesSection transport={transport} />)

      const compatRow = await screen.findByTestId(`device-row-${compatDevice.id}`)
      const change = within(compatRow).getByRole('button', { name: 'Change to View only' })
      expect(change).toBeDisabled()
      expect(
        within(compatRow).getByText(
          'Legacy token clients keep their access. Pair this device again to change it.'
        )
      ).toBeInTheDocument()
      fireEvent.click(change)
      expect(transport.setDeviceAccess).not.toHaveBeenCalled()
      // Revoke stays available, and signed devices keep their access action.
      expect(within(compatRow).getByRole('button', { name: 'Revoke' })).toBeEnabled()
      const tabletRow = screen.getByTestId(`device-row-${APPROVED_TABLET.id}`)
      expect(
        within(tabletRow).getByRole('button', { name: 'Change to Full control' })
      ).toBeEnabled()
    })

    it('shows the legacy-device text when the host refuses a compat access change', async () => {
      const transport = makeFakeTransport([APPROVED_TABLET])
      transport.setDeviceAccess.mockRejectedValueOnce(
        new AcpTransportError('DEVICE_ACCESS_COMPAT_UNSUPPORTED', 'legacy device')
      )
      render(<DevicesSection transport={transport} />)
      const tabletRow = await screen.findByTestId(`device-row-${APPROVED_TABLET.id}`)
      fireEvent.click(within(tabletRow).getByRole('button', { name: 'Change to Full control' }))
      expect(await within(tabletRow).findByRole('alert')).toHaveTextContent(
        'Legacy token clients keep their access. Pair this device again to change it.'
      )
    })

    it('shows visible error copy when approve, reject, or revoke fails', async () => {
      recordPendingApprovalCode(PENDING_PHONE.id, '482910')
      const transport = makeFakeTransport([PENDING_PHONE, APPROVED_TABLET], APPROVED_LAPTOP.id)
      transport.approveDevice.mockRejectedValueOnce(
        new AcpTransportError('DEVICE_APPROVAL_CODE_INVALID', 'mismatch')
      )
      transport.rejectDevice.mockRejectedValueOnce(new Error('network down'))
      transport.revokeDevice.mockRejectedValueOnce(new Error('revoke failed'))

      render(<DevicesSection transport={transport} />)

      const pendingRow = await screen.findByTestId('device-row-dev-pending-1')
      fireEvent.click(within(pendingRow).getByRole('button', { name: 'Approve' }))
      expect(await within(pendingRow).findByRole('alert')).toHaveTextContent(
        'Approval code does not match.'
      )

      fireEvent.click(within(pendingRow).getByRole('button', { name: 'Reject' }))
      expect(await within(pendingRow).findByRole('alert')).toHaveTextContent(
        'Could not update device trust. Try again.'
      )

      const tabletRow = screen.getByTestId('device-row-dev-approved-2')
      fireEvent.click(within(tabletRow).getByRole('button', { name: 'Revoke' }))
      const dialog = await screen.findByRole('alertdialog')
      fireEvent.click(within(dialog).getByRole('button', { name: 'Revoke' }))
      expect(await within(dialog).findByRole('alert')).toHaveTextContent(
        'Could not update device trust. Try again.'
      )
    })
  })

  describe('Pending and rejected screens for THIS browser (DevicePendingScreen)', () => {
    it('shows Waiting for approval with the short code and Cancel forgets the pending credential', async () => {
      const transport = makeFakeTransport()
      flagDeviceWaiting('482910')
      render(<DevicePendingScreen transport={transport} />)

      expect(screen.getByText('Waiting for approval')).toBeInTheDocument()
      expect(screen.getByTestId('device-approval-code')).toHaveTextContent('482910')

      fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
      await waitFor(() => expect(transport.cancelPendingDevice).toHaveBeenCalledTimes(1))
    })

    it('surfaces a retryable error alert if Cancel fails to clear the pending credential', async () => {
      const transport = makeFakeTransport()
      transport.cancelPendingDevice.mockRejectedValueOnce(new Error('indexeddb busy'))
      flagDeviceWaiting('482910')
      render(<DevicePendingScreen transport={transport} />)

      fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))
      expect(await screen.findByRole('alert')).toHaveTextContent(
        'Could not clear the pending device credential. Try again.'
      )
    })

    it('shows This device was not approved with a Pair again action when rejected', async () => {
      const transport = makeFakeTransport()
      const onPairAgain = vi.fn()
      flagDeviceRejected('DeviceApproval')
      render(<DevicePendingScreen transport={transport} onPairAgain={onPairAgain} />)

      expect(screen.getByText('This device was not approved')).toBeInTheDocument()
      const pairAgainButton = screen.getByRole('button', { name: 'Pair again' })
      expect(pairAgainButton).toBeInTheDocument()

      fireEvent.click(pairAgainButton)
      await waitFor(() => expect(transport.cancelPendingDevice).toHaveBeenCalledTimes(1))
      expect(onPairAgain).toHaveBeenCalledTimes(1)
    })
  })
})
