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
 * - `'waiting'` / `'rejected'` — device-trust approval states.
 * - `'policy-off'` — administrator policy turned remote access off.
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
import {
  _resetAuthRecoveryGenerationForTesting,
  bumpAuthRecoveryGeneration,
  getAuthRecoveryGeneration
} from './auth-recovery-generation'
import { deviceRefusalKind } from './device-auth'
import { clearInitialDevicePairing, getInitialDevicePairing } from './device-pairing'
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
  | 'policy-off'

export type DeviceTrustReason = 'revoked' | 'rejected' | 're-pair' | 'pending' | 'policy-off'

interface WebAuthGateState {
  status: WebAuthGateStatus
  /** True while a user-submitted token or policy retry is being verified by the server. */
  submitting: boolean
  /** Six-digit human comparison code shown while `status === 'waiting'`. */
  approvalCode: string | null
  /** Typed device-trust refusal reason when known. */
  reason?: DeviceTrustReason
}

let gateState: WebAuthGateState = { status: 'checking', submitting: false, approvalCode: null }

export { bumpAuthRecoveryGeneration, getAuthRecoveryGeneration }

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
  setState({ status: 'unauthorized', submitting: false, approvalCode: null, reason: undefined })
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
 * Probe the gated REST surface once. Idempotent-ish: a resolved `ok`,
 * `unauthorized`, `waiting`, `rejected`, or `policy-off` state is only
 * re-probed by an explicit `submitWebAuthToken` or `retryWebAuthGate` call, so
 * concurrent boot consumers do not stack fetches. Never throws.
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
    gateState.status === 'rejected' ||
    gateState.status === 'policy-off'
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
        setState({ status: 'ok', reason: undefined })
      } else if (result.code === 'REMOTE_POLICY_OFF') {
        flagRemotePolicyOff('web-auth-gate')
      } else if (isUnauthorizedResult(result)) {
        // the token-entry screen appears. NEVER log the token.
        void logFrontendError({
          level: 'info',
          message: 'web auth gate refused the boot probe; showing the token-entry screen',
          source: 'web-auth-gate'
        })
        setState({ status: 'unauthorized', reason: undefined })
      } else if (deviceRefusalKind(result.code) !== null) {
        flagDeviceTrustRefusal(result.code, 'web-auth-gate')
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
 * Explicit user-driven re-probe (e.g. from the "Turned off by your
 * administrator" screen) that can leave `policy-off` once the administrator
 * restores remote access. Never throws.
 */
export async function retryWebAuthGate(): Promise<
  'ok' | 'policy-off' | 'unauthorized' | 'waiting' | 'rejected' | 'error'
> {
  if (isTauriContext()) {
    setState({ status: 'ok', submitting: false, approvalCode: null, reason: undefined })
    return 'ok'
  }
  setState({ submitting: true })
  const generation = ++probeGeneration
  probeInFlight = false
  try {
    const result = await getJson<unknown>('/projects')
    if (generation !== probeGeneration && gateState.status !== 'policy-off') {
      setState({ submitting: false })
      return gateState.status === 'ok' ? 'ok' : 'error'
    }
    if (result.success) {
      bumpAuthRecoveryGeneration()
      setState({ status: 'ok', submitting: false, approvalCode: null, reason: undefined })
      return 'ok'
    }
    if (result.code === 'REMOTE_POLICY_OFF') {
      setState({
        status: 'policy-off',
        submitting: false,
        approvalCode: null,
        reason: 'policy-off'
      })
      return 'policy-off'
    }
    if (isUnauthorizedResult(result)) {
      bumpAuthRecoveryGeneration()
      setState({ status: 'unauthorized', submitting: false, approvalCode: null, reason: undefined })
      return 'unauthorized'
    }
    const kind = deviceRefusalKind(result.code)
    if (kind !== null) {
      flagDeviceTrustRefusal(result.code, 'web-auth-gate-retry')
      if (kind === 'pending') return 'waiting'
      if (kind === 'rejected') return 'rejected'
      return 'unauthorized'
    }
    setState({ submitting: false })
    return 'error'
  } catch {
    setState({ submitting: false })
    return 'error'
  }
}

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
    if (!result.success && result.code === 'REMOTE_POLICY_OFF') {
      flagRemotePolicyOff('web-auth-gate-submit')
      return 'invalid'
    }
    const accepted = result.success
    if (accepted) bumpAuthRecoveryGeneration()
    // Only a genuine success opens the gate. A transport failure
    // (NETWORK_ERROR) must NOT report `ok` — the WS transport's token halt
    // clears only on an actually accepted token, and the token screen must
    // stay up until one is. The pre-submit status (typically
    // `unauthorized`) is preserved on a refusal or a transport failure.
    const status: WebAuthGateStatus = accepted ? 'ok' : 'unauthorized'
    setState({
      status,
      submitting: false,
      approvalCode: accepted ? null : gateState.approvalCode,
      reason: accepted ? undefined : gateState.reason
    })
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
  _resetAuthRecoveryGenerationForTesting()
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
  setState({ status: 'waiting', submitting: false, approvalCode: nextCode, reason: 'pending' })
}

/**
 * A pending device was explicitly rejected by a trusted operator. Halts
 * workspace bootstrap and surfaces the rejected screen with a Pair again
 * action instead of the generic token prompt.
 */
export function flagDeviceRejected(source = 'DeviceApproval'): void {
  if (isTauriContext()) return
  const alreadyRejected = gateState.status === 'rejected'
  initialPairingConsumed = true
  clearInitialDevicePairing()
  writePersistedApprovalCode(null)
  probeInFlight = false
  probeGeneration += 1
  setState({ status: 'rejected', submitting: false, approvalCode: null, reason: 'rejected' })
  if (!alreadyRejected) {
    void logFrontendError({
      level: 'warn',
      source: 'web-auth-gate',
      message: `device pairing rejected by ${source}; showing the rejected screen`
    })
  }
}

/**
 * Administrator policy turned remote access off (`REMOTE_POLICY_OFF`). Web-only:
 * transitions the gate to `policy-off` idempotently so remote calls stop and UI
 * surfaces the "Turned off by your administrator" screen with an explicit retry.
 * Never POSTs to `/log/frontend-error`: remote endpoints are disabled by policy,
 * so remote error logging would itself answer 403 `REMOTE_POLICY_OFF` and loop.
 */
export function flagRemotePolicyOff(source: string): void {
  if (isTauriContext()) return
  if (gateState.status === 'policy-off' && !gateState.submitting) return
  initialPairingConsumed = true
  clearInitialDevicePairing()
  writePersistedApprovalCode(null)
  probeInFlight = false
  probeGeneration += 1
  setState({ status: 'policy-off', submitting: false, approvalCode: null, reason: 'policy-off' })
  console.warn(`[web-auth-gate] remote access turned off by administrator policy (${source})`)
}

/**
 * Route typed device-trust and administrator policy refusals from HTTP or WS
 * carriers to the dedicated gate state instead of generic errors. Returns true
 * when `code` matched a typed refusal.
 */
export function flagDeviceTrustRefusal(code: string, source: string): boolean {
  if (code === 'REMOTE_POLICY_OFF') {
    flagRemotePolicyOff(source)
    return true
  }
  const kind = deviceRefusalKind(code)
  if (!kind) return false
  if (kind === 'pending') {
    flagDeviceWaiting()
    return true
  }
  if (kind === 'rejected') {
    flagDeviceRejected(source)
    return true
  }
  if (isTauriContext()) return true
  const alreadySameReason = gateState.status === 'unauthorized' && gateState.reason === kind
  initialPairingConsumed = true
  clearInitialDevicePairing()
  writePersistedApprovalCode(null)
  probeInFlight = false
  probeGeneration += 1
  setState({ status: 'unauthorized', submitting: false, approvalCode: null, reason: kind })
  if (!alreadySameReason) {
    void logFrontendError({
      level: 'warn',
      source: 'web-auth-gate',
      message: `device trust refused (${code}) by ${source}; clearing session`
    })
  }
  return true
}

/**
 * A pending device completed a fresh credential authenticate. This is the only
 * path back from `waiting` to `ok`: approval by itself is not enough until the
 * replacement socket proves the credential.
 */
export function flagDeviceAuthenticated(): void {
  if (gateState.status !== 'waiting') return
  bumpAuthRecoveryGeneration()
  initialPairingConsumed = true
  clearInitialDevicePairing()
  writePersistedApprovalCode(null)
  probeInFlight = false
  probeGeneration += 1
  setState({ status: 'ok', submitting: false, approvalCode: null, reason: undefined })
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
