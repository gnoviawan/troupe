import type {
  DeviceAccess,
  DeviceApprovedEvent,
  DevicePairedEvent,
  DevicePublic,
  DeviceRevokedEvent,
  PairingCreateReply
} from '@shared/types/generated/protocol'
import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react'
import { type AcpTransport, getAcpTransport } from '@/lib/acp-transport'
import { logFrontendError } from '@/lib/log-api'
import type { ServerRemotePolicy } from '@/lib/tauri-runtime'
import { flagWebAuthUnauthorized, useWebAuthGate } from '@/lib/web-auth-gate'
import {
  classifyDeviceTrustError,
  DEVICE_TRUST_COPY,
  type DeviceTrustErrorKind,
  sortDevices
} from './device-trust-helpers'

export {
  type ClassifiedDeviceTrustError,
  canRestoreDevice,
  classifyDeviceTrustError,
  DEVICE_TRUST_COPY,
  type DeviceDisplayState,
  type DeviceTrustErrorKind,
  deviceDisplayState,
  formatChangeAccessAction,
  formatChangesApprovedToast,
  formatChangesCodeLabel,
  formatChangesRequestCheck,
  formatChangesRequestTitle,
  formatChangesStatusLine,
  formatDeviceAccess,
  formatDeviceLastSeen,
  formatDeviceState,
  formatPairingCountdown,
  formatSelfViewOnlyConfirmMessage,
  isCompatDevice,
  sortDevices,
  toggledDeviceAccess
} from './device-trust-helpers'

