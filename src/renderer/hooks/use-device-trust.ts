import type { DeviceAccess, PairingCreateReply } from '@shared/types/generated/protocol'
import type { RemotePolicy } from '@shared/types/ipc.types'
import { useCallback, useEffect, useRef, useState } from 'react'
import { ADMIN_OFF_MESSAGE, ADMIN_VIEW_ONLY_MESSAGE } from '@/hooks/use-server-remote-policy'
import { getAcpTransport } from '@/lib/acp-transport'
import { logFrontendError } from '@/lib/log-api'

/**
 * Shared copy for device-trust UI (pairing QR, paired devices list, and the
 * pending/rejected approval screens) so React and Rune keep 1:1 parity.
 */
export const DEVICE_TRUST_COPY = {
  adminOff: ADMIN_OFF_MESSAGE,
  adminViewOnly: ADMIN_VIEW_ONLY_MESSAGE,
  pairingNotAllowed: "This device isn't allowed to pair new devices.",
  pairingUnavailable: 'Pairing is unavailable until a LAN listener or tunnel is running.',
  pairingNetworkError: 'Could not reach the server to create a pairing code.',
  devicesNotAllowed: "This device isn't allowed to manage paired devices.",
  devicesLoadError: 'Could not load paired devices.',
  devicesActionError: 'Could not update device trust. Try again.',
  approvalCodeInvalid: 'Approval code does not match.',
  emptyTitle: 'No paired devices',
  emptyDescription: 'Devices that scan a pairing QR code appear here.',
  waitingTitle: 'Waiting for approval',
  waitingDescription: 'Confirm this code matches on a trusted device, then approve access.',
  rejectedTitle: 'This device was not approved',
  rejectedDescription:
    'This pairing request was rejected. Ask a trusted device for a new pairing code to try again.',
  fullControlLabel: 'Full control',
  viewOnlyLabel: 'View only',
  thisDeviceBadge: 'This device',
  statePending: 'Pending approval',
  stateApproved: 'Approved',
  stateRevoked: 'Revoked',
  stateRejected: 'Rejected',
  fullControlWarning:
    'This single-use link grants full control: prompt agents, run commands, and edit files. Share it only with devices you trust.',
  viewOnlyWarning:
    'This single-use link grants view-only access to live sessions on this server. Share it only with devices you trust.'
} as const

export type DeviceTrustErrorKind =
  | 'policy-off'
  | 'not-allowed'
  | 'unavailable'
  | 'invalid-code'
  | 'network'

export interface ClassifiedDeviceTrustError {
  kind: DeviceTrustErrorKind
  message: string
  code: string | null
}

function readErrorCode(error: unknown): string | null {
  if (typeof error === 'object' && error !== null && 'code' in error) {
    const code = (error as { code?: unknown }).code
    if (typeof code === 'string' && code.length > 0) return code
  }
  return null
}

export function classifyDeviceTrustError(
  error: unknown,
  scope: 'pairing' | 'devices' | 'action'
): ClassifiedDeviceTrustError {
  const code = readErrorCode(error)
  if (code === 'REMOTE_POLICY_OFF') {
    return { kind: 'policy-off', message: DEVICE_TRUST_COPY.adminOff, code }
  }
  if (
    code === 'PAIRING_NOT_AUTHORIZED' ||
    code === 'DEVICE_MANAGEMENT_FORBIDDEN' ||
    code === 'forbidden' ||
    code === 'permission_denied'
  ) {
    return {
      kind: 'not-allowed',
      message:
        scope === 'pairing'
          ? DEVICE_TRUST_COPY.pairingNotAllowed
          : DEVICE_TRUST_COPY.devicesNotAllowed,
      code
    }
  }
  if (code === 'PAIRING_UNAVAILABLE') {
    return { kind: 'unavailable', message: DEVICE_TRUST_COPY.pairingUnavailable, code }
  }
  if (code === 'DEVICE_APPROVAL_CODE_INVALID') {
    return { kind: 'invalid-code', message: DEVICE_TRUST_COPY.approvalCodeInvalid, code }
  }
  return {
    kind: 'network',
    message:
      scope === 'pairing'
        ? DEVICE_TRUST_COPY.pairingNetworkError
        : scope === 'devices'
          ? DEVICE_TRUST_COPY.devicesLoadError
          : DEVICE_TRUST_COPY.devicesActionError,
    code
  }
}

export function formatPairingCountdown(remainingMs: number): string {
  const totalSeconds = Math.max(0, Math.ceil(remainingMs / 1000))
  const minutes = Math.floor(totalSeconds / 60)
  const seconds = totalSeconds % 60
  return `Expires in ${minutes}:${String(seconds).padStart(2, '0')}`
}

export interface UseDevicePairingOptions {
  /** Whether to mint and maintain a live pairing code (e.g. while popover is open). */
  enabled?: boolean
  /** Requested access level (`view-only` or `full-control`). */
  access: DeviceAccess
  /** Effective administrator remote-access policy. */
  remotePolicy?: RemotePolicy
  /** Injectable transport override for tests. */
  createPairing?: (access: DeviceAccess) => Promise<PairingCreateReply>
}

