import type {
  DeviceAccess,
  DeviceApprovedEvent,
  DevicePairedEvent,
  DevicePublic,
  DeviceRevokedEvent,
  PairingCreateReply
} from '@shared/types/generated/protocol'
import type { RemotePolicy } from '@shared/types/ipc.types'
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react'
import { ADMIN_OFF_MESSAGE, ADMIN_VIEW_ONLY_MESSAGE } from '@/hooks/use-server-remote-policy'
import { type AcpTransport, getAcpTransport } from '@/lib/acp-transport'
import { logFrontendError } from '@/lib/log-api'
import { flagWebAuthUnauthorized, useWebAuthGate } from '@/lib/web-auth-gate'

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

// ---------------------------------------------------------------------------
// Live device-trust event store (pending approval codes + refresh version)
// ---------------------------------------------------------------------------

interface DeviceTrustStoreState {
  /** In-memory six-digit human comparison codes from `device.paired` events. */
  pendingApprovalCodes: Record<string, string>
  /** Monotonic counter incremented whenever a device-change event arrives. */
  eventVersion: number
}

let trustStoreState: DeviceTrustStoreState = {
  pendingApprovalCodes: {},
  eventVersion: 0
}

const trustStoreSubscribers = new Set<() => void>()

function emitTrustStore(): void {
  for (const listener of trustStoreSubscribers) listener()
}

function subscribeTrustStore(listener: () => void): () => void {
  trustStoreSubscribers.add(listener)
  return () => {
    trustStoreSubscribers.delete(listener)
  }
}

function getTrustStoreSnapshot(): DeviceTrustStoreState {
  return trustStoreState
}

export function recordPendingApprovalCode(deviceId: string, approvalCode: string): void {
  if (!deviceId || !approvalCode) return
  if (trustStoreState.pendingApprovalCodes[deviceId] === approvalCode) return
  trustStoreState = {
    ...trustStoreState,
    pendingApprovalCodes: {
      ...trustStoreState.pendingApprovalCodes,
      [deviceId]: approvalCode
    }
  }
  emitTrustStore()
}

export function clearPendingApprovalCode(deviceId: string): void {
  if (!(deviceId in trustStoreState.pendingApprovalCodes)) return
  const next = { ...trustStoreState.pendingApprovalCodes }
  delete next[deviceId]
  trustStoreState = {
    ...trustStoreState,
    pendingApprovalCodes: next
  }
  emitTrustStore()
}

function bumpDeviceEventVersion(): void {
  trustStoreState = {
    ...trustStoreState,
    eventVersion: trustStoreState.eventVersion + 1
  }
  emitTrustStore()
}

/** @internal Test helper: clear in-memory approval codes and event counters. */
export function _resetDeviceTrustStoreForTesting(): void {
  trustStoreState = { pendingApprovalCodes: {}, eventVersion: 0 }
  emitTrustStore()
}

const transportSubscriptions = new WeakMap<
  Pick<AcpTransport, 'onEvent'>,
  { count: number; cleanup: () => void }
>()

function attachDeviceTrustEvents(transport: Partial<AcpTransport>): () => void {
  if (typeof transport.onEvent !== 'function') return () => {}
  const key = transport as Pick<AcpTransport, 'onEvent'>
  const existing = transportSubscriptions.get(key)
  if (existing) {
    existing.count += 1
    return () => {
      existing.count -= 1
      if (existing.count <= 0) {
        existing.cleanup()
        transportSubscriptions.delete(key)
      }
    }
  }

  const offPaired = transport.onEvent<DevicePairedEvent>('device.paired', (payload) => {
    if (payload?.device?.id && typeof payload.approvalCode === 'string' && payload.approvalCode) {
      recordPendingApprovalCode(payload.device.id, payload.approvalCode)
    }
    bumpDeviceEventVersion()
  })
  const offApproved = transport.onEvent<DeviceApprovedEvent>('device.approved', (payload) => {
    if (payload?.deviceId) clearPendingApprovalCode(payload.deviceId)
    bumpDeviceEventVersion()
  })
  const offRevoked = transport.onEvent<DeviceRevokedEvent>('device.revoked', (payload) => {
    if (payload?.deviceId) clearPendingApprovalCode(payload.deviceId)
    bumpDeviceEventVersion()
  })

  const entry = {
    count: 1,
    cleanup: () => {
      offPaired()
      offApproved()
      offRevoked()
    }
  }
  transportSubscriptions.set(key, entry)
  return () => {
    entry.count -= 1
    if (entry.count <= 0) {
      entry.cleanup()
      transportSubscriptions.delete(key)
    }
  }
}

