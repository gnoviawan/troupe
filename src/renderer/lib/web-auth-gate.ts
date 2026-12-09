import { clearInitialDevicePairing, getInitialDevicePairing } from './device-pairing'
/**
 * Web auth bootstrap gate (issue #854): missing or wrong token hangs the web
 * client on "Loading..." forever.
 *
 * On a token-gated `termul-server`, `GET /projects` answers 401 with
 * `{success:false, code:'UNAUTHORIZED'}` until a valid bearer token is
 * presented (the auth gate refuses gated API routes — see
 * `src-tauri/src/web/router.rs`). The projects watch (`useProjectRegistry`)
 * never delivers a state, so `isLoaded` never flips and the workspace
 * stays on its Loading screen with no way to enter a token. An installed iOS
 * PWA cannot even add `#token=` to its URL.
 *
 * This module probes a gated REST route once at web-client boot and exposes
 * the auth state for the renderer:
 * - `'ok'` — the request succeeded (already authed, or an ungated server).
 * - `'unauthorized'` — 401/UNAUTHORIZED: show the token-entry screen.
 * - `'network-error'` — server unreachable / invalid body: NOT a token
 *   problem; keep the existing loading/retry behavior (a transient blip must
 *   not strand the user on a token screen).
 *
 * The desktop (`isTauriContext()`) never probes — the Tauri transport has no
 * bearer gate.
 *
 * After the user submits a token it is stored EXACTLY the way the
 * `#token=` URL-fragment flow stores it (`web-auth-token.ts` persists to
 * localStorage + the session cache and the REST helpers pick it up via
 * `authHeader()`), then a re-probe decides whether bootstrap may continue.
 */

import type { IpcResult } from '@shared/types/ipc.types'
import { useSyncExternalStore } from 'react'
import { getJson } from './ipc/http'
import { logFrontendError } from './log-api'
import { isTauriContext } from './tauri-runtime'
import { isHostedFleetLobbyActive } from './troupe-connect/hosted-mode'
import { setWebAuthToken } from './web-auth-token'

function hasStoredConnectSession(): boolean {
  try {
    const raw = globalThis.localStorage?.getItem('troupe.connect.session.v1')
    if (!raw) return false
    const parsed = JSON.parse(raw) as { sessionToken?: unknown }
    return typeof parsed?.sessionToken === 'string' && parsed.sessionToken.length > 0
  } catch {
    return false
  }
}

export type WebAuthGateStatus =
  | 'checking'
  | 'ok'
  | 'unauthorized'
  | 'network-error'
  | 'waiting'
  | 'rejected'

interface WebAuthGateState {
  status: WebAuthGateStatus
  /** True while a user-submitted token is being verified by the server. */
  submitting: boolean
  /** Six-digit human comparison code shown while `status === 'waiting'`. */
  approvalCode: string | null
}

let gateState: WebAuthGateState = { status: 'checking', submitting: false, approvalCode: null }

const subscribers = new Set<() => void>()

function notify(): void {
  for (const sub of subscribers) sub()
}

function setState(next: Partial<WebAuthGateState>): void {
  gateState = { ...gateState, ...next }
  notify()
}

function subscribe(listener: () => void): () => void {
  subscribers.add(listener)
  return () => {
    subscribers.delete(listener)
  }
}

function snapshot(): WebAuthGateState {
  return gateState
}

/**
 * Whether an `IpcResult` failure is the web auth gate's refusal. The server
 * answers 401 with the `IpcBody` failure shape (`{success:false, error:
 * 'Unauthorized', code:'UNAUTHORIZED'}`), which `parseBody` preserves on any
 * HTTP status — so the check is the structured code, not the status text.
 */
export function isUnauthorizedResult(result: IpcResult<unknown>): boolean {
  return !result.success && result.code === 'UNAUTHORIZED'
}

/**
 * Issue #907 (F3): a live session's WS `authenticate` was refused
 * `unauthorized` — the token is (or became) invalid mid-session. Web-only:
 * flips the gate to `unauthorized` so the token-entry screen re-surfaces
 * (even after projects loaded) and resets the `checkWebAuthGate`
 * `probeInFlight` guard so a subsequent `submitWebAuthToken` re-probe can
 * flip the gate back to `ok`. No-op on Tauri desktop (the gate never leaves
 * `ok` there). Never throws; logs a warn boundary entry (source only —
 * never the token itself).
 */
const PENDING_APPROVAL_CODE_STORAGE_PREFIX = 'troupe.pendingApprovalCode:'

function pendingApprovalStorageKey(): string | null {
  if (typeof window === 'undefined') return null
  const origin = window.location?.origin
  return origin ? `${PENDING_APPROVAL_CODE_STORAGE_PREFIX}${origin}` : null
}

