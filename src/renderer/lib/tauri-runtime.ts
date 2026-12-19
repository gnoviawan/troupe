import type { RemotePolicy } from '@shared/types/ipc.types'
import type { UnlistenFn } from '@tauri-apps/api/event'
import { logFrontendError } from '@/lib/log-api'
import {
  getActiveRemoteAuthHeaders,
  getActiveRemoteHttpBase,
  getActiveRemoteRoute,
  RELAY_CONNECT_AUTH_HEADER,
  subscribeActiveRemoteRoute
} from './active-remote-route'
import { isTauriContext } from './tauri-context'
import { isHostedWebClient } from './troupe-connect/hosted-mode'

type MaybeUnlisten = Promise<UnlistenFn> | UnlistenFn | null | undefined

export { isTauriContext } from './tauri-context'

/**
 * Server write-admission capability for the web client.
 *
 * Replaces the old `isLoopbackWebClient()` hostname guess (wrong for Cloudflare
 * tunnel domains): the web client asks the same-origin server via
 * `GET /health` → `{"status":"ok","allowRemoteWrites":<bool>}` whether ITS
 * write requests would pass `check_local_only`. The server answers per-request
 * (a loopback peer is admitted regardless of `--allow-remote-writes`), so the
 * advertised bool mirrors the exact admission the client's writes face.
 *
 * Desktop (`isTauriContext()`) short-circuits to `true` without fetching (local
 * writes are always admitted). Web fails closed (`false`) until the boot fetch
 * resolves; on fetch failure / non-`res.ok` / `status !== "ok"` / non-JSON it
 * stays `false` and keeps retrying without a page reload.
 *
 * A subscriber set lets the launcher re-render when the cache flips
 * `false`→`true` (the boot fetch resolves after the first render).
 */
/** `'unresolved'` is deliberately not a {@link RemotePolicy}: until `/health`
 * produces a trustworthy answer there is no confirmed administrator policy.
 * UI may fail closed while unresolved, but must not treat it as a confirmed
 * `off` decision. */
export type ServerRemotePolicy = RemotePolicy | 'unresolved'

export type ServerCapabilityState = {
  admitted: boolean
  caseInsensitivePaths: boolean
  standaloneServer: boolean
  remotePolicy: ServerRemotePolicy
  inFlight: boolean
  resolved: boolean
  /** Retry timer (cleared on success/reset). `null` when no retry is pending.
   * Tracks the `setTimeout` handle so a reset or a successful resolution can
   * clear it. */
  retryTimer: number | null
  /** Retry attempt count (the backoff is bounded; slow retries continue after it). */
  retryCount: number
}
type HealthBody = {
  status?: unknown
  allowRemoteWrites?: unknown
  caseInsensitivePaths?: unknown
  standaloneServer?: unknown
  remotePolicy?: unknown
}
function unresolvedServerCapability(): ServerCapabilityState {
  return {
    admitted: false,
    caseInsensitivePaths: true,
    standaloneServer: false,
    // No trustworthy /health answer yet. This is not a confirmed Off policy;
    // callers that fail closed must preserve user choices until resolution.
    remotePolicy: 'unresolved',
    inFlight: false,
    resolved: false,
    retryTimer: null,
    retryCount: 0
  }
}
let serverCapability: ServerCapabilityState = unresolvedServerCapability()
const serverCapabilitySubscribers = new Set<() => void>()
let capabilityProbeGeneration = 0

function notifyServerCapabilitySubscribers(): void {
  for (const sub of serverCapabilitySubscribers) sub()
}

/** Subscribe to server-capability changes; returns an unsubscribe fn. Used by
 * `useServerAdmitsRemoteWrites` (via `useSyncExternalStore`) so the launcher
 * re-renders when the boot fetch resolves. */
export function subscribeServerCapability(listener: () => void): () => void {
  serverCapabilitySubscribers.add(listener)
  return () => {
    serverCapabilitySubscribers.delete(listener)
  }
}

/** Read the current server-capability snapshot (for `useSyncExternalStore`). */
export function getServerCapabilitySnapshot(): () => ServerCapabilityState {
  return () => serverCapability
}

/** True iff writes are admitted for this client (desktop always; web per
 * server `/health`). Returns `false` until the boot fetch resolves (fail
 * closed). Direct read — prefer `useServerAdmitsRemoteWrites` in React so the
 * component re-renders on resolution. */
export function serverAdmitsRemoteWrites(): boolean {
  if (isTauriContext()) return true
  return serverCapability.admitted
}

/** True iff the host filesystem folds path case, per `/health`; `true` until
 * the probe resolves. */