export interface DevicePairingState {
  status: 'idle' | 'loading' | 'ready' | 'error' | 'policy-off'
  url: string | null
  /** Secret-free origin/path displayed beneath the QR (everything before `#`). */
  displayOrigin: string | null
  expiresAt: number | null
  remainingMs: number
  regenerating: boolean
  errorKind: DeviceTrustErrorKind | null
  errorMessage: string | null
  effectiveAccess: DeviceAccess
  regenerate: () => void
}

async function defaultCreatePairing(access: DeviceAccess): Promise<PairingCreateReply> {
  const transport = getAcpTransport()
  if (typeof transport.createPairing !== 'function') {
    throw new Error('Device pairing is unavailable on this transport')
  }
  return transport.createPairing(access)
}

/**
 * Mints a short-lived single-use pairing URL through `pairing.create`, tracks
 * its expiry countdown, and automatically regenerates a fresh URL when the
 * active code expires.
 */
export function useDevicePairing({
  enabled = true,
  access,
  remotePolicy = 'unrestricted',
  createPairing
}: UseDevicePairingOptions): DevicePairingState {
  const effectiveAccess: DeviceAccess = remotePolicy === 'view-only' ? 'view-only' : access
  const [url, setUrl] = useState<string | null>(null)
  const [expiresAt, setExpiresAt] = useState<number | null>(null)
  const [remainingMs, setRemainingMs] = useState(0)
  const [loading, setLoading] = useState(false)
  const [regenerating, setRegenerating] = useState(false)
  const [errorKind, setErrorKind] = useState<DeviceTrustErrorKind | null>(null)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const [generation, setGeneration] = useState(0)

  const createFnRef = useRef(createPairing ?? defaultCreatePairing)
  createFnRef.current = createPairing ?? defaultCreatePairing
  const hasUrlRef = useRef(false)
  hasUrlRef.current = url !== null

  const regenerate = useCallback(() => {
    setGeneration((n) => n + 1)
  }, [])

  // biome-ignore lint/correctness/useExhaustiveDependencies: generation intentionally triggers mint/regeneration
  useEffect(() => {
    if (!enabled) {
      setUrl(null)
      setExpiresAt(null)
      setRemainingMs(0)
      setLoading(false)
      setRegenerating(false)
      setErrorKind(null)
      setErrorMessage(null)
      return
    }
    if (remotePolicy === 'off') {
      setUrl(null)
      setExpiresAt(null)
      setRemainingMs(0)
      setLoading(false)
      setRegenerating(false)
      setErrorKind('policy-off')
      setErrorMessage(DEVICE_TRUST_COPY.adminOff)
      return
    }

    let cancelled = false
    const isRefresh = hasUrlRef.current
    if (isRefresh) {
      setRegenerating(true)
    } else {
      setLoading(true)
    }
    setErrorKind(null)
    setErrorMessage(null)

    void createFnRef
      .current(effectiveAccess)
      .then((reply) => {
        if (cancelled) return
        setUrl(reply.url)
        setExpiresAt(reply.expiresAt)
        setRemainingMs(Math.max(0, reply.expiresAt - Date.now()))
        setLoading(false)
        setRegenerating(false)
        void logFrontendError({
          level: 'info',
          source: 'useDevicePairing',
          message: `pairing.create succeeded (access=${effectiveAccess})`
        })
      })
      .catch((error: unknown) => {
        if (cancelled) return
        const classified = classifyDeviceTrustError(error, 'pairing')
        setUrl(null)
        setExpiresAt(null)
        setRemainingMs(0)
        setLoading(false)
        setRegenerating(false)
        setErrorKind(classified.kind)
        setErrorMessage(classified.message)
        void logFrontendError({
          level: 'warn',
          source: 'useDevicePairing',
          message: `pairing.create failed (kind=${classified.kind}, code=${classified.code ?? 'none'})`
        })
      })

    return () => {
      cancelled = true
    }
  }, [enabled, effectiveAccess, remotePolicy, generation])

  useEffect(() => {
    if (!enabled || remotePolicy === 'off' || expiresAt === null || !url) return
    const tick = () => {
      const next = Math.max(0, expiresAt - Date.now())
      setRemainingMs(next)
      if (next <= 0) {
        setGeneration((n) => n + 1)
      }
    }
    const timer = window.setInterval(tick, 1000)
    return () => window.clearInterval(timer)
  }, [enabled, remotePolicy, expiresAt, url])

  const status: DevicePairingState['status'] = !enabled
    ? 'idle'
    : remotePolicy === 'off' || errorKind === 'policy-off'
      ? 'policy-off'
      : errorKind !== null
        ? 'error'
        : loading || !url
          ? 'loading'
          : 'ready'

  return {
    status,
    url,
    displayOrigin: url ? (url.split('#')[0] ?? url) : null,
    expiresAt,
    remainingMs,
    regenerating,
    errorKind,
    errorMessage,
    effectiveAccess,
    regenerate
  }
}