/**
 * Subscribe to live host device-trust events (`device.paired`, `device.approved`,
 * `device.revoked`) so pending approval codes are captured even before the user
 * opens Settings → Paired devices. Mounted in both `App.tsx` and `TauriApp.tsx`.
 */
export function useDeviceTrustEvents(transport?: Partial<AcpTransport>): void {
  useEffect(() => {
    const resolved = transport ?? getAcpTransport()
    return attachDeviceTrustEvents(resolved)
  }, [transport])
}

// ---------------------------------------------------------------------------
// Devices list hook
// ---------------------------------------------------------------------------

export type DeviceDisplayState = 'pending' | 'approved' | 'rejected' | 'revoked'

export function deviceDisplayState(device: DevicePublic): DeviceDisplayState {
  if (device.revoked) return 'revoked'
  if (device.approval === 'pending') return 'pending'
  if (device.approval === 'rejected') return 'rejected'
  return 'approved'
}

export function formatDeviceAccess(access: DeviceAccess): string {
  return access === 'full-control'
    ? DEVICE_TRUST_COPY.fullControlLabel
    : DEVICE_TRUST_COPY.viewOnlyLabel
}

export function formatDeviceState(state: DeviceDisplayState): string {
  switch (state) {
    case 'pending':
      return DEVICE_TRUST_COPY.statePending
    case 'approved':
      return DEVICE_TRUST_COPY.stateApproved
    case 'revoked':
      return DEVICE_TRUST_COPY.stateRevoked
    case 'rejected':
      return DEVICE_TRUST_COPY.stateRejected
  }
}

export function formatDeviceLastSeen(timestampMs: number, now = Date.now()): string {
  if (!Number.isFinite(timestampMs) || timestampMs <= 0) return 'Unknown'
  const diff = Math.max(0, now - timestampMs)
  if (diff < 60_000) return 'Just now'
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)}m ago`
  if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)}h ago`
  return new Date(timestampMs).toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
    year: 'numeric'
  })
}

const STATE_SORT_ORDER: Record<DeviceDisplayState, number> = {
  pending: 0,
  approved: 1,
  rejected: 2,
  revoked: 3
}

export function sortDevices(
  devices: readonly DevicePublic[],
  currentDeviceId: string | null
): DevicePublic[] {
  return [...devices].sort((a, b) => {
    const rankDiff =
      STATE_SORT_ORDER[deviceDisplayState(a)] - STATE_SORT_ORDER[deviceDisplayState(b)]
    if (rankDiff !== 0) return rankDiff
    if (currentDeviceId) {
      if (a.id === currentDeviceId && b.id !== currentDeviceId) return -1
      if (b.id === currentDeviceId && a.id !== currentDeviceId) return 1
    }
    return b.lastSeen - a.lastSeen
  })
}

export interface UseDeviceListOptions {
  enabled?: boolean
  remotePolicy?: RemotePolicy
  /** Injectable transport override for tests. */
  transport?: Partial<AcpTransport>
}

export interface DeviceListState {
  devices: DevicePublic[]
  loading: boolean
  refreshing: boolean
  errorKind: DeviceTrustErrorKind | null
  errorMessage: string | null
  busyDeviceId: string | null
  actionError: { deviceId: string; message: string } | null
  currentDeviceId: string | null
  pendingApprovalCodes: Record<string, string>
  refresh: () => Promise<void>
  approve: (deviceId: string, approvalCode: string, access: DeviceAccess) => Promise<boolean>
  reject: (deviceId: string) => Promise<boolean>
  revoke: (deviceId: string) => Promise<boolean>
}