export function serverPathsCaseInsensitive(): boolean {
  return serverCapability.caseInsensitivePaths
}

/** True iff the web client is connected to a standalone `troupe-server`
 * (never `true` on Tauri desktop or desktop shared-live remote). */
export function isStandaloneServer(): boolean {
  if (isTauriContext()) return false
  return serverCapability.standaloneServer
}

/** Administrator remote-access policy reported by the connected server, or
 * `'unresolved'` while no trustworthy `/health` answer has arrived. */
export function serverRemotePolicy(): ServerRemotePolicy {
  return serverCapability.remotePolicy
}

/** Retry the `/health` probe immediately, cancelling any pending backoff timer.
 * Used by user-facing retry actions so a recovery does not wait for the slow
 * interval. */
export function retryServerRemotePolicy(): void {
  if (isTauriContext() || serverCapability.inFlight) return
  clearRetryTimer()
  serverCapability = {
    ...serverCapability,
    resolved: false,
    retryTimer: null,
    retryCount: 0
  }
  primeServerCapability()
}

export function refreshServerCapability(): void {
  if (isTauriContext()) return
  ++capabilityProbeGeneration
  clearRetryTimer()
  // Every field describes the previous host; none may survive a route change.
  serverCapability = unresolvedServerCapability()
  primeServerCapability()
}

subscribeActiveRemoteRoute(() => {
  refreshServerCapability()
})

/** Prime the remote-write admission cache from `GET /health`. No-op on desktop
 * (always local → writes admitted). Idempotent while a fetch is in-flight; if
 * the last attempt failed (not resolved or resolved false), a later call retries
 * sooner than the pending timer — so a transient boot failure (network blip,
 * tunnel not yet up) recovers without a page reload. Safe to call once at
 * web-client boot. */
export function primeServerCapability(): void {
  // Desktop: writes are always local-admitted, but administrator remotePolicy
  // arrives asynchronously from `remote_server_status` — keep it `'unresolved'`
  // here so desktop remote controls fail closed until that reply arrives.
  if (isTauriContext()) {
    ++capabilityProbeGeneration
    clearRetryTimer()
    serverCapability = {
      admitted: true,
      caseInsensitivePaths: true,
      standaloneServer: false,
      remotePolicy: 'unresolved',
      inFlight: false,
      resolved: true,
      retryTimer: null,
      retryCount: 0
    }
    notifyServerCapabilitySubscribers()
    return
  }
  const remoteBase = getActiveRemoteHttpBase()
  if (!remoteBase && isHostedWebClient()) {
    ++capabilityProbeGeneration
    clearRetryTimer()
    serverCapability = {
      ...serverCapability,
      admitted: false,
      inFlight: false,
      resolved: false,
      retryTimer: null,
      retryCount: 0
    }
    notifyServerCapabilitySubscribers()
    return
  }
  // Already in-flight: don't stack a second fetch.
  if (serverCapability.inFlight) return
  // Already resolved-true: no point re-fetching (admission is static per boot).
  if (serverCapability.resolved && serverCapability.admitted) return
  // Mark in-flight (fail-closed admitted stays false until resolution) so a
  // concurrent prime call is a no-op and the launcher can render `false` now.
  serverCapability = {
    ...serverCapability,
    admitted: false,
    inFlight: true,
    resolved: false
  }
  notifyServerCapabilitySubscribers()
  const generation = ++capabilityProbeGeneration
  const baseUrl = remoteBase ?? window.location.origin
  // The Connect edge answers relayed `/health` only for the signed-in owner.
  const relayAuth =
    remoteBase && getActiveRemoteRoute()?.route.kind === 'relay'
      ? getActiveRemoteAuthHeaders()[RELAY_CONNECT_AUTH_HEADER]
      : undefined
  void fetch(`${baseUrl}/health`, {
    method: 'GET',
    ...(relayAuth ? { headers: { [RELAY_CONNECT_AUTH_HEADER]: relayAuth } } : {})
  })
    .then((res): Promise<HealthBody | null> => {
      if (generation !== capabilityProbeGeneration) return Promise.resolve(null)
      // Trust only a 2xx JSON body with status === "ok" — a misconfigured
      // gateway returning 200 with a JSON-shaped error body must not be
      // treated as admitting writes. Return null on rejection paths; the
      // next `.then` maps null → denied.
      if (!res.ok) {
        void logFrontendError({
          level: 'warn',
          source: 'tauri-runtime.primeServerCapability',
          message: `/health returned non-2xx status ${res.status}`
        })
        return Promise.resolve(null)
      }
      return res.json() as Promise<HealthBody>
    })
    .then((body) => {
      if (generation !== capabilityProbeGeneration) return
      const statusOk = body?.status === 'ok'
      const admitted = statusOk && body?.allowRemoteWrites === true
      const caseInsensitivePaths = body?.caseInsensitivePaths !== false
      const standaloneServer = statusOk && body?.standaloneServer === true
      const remotePolicy: RemotePolicy =
        body?.remotePolicy === 'off' || body?.remotePolicy === 'view-only'
          ? body.remotePolicy
          : 'unrestricted'
      if (admitted) {
        clearRetryTimer()
        serverCapability = {
          admitted: true,
          caseInsensitivePaths,
          standaloneServer,
          remotePolicy,
          inFlight: false,
          resolved: true,
          retryTimer: null,
          retryCount: 0
        }
      } else if (statusOk && body?.allowRemoteWrites === false) {
        // Valid `allowRemoteWrites:false` — a valid policy result, NOT a
        // failure. Stay fail-closed; no retry (policy is static per boot).
        clearRetryTimer()
        serverCapability = {
          admitted: false,
          caseInsensitivePaths,
          standaloneServer,
          remotePolicy,
          inFlight: false,
          resolved: true,
          retryTimer: null,
          retryCount: 0
        }
      } else {
        // Invalid payload (status !== "ok", or allowRemoteWrites missing/
        // wrong type) — log it; this is a failure, not a valid denial.
        void logFrontendError({
          level: 'warn',
          source: 'tauri-runtime.primeServerCapability',
          message: `/health returned invalid payload: status=${String(body?.status)} allowRemoteWrites=${String(body?.allowRemoteWrites)}`
        })
        markServerCapabilityProbeFailed()
      }
      notifyServerCapabilitySubscribers()
    })
    .catch((err) => {
      if (generation !== capabilityProbeGeneration) return
      // Network/parse failure: stay fail-closed and schedule the next retry
      // so a transient boot failure (network blip, tunnel not yet up) recovers
      // without a page reload.
      void logFrontendError({
        level: 'warn',
        source: 'tauri-runtime.primeServerCapability',
        message: `/health fetch failed: ${err instanceof Error ? err.message : String(err)}`
      })
      markServerCapabilityProbeFailed()
      notifyServerCapabilitySubscribers()
    })
}

