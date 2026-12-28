import type { ConnectRuntime } from './app'
import { ownerHashFor } from './owner-hash'
import type { ConnectConfig, ConnectUser, HostRecord } from './types'

/** Must match `CONNECT_EVENTS` in `src-tauri/src/telemetry/catalog.rs`. */
export type ConnectEvent =
  | 'connect_signed_up'
  | 'connect_host_linked'
  | 'connect_relay_session_started'

const SEND_TIMEOUT_MS = 5_000

/** A client reconnects and probes the relay often, so an open this soon after the last one is not a new session. */
export const RELAY_SESSION_GAP_MS = 30 * 60 * 1000

type TelemetryRuntime = Pick<ConnectRuntime, 'now' | 'fetchImpl' | 'waitUntil'> & {
  config: Pick<ConnectConfig, 'ownerHashSecret' | 'telemetryEndpoint'>
}

/**
 * Posts one event to the telemetry ingest Worker in the background, keyed by
 * the account's owner hash and carrying nothing else. It never throws and no
 * response waits on it. Off unless both the endpoint and the secret are set.
 */
export function recordConnectEvent(
  rt: TelemetryRuntime,
  event: ConnectEvent,
  githubUserId: number
): void {
  const endpoint = rt.config.telemetryEndpoint
  if (!endpoint || !rt.config.ownerHashSecret) return
  const timestamp = new Date(rt.now ? rt.now() : Date.now()).toISOString()
  const send = async () => {
    const distinctId = await ownerHashFor(rt.config, githubUserId)
    const res = await (rt.fetchImpl ?? fetch)(endpoint, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        batch: [
          { event, distinct_id: distinctId, uuid: crypto.randomUUID(), timestamp, properties: {} }
        ]
      }),
      signal: AbortSignal.timeout(SEND_TIMEOUT_MS)
    })
    if (!res.ok) console.warn(`telemetry: ${event} rejected with HTTP ${res.status}`)
  }
  const work = send().catch((err: unknown) => {
    console.warn(`telemetry: ${event} not sent: ${err instanceof Error ? err.message : err}`)
  })
  rt.waitUntil?.(work)
}

/**
 * Counts an owner relay socket as `connect_relay_session_started`, unless the
 * computer was opened within the gap. The last open is stored because the
 * control plane loses its memory whenever it goes idle.
 */
export function recordRelayOpened(
  rt: TelemetryRuntime & Pick<ConnectRuntime, 'store'>,
  host: Pick<HostRecord, 'hostId' | 'githubUserId'>,
  nowMs: number
): void {
  const last = rt.store.stampRelayOpened(host.hostId, nowMs)
  if (last !== null && nowMs - last < RELAY_SESSION_GAP_MS) return
  recordConnectEvent(rt, 'connect_relay_session_started', host.githubUserId)
}

/** Signs in a GitHub account and records `connect_signed_up` the first time it appears. */
export function upsertSignedInUser(
  rt: TelemetryRuntime & Pick<ConnectRuntime, 'store'>,
  input: Parameters<ConnectRuntime['store']['upsertUser']>[0]
): ConnectUser {
  const isNew = rt.store.getUser(input.githubUserId) === null
  const user = rt.store.upsertUser(input)
  if (isNew) recordConnectEvent(rt, 'connect_signed_up', user.githubUserId)
  return user
}
