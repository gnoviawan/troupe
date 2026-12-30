import type { DevicesRequestChangesReply } from '@shared/types/generated/protocol'
import { useSyncExternalStore } from 'react'
import { logFrontendError } from '@/lib/log-api'

/**
 * THIS device's request to make changes on the computer it opened through
 * Troupe Connect. The host enrolls the owner's devices view-only at once; when
 * it lets devices make changes, the device carries a request the owner
 * approves on that computer by checking the six-digit code shown here. A
 * view-only Troupe Connect device with no open request can ask with
 * **Make changes** ({@link askToMakeChanges}).
 *
 * - `available`: view only, no open request; offer **Make changes**.
 * - `asking`: `devices.request_changes` is on its way.
 * - `requested`: view only for now; show `code` (null while it is unknown).
 * - `refused`: the host said no for now (`refusal` says why).
 * - `approved`: the request was approved; show the one-time toast, then
 *   {@link acknowledgeChangesApproved}.
 *
 * Mirrors Rune's `model::device_changes::ThisDeviceChanges`.
 */
export type DeviceChangesStatus =
  | 'none'
  | 'available'
  | 'asking'
  | 'requested'
  | 'refused'
  | 'approved'

/** Why the host refused `devices.request_changes`. */
export type ChangesRefusal =
  | 'denied'
  | 'too-soon'
  | 'host-view-only'
  | 'admin-view-only'
  | 'busy'
  | 'failed'

export interface DeviceChangesRequestState {
  status: DeviceChangesStatus
  code: string | null
  hostName: string | null
  refusal: ChangesRefusal | null
}

/** The fields of a signed `authenticate` reply this store reads. */
export interface ChangesAuthReply {
  hostId?: unknown
  device?: { id?: unknown; access?: unknown }
  host?: { id?: unknown; displayName?: unknown }
  changesRequested?: unknown
  /** An approved view-only Troupe Connect device with no open request. */
  canRequestChanges?: unknown
  approvalCode?: unknown
}

export type RequestDeviceChanges = () => Promise<DevicesRequestChangesReply>

const IDLE: DeviceChangesRequestState = {
  status: 'none',
  code: null,
  hostName: null,
  refusal: null
}

let state: DeviceChangesRequestState = IDLE
/** `{hostId}:{deviceId}` the state belongs to; a code is kept only for it. */
let stateKey: string | null = null
let requester: RequestDeviceChanges | null = null
const listeners = new Set<() => void>()

/**
 * Tabs of the same browser share one device credential, so a code one tab
 * renews replaces the host's stored hash for all of them. View-only devices
 * get no device events, so tabs tell each other here.
 */
const codeChannel: BroadcastChannel | null =
  typeof BroadcastChannel === 'function' ? new BroadcastChannel('troupe-device-changes-code') : null

function adoptSharedCode(key: unknown, code: unknown): void {
  if (typeof key !== 'string' || key !== stateKey) return
  const shared = text(code)
  if (!shared || state.status !== 'requested' || state.code === shared) return
  state = { ...state, code: shared }
  for (const listener of listeners) listener()
}

codeChannel?.addEventListener('message', (event: MessageEvent) => {
  const data = event.data as { key?: unknown; code?: unknown } | null
  adoptSharedCode(data?.key, data?.code)
})

function setState(next: DeviceChangesRequestState): void {
  if (
    next.status === state.status &&
    next.code === state.code &&
    next.hostName === state.hostName &&
    next.refusal === state.refusal
  ) {
    return
  }
  const newCode = next.status === 'requested' && next.code !== null && next.code !== state.code
  state = next
  for (const listener of listeners) listener()
  if (newCode && stateKey) codeChannel?.postMessage({ key: stateKey, code: next.code })
}

/**
 * Ask the host for the open request's code again without leaving the
 * requested state: within the reuse window the host returns the same code,
 * after it the code another tab (or the expiry) renewed.
 */