/** Maximum bounded-backoff retries before switching to the slow interval. */
const MAX_RETRY_ATTEMPTS = 5
/** Fixed delay for retries after the bounded backoff is exhausted. */
const SLOW_RETRY_DELAY_MS = 30000

/** Clear any pending retry timer. */
function clearRetryTimer(): void {
  clearTimeout(serverCapability.retryTimer ?? undefined)
}

function markServerCapabilityProbeFailed(): void {
  clearRetryTimer()
  const nextCount = serverCapability.retryCount + 1
  serverCapability = {
    admitted: false,
    caseInsensitivePaths: true,
    standaloneServer: false,
    remotePolicy: 'unresolved',
    inFlight: false,
    resolved: false,
    retryTimer: scheduleRetry(nextCount),
    retryCount: nextCount
  }
}

/** Schedule the next retry. Exponential backoff: 2s, 4s, 8s, 16s, 32s; after
 * those automatic retries are exhausted, keep probing every 30s rather than
 * leaving the controls disabled until reload. */
function scheduleRetry(count: number): number {
  const delayMs =
    count > MAX_RETRY_ATTEMPTS ? SLOW_RETRY_DELAY_MS : Math.min(2000 * 2 ** (count - 1), 32000)
  const timer = setTimeout(() => {
    if (serverCapability.retryTimer === timer) {
      serverCapability = { ...serverCapability, retryTimer: null }
    }
    primeServerCapability()
  }, delayMs)
  return timer
}

export function __resetServerCapabilityCache(): void {
  ++capabilityProbeGeneration
  clearRetryTimer()
  serverCapability = {
    admitted: false,
    caseInsensitivePaths: true,
    standaloneServer: false,
    remotePolicy: 'unresolved',
    inFlight: false,
    resolved: false,
    retryTimer: null,
    retryCount: 0
  }
  serverCapabilitySubscribers.clear()
}

export function cleanupTauriListener(unlisten: MaybeUnlisten): void {
  if (!unlisten) return

  if (typeof unlisten === 'function') {
    unlisten()
    return
  }

  if (typeof unlisten.then === 'function') {
    void unlisten
      .then((dispose) => {
        dispose()
      })
      .catch(() => {
        // Ignore teardown failures in test/browser contexts.
      })
  }
}