function readPersistedApprovalCode(): string | null {
  try {
    const key = pendingApprovalStorageKey()
    if (!key || typeof sessionStorage === 'undefined') return null
    const stored = sessionStorage.getItem(key)
    return stored && stored.length > 0 ? stored : null
  } catch {
    return null
  }
}

function writePersistedApprovalCode(code: string | null): void {
  try {
    const key = pendingApprovalStorageKey()
    if (!key || typeof sessionStorage === 'undefined') return
    if (code && code.length > 0) {
      sessionStorage.setItem(key, code)
    } else {
      sessionStorage.removeItem(key)
    }
  } catch {
    // Storage may be unavailable in restricted contexts; keep in-memory state.
  }
}

export function flagWebAuthUnauthorized(source: string): void {
  if (isTauriContext()) return
  void logFrontendError({
    level: 'warn',
    source: 'web-auth-gate',
    message: `web auth gate flagged unauthorized by ${source}; showing the token-entry screen`
  })
  initialPairingConsumed = true
  clearInitialDevicePairing()
  writePersistedApprovalCode(null)
  setState({ status: 'unauthorized', submitting: false, approvalCode: null })
  // `checkWebAuthGate` early-returns while the status is `ok`/`unauthorized`,
  // so no extra REST probe fires on this WS refusal path; the user's next
  // `submitWebAuthToken` performs its own probe and decides ok vs invalid.
  // Reset `probeInFlight` (and bump the probe generation) so a boot-time
  // probe that raced this flag can neither wedge the guard nor deliver its
  // stale verdict late (see the generation fence in `checkWebAuthGate`).
  probeInFlight = false
  probeGeneration += 1
}

/**
 * Probe the gated REST surface once. Idempotent-ish: a resolved `ok` or
 * `unauthorized` state is only re-probed by an explicit
 * `submitWebAuthToken` call, so concurrent boot consumers do not stack
 * fetches. Never throws.
 */
export function checkWebAuthGate(): void {
  if (isTauriContext()) {
    setState({ status: 'ok' })
    return
  }
  if (
    gateState.status === 'ok' ||
    gateState.status === 'unauthorized' ||
    gateState.status === 'waiting' ||
    gateState.status === 'rejected'
  ) {
    return
  }
  // Only allow the page-load `#pair=` shortcut on the first QR boot before any
  // device-trust verdict; a workspace remount after waiting/rejected/cancel
  // must never reset the gate back to `ok`.
  if (!initialPairingConsumed && getInitialDevicePairing()) {
    initialPairingConsumed = true
    setState({ status: 'ok' })
    return
  }
  if (hasStoredConnectSession()) {
    setState({ status: 'ok' })
    return
  }
  if (isHostedFleetLobbyActive()) {
    setState({ status: 'unauthorized' })
    return
  }
  if (probeInFlight) return
  probeInFlight = true
  const generation = ++probeGeneration
  setState({ status: 'checking' })
  void getJson<unknown>('/projects')
    .then((result) => {
      // #907: probes are generation-fenced. Anything that changed the gate
      // while this request was in flight (flagWebAuthUnauthorized on a WS
      // refusal, or the user's own submitWebAuthToken after re-entering a
      // token) bumps the generation — a stale probe must never overwrite
      // the newer verdict in EITHER direction: not `ok` over `unauthorized`
      // (token rotated after the request was sent) and not `unauthorized`
      // over `ok` (the user submitted a valid token while the old-token
      // probe was still resolving).
      if (generation !== probeGeneration) return
      if (result.success) {
        setState({ status: 'ok' })
      } else if (isUnauthorizedResult(result)) {
        // the token-entry screen appears. NEVER log the token.
        void logFrontendError({
          level: 'info',
          message: 'web auth gate refused the boot probe; showing the token-entry screen',
          source: 'web-auth-gate'
        })
        setState({ status: 'unauthorized' })
      } else {
        // getJson maps transport failures (fetch throw, invalid body) to
        // NETWORK_ERROR results — a network blip is NOT a token problem:
        // keep the loading/retry behavior, never the token-entry screen.
        void logFrontendError({
          level: 'info',
          message: `web auth gate boot probe failed (code ${result.code}); keeping the loading state`,
          source: 'web-auth-gate'
        })
        setState({ status: 'network-error' })
      }
    })
    .catch(() => {
      // A synchronous throw from the helper (never expected) is a transport
      // boundary only. Same generation fence: a flagged `unauthorized` must
      // not be downgraded to `network-error` by a late throw.
      if (generation === probeGeneration) setState({ status: 'network-error' })
    })
    .finally(() => {
      if (generation === probeGeneration) probeInFlight = false
    })
}

let probeInFlight = false
let probeGeneration = 0
let initialPairingConsumed = false