async function refreshCode(key: string | null): Promise<void> {
  const request = requester
  if (!request) return
  try {
    const reply = await request()
    if (stateKey !== key || state.status !== 'requested') return
    setState({ ...state, code: reply.approvalCode })
  } catch {
    // Keep showing the code; the next reconnect or the owner's answer settles it.
  }
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

export function getDeviceChangesRequest(): DeviceChangesRequestState {
  return state
}

export function useDeviceChangesRequest(): DeviceChangesRequestState {
  return useSyncExternalStore(subscribe, getDeviceChangesRequest, getDeviceChangesRequest)
}

/** "482913" → "482 913"; anything else is returned unchanged. */
export function formatApprovalCode(code: string): string {
  return /^\d{6}$/.test(code) ? `${code.slice(0, 3)} ${code.slice(3)}` : code
}

/** Map a `devices.request_changes` refusal code. Matches Rune's `ChangesRefusal::from_code`. */
export function changesRefusalFromCode(code: string | null): ChangesRefusal {
  switch (code) {
    case 'DEVICE_CHANGES_DENIED':
      return 'denied'
    case 'DEVICE_CHANGES_TOO_SOON':
      return 'too-soon'
    case 'DEVICE_CHANGES_HOST_VIEW_ONLY':
      return 'host-view-only'
    case 'REMOTE_POLICY_VIEW_ONLY':
      return 'admin-view-only'
    case 'PAIRING_PENDING_LIMIT':
      return 'busy'
    default:
      return 'failed'
  }
}

/** Refusals that still offer **Make changes** (asking again may work later). */
export function canAskAgain(refusal: ChangesRefusal | null): boolean {
  return refusal !== 'host-view-only' && refusal !== 'admin-view-only'
}

function errorCode(error: unknown): string | null {
  if (typeof error === 'object' && error !== null && 'code' in error) {
    const code = (error as { code?: unknown }).code
    if (typeof code === 'string' && code) return code
  }
  return null
}

function text(value: unknown): string | null {
  return typeof value === 'string' && value ? value : null
}

function keyOf(reply: ChangesAuthReply): string | null {
  const host = text(reply.host?.id) ?? text(reply.hostId)
  const device = text(reply.device?.id)
  return host && device ? `${host}:${device}` : null
}

async function ask(key: string | null, hostName: string | null): Promise<void> {
  const request = requester
  if (!request) return
  setState({ status: 'asking', code: null, hostName, refusal: null })
  try {
    const reply = await request()
    if (stateKey !== key || state.status !== 'asking') return
    void logFrontendError({
      level: 'info',
      source: 'deviceChangesRequest',
      message: 'devices.request_changes succeeded; showing the code'
    })
    setState({ status: 'requested', code: reply.approvalCode, hostName, refusal: null })
  } catch (error: unknown) {
    const code = errorCode(error)
    void logFrontendError({
      level: 'warn',
      source: 'deviceChangesRequest',
      message: `devices.request_changes refused (code=${code ?? 'none'})`
    })
    if (stateKey !== key || state.status !== 'asking') return
    setState({ status: 'refused', code: null, hostName, refusal: changesRefusalFromCode(code) })
  }
}

/**
 * Update the request from a signed `authenticate` reply. A reply that says the
 * request is open but carries no code (a later sign-in with the stored
 * credential) keeps showing the code this device holds for the same host and
 * device while it asks the host again, so a code renewed by another tab or
 * by expiry replaces it.
 */
export async function noteDeviceAuthenticated(
  reply: ChangesAuthReply,
  requestChanges?: RequestDeviceChanges
): Promise<void> {
  const access = reply.device?.access
  const hostName = text(reply.host?.displayName)
  const key = keyOf(reply)
  const sameDevice = key !== null && key === stateKey
  const previous = state
  stateKey = key
  requester = requestChanges ?? null
  if (access === 'full-control') {
    // Only the device and host the request was open on was approved;
    // switching to a host where it already has full control is not.
    if (sameDevice && (previous.status === 'requested' || previous.status === 'asking')) {
      void logFrontendError({
        level: 'info',
        source: 'deviceChangesRequest',
        message: 'request to make changes approved; this device can make changes'
      })
      setState({
        status: 'approved',
        code: null,
        hostName: hostName ?? previous.hostName,
        refusal: null
      })
    } else if (previous.status !== 'approved') {
      setState(IDLE)
    }
    return
  }
  if (access !== 'view-only') {
    setState(IDLE)
    return
  }
  if (reply.changesRequested !== true) {
    // Only a Troupe Connect device can ask; paired devices keep their flow.
    if (reply.canRequestChanges !== true) {
      setState(IDLE)
      return
    }
    if (previous.status === 'requested') {
      void logFrontendError({
        level: 'info',
        source: 'deviceChangesRequest',
        message: 'request to make changes closed; this device stays view only'
      })
    }
    // A refusal that may lift by itself stays until this device asks again.
    if (sameDevice && previous.status === 'refused' && canAskAgain(previous.refusal)) {
      setState({ ...previous, hostName: hostName ?? previous.hostName })
      return
    }
    setState({ status: 'available', code: null, hostName, refusal: null })
    return
  }
  const replyCode = text(reply.approvalCode)
  if (replyCode) {
    setState({ status: 'requested', code: replyCode, hostName, refusal: null })
    return
  }
  // The open request's code this device already shows for the same host,
  // checked again with the host in case it was renewed meanwhile.
  if (sameDevice && previous.status === 'requested' && previous.code) {
    setState({ ...previous, hostName: hostName ?? previous.hostName })
    await refreshCode(key)
    return
  }
  if (!requestChanges) {
    setState({ status: 'requested', code: null, hostName, refusal: null })
    return
  }
  await ask(key, hostName)
}

/** **Make changes**: ask the host to let THIS device make changes. */
export async function askToMakeChanges(): Promise<void> {
  if (state.status !== 'available' && !(state.status === 'refused' && canAskAgain(state.refusal))) {
    return
  }
  await ask(stateKey, state.hostName)
}

/** The approval toast was shown. */
export function acknowledgeChangesApproved(): void {
  if (state.status === 'approved') setState(IDLE)
}

/** @internal */
export function _resetDeviceChangesRequestForTesting(): void {
  state = IDLE
  stateKey = null
  requester = null
  for (const listener of listeners) listener()
}