export function useDeviceList({
  enabled = true,
  remotePolicy = 'unrestricted',
  transport: transportOverride
}: UseDeviceListOptions = {}): DeviceListState {
  const store = useSyncExternalStore(
    subscribeTrustStore,
    getTrustStoreSnapshot,
    getTrustStoreSnapshot
  )
  const [rawDevices, setRawDevices] = useState<DevicePublic[]>([])
  const [loading, setLoading] = useState(enabled && remotePolicy !== 'off')
  const [refreshing, setRefreshing] = useState(false)
  const [errorKind, setErrorKind] = useState<DeviceTrustErrorKind | null>(null)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const [busyDeviceId, setBusyDeviceId] = useState<string | null>(null)
  const [actionError, setActionError] = useState<{ deviceId: string; message: string } | null>(null)
  const hasLoadedRef = useRef(false)
  const mountedRef = useRef(true)
  const transportRef = useRef(transportOverride)
  transportRef.current = transportOverride

  const getTransport = useCallback(
    (): Partial<AcpTransport> => transportRef.current ?? getAcpTransport(),
    []
  )

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  // Subscribe to live device events even if mounted outside AppEffects (e.g. unit tests).
  useEffect(() => {
    if (!enabled) return
    return attachDeviceTrustEvents(getTransport())
  }, [enabled, getTransport])

  const load = useCallback(async () => {
    if (!enabled) return
    if (remotePolicy === 'off') {
      if (!mountedRef.current) return
      setRawDevices([])
      setLoading(false)
      setRefreshing(false)
      setErrorKind('policy-off')
      setErrorMessage(DEVICE_TRUST_COPY.adminOff)
      return
    }
    const transport = getTransport()
    if (typeof transport.listDevices !== 'function') {
      if (!mountedRef.current) return
      setLoading(false)
      setRefreshing(false)
      setErrorKind('network')
      setErrorMessage(DEVICE_TRUST_COPY.devicesLoadError)
      return
    }

    if (hasLoadedRef.current) {
      setRefreshing(true)
    } else {
      setLoading(true)
    }
    try {
      const list = await transport.listDevices()
      if (!mountedRef.current) return
      hasLoadedRef.current = true
      setRawDevices(Array.isArray(list) ? list : [])
      setErrorKind(null)
      setErrorMessage(null)
    } catch (error: unknown) {
      if (!mountedRef.current) return
      const classified = classifyDeviceTrustError(error, 'devices')
      setErrorKind(classified.kind)
      setErrorMessage(classified.message)
      void logFrontendError({
        level: 'warn',
        source: 'useDeviceList',
        message: `devices.list failed (kind=${classified.kind}, code=${classified.code ?? 'none'})`
      })
    } finally {
      if (mountedRef.current) {
        setLoading(false)
        setRefreshing(false)
      }
    }
  }, [enabled, remotePolicy, getTransport])

  // Initial load + refresh on every live device event.
  // biome-ignore lint/correctness/useExhaustiveDependencies: store.eventVersion intentionally triggers live refresh
  useEffect(() => {
    void load()
  }, [load, store.eventVersion])

  // Refresh on window focus so devices paired while the tab/window was backgrounded appear.
  useEffect(() => {
    if (!enabled || remotePolicy === 'off' || typeof window === 'undefined') return
    const onFocus = () => {
      void load()
    }
    window.addEventListener('focus', onFocus)
    return () => window.removeEventListener('focus', onFocus)
  }, [enabled, remotePolicy, load])

  const approve = useCallback(
    async (deviceId: string, approvalCode: string, access: DeviceAccess): Promise<boolean> => {
      const transport = getTransport()
      if (typeof transport.approveDevice !== 'function') return false
      setBusyDeviceId(deviceId)
      setActionError(null)
      try {
        await transport.approveDevice(deviceId, approvalCode, access)
        clearPendingApprovalCode(deviceId)
        void logFrontendError({
          level: 'info',
          source: 'useDeviceList',
          message: `devices.approve succeeded (access=${access})`
        })
        await load()
        return true
      } catch (error: unknown) {
        if (!mountedRef.current) return false
        const classified = classifyDeviceTrustError(error, 'action')
        setActionError({ deviceId, message: classified.message })
        void logFrontendError({
          level: 'warn',
          source: 'useDeviceList',
          message: `devices.approve failed (kind=${classified.kind}, code=${classified.code ?? 'none'})`
        })
        return false
      } finally {
        if (mountedRef.current) setBusyDeviceId(null)
      }
    },
    [getTransport, load]
  )

  const reject = useCallback(
    async (deviceId: string): Promise<boolean> => {
      const transport = getTransport()
      if (typeof transport.rejectDevice !== 'function') return false
      setBusyDeviceId(deviceId)
      setActionError(null)
      try {
        await transport.rejectDevice(deviceId)
        clearPendingApprovalCode(deviceId)
        void logFrontendError({
          level: 'info',
          source: 'useDeviceList',
          message: 'devices.reject succeeded'
        })
        await load()
        return true
      } catch (error: unknown) {
        if (!mountedRef.current) return false
        const classified = classifyDeviceTrustError(error, 'action')
        setActionError({ deviceId, message: classified.message })
        void logFrontendError({
          level: 'warn',
          source: 'useDeviceList',
          message: `devices.reject failed (kind=${classified.kind}, code=${classified.code ?? 'none'})`
        })
        return false
      } finally {
        if (mountedRef.current) setBusyDeviceId(null)
      }
    },
    [getTransport, load]
  )

  const revoke = useCallback(
    async (deviceId: string): Promise<boolean> => {
      const transport = getTransport()
      if (typeof transport.revokeDevice !== 'function') return false
      setBusyDeviceId(deviceId)
      setActionError(null)
      try {
        await transport.revokeDevice(deviceId)
        clearPendingApprovalCode(deviceId)
        void logFrontendError({
          level: 'info',
          source: 'useDeviceList',
          message: 'devices.revoke succeeded'
        })
        await load()
        return true
      } catch (error: unknown) {
        if (!mountedRef.current) return false
        const classified = classifyDeviceTrustError(error, 'action')
        setActionError({ deviceId, message: classified.message })
        void logFrontendError({
          level: 'warn',
          source: 'useDeviceList',
          message: `devices.revoke failed (kind=${classified.kind}, code=${classified.code ?? 'none'})`
        })
        return false
      } finally {
        if (mountedRef.current) setBusyDeviceId(null)
      }
    },
    [getTransport, load]
  )

  const currentDeviceId = getTransport().getAuthenticatedDeviceId?.() ?? null
  const devices = useMemo(
    () => sortDevices(rawDevices, currentDeviceId),
    [rawDevices, currentDeviceId]
  )

  return {
    devices,
    loading,
    refreshing,
    errorKind,
    errorMessage,
    busyDeviceId,
    actionError,
    currentDeviceId,
    pendingApprovalCodes: store.pendingApprovalCodes,
    refresh: load,
    approve,
    reject,
    revoke
  }
}