/**
 * Store a user-entered token (same persistence as the `#token=` fragment
 * flow) and verify it against the gated REST surface.
 *
 * Returns `'ok'` when the server accepted the token — bootstrap may
 * continue; `'invalid'` when it still refuses (the UI shows "invalid token");
 * `'error'` for transport problems. Never throws.
 */
export async function submitWebAuthToken(token: string): Promise<'ok' | 'invalid' | 'error'> {
  const trimmed = token.trim()
  if (!trimmed) return 'invalid'
  setWebAuthToken(trimmed)
  setState({ submitting: true })
  // #907: the user's own submission supersedes any in-flight boot probe —
  // bump the generation so its late verdict cannot overwrite this one.
  probeGeneration += 1
  probeInFlight = false
  try {
    const result = await getJson<unknown>('/projects')
    const accepted = result.success
    // Only a genuine success opens the gate. A transport failure
    // (NETWORK_ERROR) must NOT report `ok` — the WS transport's token halt
    // clears only on an actually accepted token, and the token screen must
    // stay up until one is. The pre-submit status (typically
    // `unauthorized`) is preserved on a refusal or a transport failure.
    const status: WebAuthGateStatus = accepted ? 'ok' : 'unauthorized'
    setState({ status, submitting: false })
    // Durable boundary log (AGENTS.md): the outcome of the user-submitted
    // token verification — outcome only, never the token itself.
    void logFrontendError({
      level: 'info',
      message: `web auth token submission ${accepted ? 'accepted' : 'refused'}`,
      source: 'web-auth-gate'
    })
    return accepted ? 'ok' : 'invalid'
  } catch {
    // Transport failure: keep the prior status (never `ok` — see above).
    setState({ submitting: false })
    return 'error'
  }
}

/** @internal Reset for tests. */
export function _resetWebAuthGateForTesting(): void {
  writePersistedApprovalCode(null)
  clearInitialDevicePairing()
  gateState = { status: 'checking', submitting: false, approvalCode: null }
  probeInFlight = false
  probeGeneration = 0
  initialPairingConsumed = false
}

/** Non-React state read (event handlers, tests, non-React callers). */
export function getWebAuthGateState(): WebAuthGateState {
  return gateState
}

/** React hook: the live web-auth-gate state (re-renders on change). */
export function useWebAuthGate(): WebAuthGateState {
  return useSyncExternalStore(subscribe, snapshot, snapshot)
}
/**
 * True when the web auth gate permits REST calls: `ok` (authed/ungated) or
 * `network-error` (NOT a token refusal — the caller's own retry behavior
 * applies; blocking on a network blip would strand a working session).
 * Desktop is always true (the gate resolves `ok` without probing).
 */
export function useWebAuthGateOk(): boolean {
  const gate = useWebAuthGate()
  return gate.status === 'ok' || gate.status === 'network-error'
}

export function flagDeviceWaiting(approvalCode?: string | null): void {
  const nextCode =
    approvalCode === undefined
      ? (gateState.approvalCode ?? readPersistedApprovalCode())
      : approvalCode && approvalCode.length > 0
        ? approvalCode
        : null
  if (approvalCode !== undefined) {
    writePersistedApprovalCode(nextCode)
  }
  initialPairingConsumed = true
  probeInFlight = false
  probeGeneration += 1
  setState({ status: 'waiting', submitting: false, approvalCode: nextCode })
}

/**
 * A pending device was explicitly rejected by a trusted operator. Halts
 * workspace bootstrap and surfaces the rejected screen with a Pair again
 * action instead of the generic token prompt.
 */
export function flagDeviceRejected(source = 'DeviceApproval'): void {
  if (isTauriContext()) return
  void logFrontendError({
    level: 'warn',
    source: 'web-auth-gate',
    message: `device pairing rejected by ${source}; showing the rejected screen`
  })
  initialPairingConsumed = true
  clearInitialDevicePairing()
  writePersistedApprovalCode(null)
  probeInFlight = false
  probeGeneration += 1
  setState({ status: 'rejected', submitting: false, approvalCode: null })
}

/**
 * A pending device completed a fresh credential authenticate. This is the only
 * path back from `waiting` to `ok`: approval by itself is not enough until the
 * replacement socket proves the credential.
 */
export function flagDeviceAuthenticated(): void {
  if (gateState.status !== 'waiting') return
  initialPairingConsumed = true
  clearInitialDevicePairing()
  writePersistedApprovalCode(null)
  probeInFlight = false
  probeGeneration += 1
  setState({ status: 'ok', submitting: false, approvalCode: null })
}

/**
 * Mark the web auth gate satisfied once the user signs into Troupe Connect,
 * letting the `/ws` transport enroll this browser via a DPoP-bound `connectGrant`.
 */
export function satisfyWebAuthWithConnect(): void {
  probeInFlight = false
  probeGeneration += 1
  setState({ status: 'ok', submitting: false })
}