export interface UseDevicePairingOptions {
  /** Whether to mint and maintain a live pairing code (e.g. while popover is open). */
  enabled?: boolean
  /** Requested access level (`view-only` or `full-control`). */
  access: DeviceAccess
  /** Effective administrator remote-access policy (`'unresolved'` fails closed without showing admin-off). */
  remotePolicy?: ServerRemotePolicy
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
  remotePolicy = 'unresolved',
  createPairing
}: UseDevicePairingOptions): DevicePairingState {
  const effectiveAccess: DeviceAccess = remotePolicy === 'view-only' ? 'view-only' : access
  const [url, setUrl] = useState<string | null>(null)
  const [urlAccess, setUrlAccess] = useState<DeviceAccess | null>(null)
  const [expiresAt, setExpiresAt] = useState<number | null>(null)
  const [remainingMs, setRemainingMs] = useState(0)
  const [loading, setLoading] = useState(false)
  const [regenerating, setRegenerating] = useState(false)
  const [errorKind, setErrorKind] = useState<DeviceTrustErrorKind | null>(null)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const [generation, setGeneration] = useState(0)

  const createFnRef = useRef(createPairing ?? defaultCreatePairing)
  createFnRef.current = createPairing ?? defaultCreatePairing
  const urlAccessRef = useRef<DeviceAccess | null>(null)
  urlAccessRef.current = url !== null ? urlAccess : null

  const regenerate = useCallback(() => {
    setGeneration((n) => n + 1)
  }, [])

  // biome-ignore lint/correctness/useExhaustiveDependencies: generation intentionally triggers mint/regeneration
  useEffect(() => {
    if (!enabled) {
      setUrl(null)
      setUrlAccess(null)
      setExpiresAt(null)
      setRemainingMs(0)
      setLoading(false)
      setRegenerating(false)
      setErrorKind(null)
      setErrorMessage(null)
      return
    }
    if (remotePolicy === 'unresolved') {
      // Fail closed until `/health` resolves: never mint a pairing link and
      // never claim the administrator turned remote access off.
      setUrl(null)
      setUrlAccess(null)
      setExpiresAt(null)
      setRemainingMs(0)
      setLoading(true)
      setRegenerating(false)
      setErrorKind(null)
      setErrorMessage(null)
      return
    }
    if (remotePolicy === 'off') {
      setUrl(null)
      setUrlAccess(null)
      setExpiresAt(null)
      setRemainingMs(0)
      setLoading(false)
      setRegenerating(false)
      setErrorKind('policy-off')
      setErrorMessage(DEVICE_TRUST_COPY.adminOff)
      return
    }

    let cancelled = false
    const isSameAccessRefresh = urlAccessRef.current === effectiveAccess
    if (isSameAccessRefresh) {
      setRegenerating(true)
    } else {
      setUrl(null)
      setUrlAccess(null)
      setExpiresAt(null)
      setRemainingMs(0)
      setLoading(true)
      setRegenerating(false)
    }
    setErrorKind(null)
    setErrorMessage(null)

    void createFnRef
      .current(effectiveAccess)
      .then((reply) => {
        if (cancelled) return
        setUrl(reply.url)
        setUrlAccess(effectiveAccess)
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
        setUrlAccess(null)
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
    if (
      !enabled ||
      remotePolicy === 'off' ||
      remotePolicy === 'unresolved' ||
      expiresAt === null ||
      !url
    ) {
      return
    }
    const tick = () => {
      const next = Math.max(0, expiresAt - Date.now())
      setRemainingMs(next)
      if (next <= 0) {
        window.clearInterval(timer)
        setUrl(null)
        setUrlAccess(null)
        setExpiresAt(null)
        setGeneration((n) => n + 1)
      }
    }
    const timer = window.setInterval(tick, 1000)
    return () => window.clearInterval(timer)
  }, [enabled, remotePolicy, expiresAt, url])

  const activeUrl = url && urlAccess === effectiveAccess ? url : null
  const status: DevicePairingState['status'] = !enabled
    ? 'idle'
    : remotePolicy === 'unresolved'
      ? 'loading'
      : remotePolicy === 'off' || errorKind === 'policy-off'
        ? 'policy-off'
        : errorKind !== null
          ? 'error'
          : loading || !activeUrl
            ? 'loading'
            : 'ready'

  return {
    status,
    url: activeUrl,
    displayOrigin: activeUrl ? (activeUrl.split('#')[0] ?? activeUrl) : null,
    expiresAt: activeUrl ? expiresAt : null,
    remainingMs: activeUrl ? remainingMs : 0,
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

  const offEnrolled = transport.onEvent('device.enrolled', bumpDeviceEventVersion)

  const entry = {
    count: 1,
    cleanup: () => {
      offPaired()
      offApproved()
      offRevoked()
      offEnrolled()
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
 * `device.revoked`, `device.enrolled`) so pending approval codes are captured even before the user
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

/** What a device may do once allowed in: full control, or view only. */
export type AllowAccess = 'full' | 'view'

export interface UseDeviceListOptions {
  enabled?: boolean
  remotePolicy?: ServerRemotePolicy
  /** Injectable transport override for tests. */
  transport?: Partial<AcpTransport>
}

export interface DeviceListState {
  devices: DevicePublic[]
  loading: boolean
  refreshing: boolean
  errorKind: DeviceTrustErrorKind | null
  errorMessage: string | null
  busyDeviceIds: ReadonlySet<string>
  actionError: { deviceId: string; message: string } | null
  currentDeviceId: string | null
  currentDeviceAccess: DeviceAccess | null
  pendingApprovalCodes: Record<string, string>
  refresh: () => Promise<void>
  clearActionError: (deviceId?: string) => void
  approve: (deviceId: string, approvalCode: string, access: DeviceAccess) => Promise<boolean>
  reject: (deviceId: string) => Promise<boolean>
  revoke: (deviceId: string) => Promise<boolean>
  /** Undo a removal; the device comes back view-only. */
  restore: (deviceId: string) => Promise<boolean>
  /** Delete a removed or rejected device's record. */
  forget: (deviceId: string) => Promise<boolean>
  /** Change an approved device's access. Full control is refused under a view-only policy. */
  setAccess: (deviceId: string, access: DeviceAccess) => Promise<boolean>
  /**
   * Let a pending device in with one choice: approve it as View only, then
   * raise it to full control when `access` is `'full'`. When that second step
   * fails the device stays approved as View only and `actionError` says why.
   * The code checked is the live `device.paired` one, else `code`: the six
   * digits the device shows, typed here. Resolves `true` once the host
   * approved the device, even when raising it failed.
   */
  allowDevice: (deviceId: string, access: AllowAccess, code?: string) => Promise<boolean>
}

export function useDeviceList({
  enabled = true,
  remotePolicy = 'unresolved',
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
  const [busyDeviceIds, setBusyDeviceIds] = useState<ReadonlySet<string>>(() => new Set())
  const [actionError, setActionError] = useState<{ deviceId: string; message: string } | null>(null)
  const hasLoadedRef = useRef(false)
  const loadSeqRef = useRef(0)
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
    if (remotePolicy === 'unresolved') {
      loadSeqRef.current += 1
      if (!mountedRef.current) return
      setRawDevices([])
      setLoading(true)
      setRefreshing(false)
      setErrorKind(null)
      setErrorMessage(null)
      return
    }
    if (remotePolicy === 'off') {
      loadSeqRef.current += 1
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

    const seq = ++loadSeqRef.current
    if (hasLoadedRef.current) {
      setRefreshing(true)
    } else {
      setLoading(true)
    }
    try {
      const list = await transport.listDevices()
      if (!mountedRef.current || seq !== loadSeqRef.current) return
      hasLoadedRef.current = true
      setRawDevices(Array.isArray(list) ? list : [])
      setErrorKind(null)
      setErrorMessage(null)
    } catch (error: unknown) {
      if (!mountedRef.current || seq !== loadSeqRef.current) return
      const classified = classifyDeviceTrustError(error, 'devices')
      setErrorKind(classified.kind)
      setErrorMessage(classified.message)
      void logFrontendError({
        level: 'warn',
        source: 'useDeviceList',
        message: `devices.list failed (kind=${classified.kind}, code=${classified.code ?? 'none'})`
      })
    } finally {
      if (mountedRef.current && seq === loadSeqRef.current) {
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
    if (
      !enabled ||
      remotePolicy === 'off' ||
      remotePolicy === 'unresolved' ||
      typeof window === 'undefined'
    ) {
      return
    }
    const onFocus = () => {
      void load()
    }
    window.addEventListener('focus', onFocus)
    return () => window.removeEventListener('focus', onFocus)
  }, [enabled, remotePolicy, load])

  const clearActionError = useCallback((deviceId?: string) => {
    setActionError((current) => {
      if (!current) return null
      if (deviceId && current.deviceId !== deviceId) return current
      return null
    })
  }, [])

  const runAction = useCallback(
    async (
      deviceId: string,
      actionName: string,
      logDetail: string,
      execute: () => Promise<unknown>
    ): Promise<boolean> => {
      setBusyDeviceIds((prev) => {
        const next = new Set(prev)
        next.add(deviceId)
        return next
      })
      setActionError((current) => (current?.deviceId === deviceId ? null : current))
      try {
        await execute()
        clearPendingApprovalCode(deviceId)
        void logFrontendError({
          level: 'info',
          source: 'useDeviceList',
          message: `${actionName} succeeded${logDetail}`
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
          message: `${actionName} failed (kind=${classified.kind}, code=${classified.code ?? 'none'})`
        })
        return false
      } finally {
        if (mountedRef.current) {
          setBusyDeviceIds((prev) => {
            if (!prev.has(deviceId)) return prev
            const next = new Set(prev)
            next.delete(deviceId)
            return next
          })
        }
      }
    },
    [load]
  )

  const approve = useCallback(
    async (deviceId: string, approvalCode: string, access: DeviceAccess): Promise<boolean> => {
      if (remotePolicy === 'unresolved' || remotePolicy === 'off') return false
      const transport = getTransport()
      if (typeof transport.approveDevice !== 'function') return false
      const approveDevice = transport.approveDevice.bind(transport)
      return runAction(deviceId, 'devices.approve', ` (access=${access})`, () =>
        approveDevice(deviceId, approvalCode, access)
      )
    },
    [remotePolicy, getTransport, runAction]
  )

  const reject = useCallback(
    async (deviceId: string): Promise<boolean> => {
      if (remotePolicy === 'unresolved' || remotePolicy === 'off') return false
      const transport = getTransport()
      if (typeof transport.rejectDevice !== 'function') return false
      const rejectDevice = transport.rejectDevice.bind(transport)
      return runAction(deviceId, 'devices.reject', '', () => rejectDevice(deviceId))
    },
    [remotePolicy, getTransport, runAction]
  )

  const revoke = useCallback(
    async (deviceId: string): Promise<boolean> => {
      if (remotePolicy === 'unresolved' || remotePolicy === 'off') return false
      const transport = getTransport()
      if (typeof transport.revokeDevice !== 'function') return false
      const revokeDevice = transport.revokeDevice.bind(transport)
      return runAction(deviceId, 'devices.revoke', '', () => revokeDevice(deviceId))
    },
    [remotePolicy, getTransport, runAction]
  )

  const restore = useCallback(
    async (deviceId: string): Promise<boolean> => {
      if (remotePolicy === 'unresolved' || remotePolicy === 'off') return false
      const transport = getTransport()
      if (typeof transport.restoreDevice !== 'function') return false
      const restoreDevice = transport.restoreDevice.bind(transport)
      return runAction(deviceId, 'devices.restore', '', () => restoreDevice(deviceId))
    },
    [remotePolicy, getTransport, runAction]
  )

  const forget = useCallback(
    async (deviceId: string): Promise<boolean> => {
      if (remotePolicy === 'unresolved' || remotePolicy === 'off') return false
      const transport = getTransport()
      if (typeof transport.forgetDevice !== 'function') return false
      const forgetDevice = transport.forgetDevice.bind(transport)
      return runAction(deviceId, 'devices.forget', '', () => forgetDevice(deviceId))
    },
    [remotePolicy, getTransport, runAction]
  )

  const setAccess = useCallback(
    async (deviceId: string, access: DeviceAccess): Promise<boolean> => {
      if (remotePolicy === 'unresolved' || remotePolicy === 'off') return false
      if (access === 'full-control' && remotePolicy === 'view-only') return false
      const transport = getTransport()
      if (typeof transport.setDeviceAccess !== 'function') return false
      const setDeviceAccess = transport.setDeviceAccess.bind(transport)
      return runAction(deviceId, 'devices.set_access', ` (access=${access})`, () =>
        setDeviceAccess(deviceId, access)
      )
    },
    [remotePolicy, getTransport, runAction]
  )

  const allowDevice = useCallback(
    async (deviceId: string, access: AllowAccess, code?: string): Promise<boolean> => {
      if (remotePolicy === 'unresolved' || remotePolicy === 'off') return false
      const transport = getTransport()
      if (typeof transport.approveDevice !== 'function') return false
      const approveDevice = transport.approveDevice.bind(transport)
      const setDeviceAccess = transport.setDeviceAccess?.bind(transport)
      const live = getTrustStoreSnapshot().pendingApprovalCodes[deviceId]
      const approvalCode = (live ?? code ?? '').trim()
      let approved = false
      const ok = await runAction(deviceId, 'devices.allow', ` (access=${access})`, async () => {
        await approveDevice(deviceId, approvalCode, 'view-only')
        approved = true
        if (access === 'view') return
        if (!setDeviceAccess) throw new Error(DEVICE_TRUST_COPY.devicesActionError)
        await setDeviceAccess(deviceId, 'full-control')
      })
      if (!ok && approved) {
        clearPendingApprovalCode(deviceId)
        void logFrontendError({
          level: 'warn',
          source: 'useDeviceList',
          message: 'devices.allow left the device approved as view-only'
        })
        await load()
      }
      return approved
    },
    [remotePolicy, getTransport, runAction, load]
  )

  const resolvedTransport = getTransport()
  const currentDeviceId = resolvedTransport.getAuthenticatedDeviceId?.() ?? null
  const currentDeviceAccess = resolvedTransport.getAuthenticatedDeviceAccess?.() ?? null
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
    busyDeviceIds,
    actionError,
    currentDeviceId,
    currentDeviceAccess,
    pendingApprovalCodes: store.pendingApprovalCodes,
    refresh: load,
    clearActionError,
    approve,
    reject,
    revoke,
    restore,
    forget,
    setAccess,
    allowDevice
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
  actionError: string | null
  cancel: () => Promise<void>
  pairAgain: () => Promise<void>
}

export function useDevicePendingState({
  transport: transportOverride,
  onPairAgain
}: UseDevicePendingOptions = {}): DevicePendingState {
  const gate = useWebAuthGate()
  const [cancelling, setCancelling] = useState(false)
  const [actionError, setActionError] = useState<string | null>(null)
  const transportRef = useRef(transportOverride)
  transportRef.current = transportOverride
  const onPairAgainRef = useRef(onPairAgain)
  onPairAgainRef.current = onPairAgain

  const forgetAndHalt = useCallback(async (source: string): Promise<boolean> => {
    setCancelling(true)
    setActionError(null)
    try {
      const transport = transportRef.current ?? getAcpTransport()
      if (typeof transport.cancelPendingDevice === 'function') {
        await transport.cancelPendingDevice()
      } else {
        flagWebAuthUnauthorized(source)
      }
      void logFrontendError({
        level: 'info',
        source: 'useDevicePendingState',
        message: `pending device pairing cleared (${source}); credential forgotten`
      })
      return true
    } catch (error: unknown) {
      setActionError(DEVICE_TRUST_COPY.cancelPendingError)
      void logFrontendError({
        level: 'warn',
        source: 'useDevicePendingState',
        message: `failed to forget pending device credential (${source}): ${
          error instanceof Error ? error.message : String(error)
        }`
      })
      return false
    } finally {
      setCancelling(false)
    }
  }, [])

  const cancel = useCallback(async () => {
    await forgetAndHalt('DevicePendingCancelled')
  }, [forgetAndHalt])

  const pairAgain = useCallback(async () => {
    const ok = await forgetAndHalt('DevicePairAgain')
    if (ok) onPairAgainRef.current?.()
  }, [forgetAndHalt])

  const status: DevicePendingState['status'] =
    gate.status === 'waiting' ? 'waiting' : gate.status === 'rejected' ? 'rejected' : 'other'

  return {
    status,
    approvalCode: gate.approvalCode ?? null,
    cancelling,
    actionError,
    cancel,
    pairAgain
  }
}