// ---------------------------------------------------------------------------
// Pending / rejected state for THIS browser
// ---------------------------------------------------------------------------

export interface UseDevicePendingOptions {
  transport?: Partial<AcpTransport>
  onPairAgain?: () => void
}

export interface DevicePendingState {
  status: 'waiting' | 'rejected' | 'other'
  approvalCode: string | null
  cancelling: boolean
  cancel: () => Promise<void>
  pairAgain: () => Promise<void>
}

export function useDevicePendingState({
  transport: transportOverride,
  onPairAgain
}: UseDevicePendingOptions = {}): DevicePendingState {
  const gate = useWebAuthGate()
  const [cancelling, setCancelling] = useState(false)
  const transportRef = useRef(transportOverride)
  transportRef.current = transportOverride
  const onPairAgainRef = useRef(onPairAgain)
  onPairAgainRef.current = onPairAgain

  const cancel = useCallback(async () => {
    setCancelling(true)
    try {
      const transport = transportRef.current ?? getAcpTransport()
      if (typeof transport.cancelPendingDevice === 'function') {
        await transport.cancelPendingDevice()
      } else {
        flagWebAuthUnauthorized('DevicePendingCancelled')
      }
      void logFrontendError({
        level: 'info',
        source: 'useDevicePendingState',
        message: 'pending device pairing cancelled; credential forgotten'
      })
    } finally {
      setCancelling(false)
    }
  }, [])

  const pairAgain = useCallback(async () => {
    const transport = transportRef.current ?? getAcpTransport()
    if (typeof transport.cancelPendingDevice === 'function') {
      await transport.cancelPendingDevice()
    } else {
      flagWebAuthUnauthorized('DevicePairAgain')
    }
    onPairAgainRef.current?.()
  }, [])

  const status: DevicePendingState['status'] =
    gate.status === 'waiting' ? 'waiting' : gate.status === 'rejected' ? 'rejected' : 'other'

  return {
    status,
    approvalCode: gate.approvalCode ?? null,
    cancelling,
    cancel,
    pairAgain
  }
}
