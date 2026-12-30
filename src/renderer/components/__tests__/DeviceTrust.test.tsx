import type {
  DeviceAccess,
  DevicePublic,
  PairingCreateReply
} from '@shared/types/generated/protocol'
import type { RemoteStatus } from '@shared/types/ipc.types'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { DevicePendingScreen } from '@/components/DevicePendingScreen'
import { ServerQrPanel } from '@/components/ServerQrPanel'
import { _resetDeviceTrustStoreForTesting } from '@/hooks/use-device-trust'
import { type AcpTransport, AcpTransportError } from '@/lib/acp-transport'
import {
  _resetWebAuthGateForTesting,
  flagDeviceRejected,
  flagDeviceWaiting
} from '@/lib/web-auth-gate'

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
        await screen.findByText(
          'Pairing is unavailable until a LAN listener or tunnel is running. While End-to-end encrypted relay only is on in Troupe Connect, sign in to Troupe Connect on the other device instead.'
        )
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
