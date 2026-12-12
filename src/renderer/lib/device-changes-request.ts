import type { DevicesRequestChangesReply } from '@shared/types/generated/protocol'
import { useSyncExternalStore } from 'react'
import { logFrontendError } from '@/lib/log-api'

/**
 * THIS device's request to make changes on the computer it opened through
 * Troupe Connect. The host enrolls the owner's devices view-only at once; when
 * it lets devices make changes, the device carries a request the owner
 * approves on that computer by checking the six-digit code shown here.
 *
 * - `requested`: view only for now; show `code` (null while it is unknown).
 * - `approved`: the request was approved; show the one-time toast, then
 *   {@link acknowledgeChangesApproved}.
 */
export interface DeviceChangesRequestState {
  status: 'none' | 'requested' | 'approved'
  code: string | null
  hostName: string | null
}

/** The fields of a signed `authenticate` reply this store reads. */
export interface ChangesAuthReply {
  device?: { access?: unknown }
  host?: { displayName?: unknown }
  changesRequested?: unknown
  approvalCode?: unknown
}

export type RequestDeviceChanges = () => Promise<DevicesRequestChangesReply>

const IDLE: DeviceChangesRequestState = { status: 'none', code: null, hostName: null }

let state: DeviceChangesRequestState = IDLE
const listeners = new Set<() => void>()

function setState(next: DeviceChangesRequestState): void {
  if (
    next.status === state.status &&
    next.code === state.code &&
    next.hostName === state.hostName
  ) {
    return
  }
  state = next
  for (const listener of listeners) listener()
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

/**
 * Update the request from a signed `authenticate` reply. A reply that says the
 * request is open but carries no code (a later sign-in with the stored
 * credential) asks the host for a fresh code through `requestChanges`.
 */
export async function noteDeviceAuthenticated(
  reply: ChangesAuthReply,
  requestChanges?: RequestDeviceChanges
): Promise<void> {
  const access = reply.device?.access
  const hostName =
    typeof reply.host?.displayName === 'string' && reply.host.displayName
      ? reply.host.displayName
      : null
  if (access === 'full-control') {
    if (state.status === 'requested') {
      void logFrontendError({
        level: 'info',
        source: 'deviceChangesRequest',
        message: 'request to make changes approved; this device can make changes'
      })
      setState({ status: 'approved', code: null, hostName: hostName ?? state.hostName })
    } else if (state.status !== 'approved') {
      setState(IDLE)
    }
    return
  }
  if (reply.changesRequested !== true || access !== 'view-only') {
    if (state.status === 'requested') {
      void logFrontendError({
        level: 'info',
        source: 'deviceChangesRequest',
        message: 'request to make changes closed; this device stays view only'
      })
    }
    setState(IDLE)
    return
  }
  const replyCode =
    typeof reply.approvalCode === 'string' && reply.approvalCode ? reply.approvalCode : null
  if (replyCode || !requestChanges) {
    setState({ status: 'requested', code: replyCode, hostName })
    return
  }
  setState({ status: 'requested', code: null, hostName })
  try {
    const fresh = await requestChanges()
    if (state.status === 'requested') {
      setState({ status: 'requested', code: fresh.approvalCode, hostName })
    }
  } catch (error: unknown) {
    void logFrontendError({
      level: 'warn',
      source: 'deviceChangesRequest',
      message: `devices.request_changes failed: ${error instanceof Error ? error.message : String(error)}`
    })
  }
}

/** The approval toast was shown. */
export function acknowledgeChangesApproved(): void {
  if (state.status === 'approved') setState(IDLE)
}

/** @internal */
export function _resetDeviceChangesRequestForTesting(): void {
  state = IDLE
  for (const listener of listeners) listener()
}
