/**
 * Host-offline detection shared by the three web sockets (`/ws`,
 * `/terminal/ws`, persistence).
 *
 * A host that stops on purpose closes every socket with `Close(1001)`. That
 * is not a network fault: the host will not answer until someone starts it
 * again, so a backoff reconnect loop only burns battery and fills the log.
 * The client enters a `host-offline` state instead, asks `GET /health` at a
 * slow cadence (and on a user retry, a wake or a network-online signal), and
 * reconnects once the host answers.
 */

import {
  canUseDeviceSession,
  getCachedDeviceSession,
  hasStoredDeviceCredential
} from '../device-session'
import { E2EE_ONLY_CODE, serverBase } from '../ipc/http'
import { authHeader } from '../web-auth-token'

/** WebSocket close code the host sends when it stops (`CLOSE_GOING_AWAY`). */
export const HOST_GOING_AWAY_CLOSE_CODE = 1001

/** Cadence of the slow health probe while the host is offline. */
export const HOST_OFFLINE_PROBE_INTERVAL_MS = 15_000

/**
 * Cadence of the fast health probe during the first
 * `INITIAL_UNREACHABLE_BUDGET_MS` of an outage — a routine restart (SIGTERM →
 * `Close(1001)`, or a refused connect while the service restarts) typically
 * finishes inside that window, and the client must catch it the moment
 * `/health` answers instead of waiting out a slow probe or the growing
 * socket backoff.
 */
export const HOST_OFFLINE_FAST_PROBE_INTERVAL_MS = 1_500

/** Budget of one health request. */
export const HOST_OFFLINE_PROBE_TIMEOUT_MS = 5_000

/**
 * Ask the host `GET /health`. True when it answers with a 2xx status. `extraHeaders`
 * carries a relay route's Connect edge credential, which the edge needs before it
 * forwards anything to the host.
 *
 * Also true for the Connect edge's `403 E2EE_ONLY`: an E2EE-only host never gets
 * plaintext HTTP forwarded, so `/health` cannot tell whether it is up. That answer
 * is inconclusive, and only the (end-to-end encrypted) socket race can find out.
 */
export async function probeHostHealth(
  baseUrl?: string | null,
  extraHeaders?: Record<string, string>
): Promise<boolean> {
  if (typeof fetch !== 'function') return false
  const origin = baseUrl ?? serverBase()
  if (!origin) return false
  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), HOST_OFFLINE_PROBE_TIMEOUT_MS)
  try {
    let headers: Record<string, string> | undefined
    if (canUseDeviceSession() && (await hasStoredDeviceCredential())) {
      const cached = getCachedDeviceSession(undefined, origin)
      headers = cached ? { Authorization: `Bearer ${cached}` } : undefined
    } else {
      headers = authHeader(origin)
    }
    if (extraHeaders && Object.keys(extraHeaders).length > 0) {
      headers = { ...headers, ...extraHeaders }
    }
    const res = await fetch(`${origin}/health`, {
      method: 'GET',
      ...(headers ? { headers } : {}),
      cache: 'no-store',
      signal: controller.signal
    })
    if (res.ok) return true
    return res.status === 403 && (await responseCode(res)) === E2EE_ONLY_CODE
  } catch {
    return false
  } finally {
    clearTimeout(timer)
  }
}

async function responseCode(res: Response): Promise<string | null> {
  try {
    const body = (await res.json()) as { code?: unknown } | null
    return typeof body?.code === 'string' ? body.code : null
  } catch {
    return null
  }
}

/**
 * Slow health probe for one socket. `start` arms it, `probeNow` asks at once
 * (user retry, wake, online), `stop` disarms it. When the host answers the
 * monitor stops itself and calls `onOnline` once.
 */
export class HostOfflineMonitor {
  private timer: ReturnType<typeof setTimeout> | null = null
  private running = false
  private inFlight = false
  /** Bumped by `stop` so an answer that arrives after a stop is ignored. */
  private generation = 0

  constructor(
    private readonly onOnline: () => void,
    private readonly intervalMs: number | (() => number) = HOST_OFFLINE_PROBE_INTERVAL_MS,
    private readonly probeHealth: () => Promise<boolean> = () => probeHostHealth()
  ) {}

  get active(): boolean {
    return this.running
  }

  start(): void {
    if (this.running) return
    this.running = true
    this.schedule()
  }

  stop(): void {
    this.running = false
    this.generation += 1
    this.inFlight = false
    if (this.timer) {
      clearTimeout(this.timer)
      this.timer = null
    }
  }

  probeNow(): void {
    if (!this.running) return
    if (this.timer) {
      clearTimeout(this.timer)
      this.timer = null
    }
    void this.probe()
  }

  private schedule(): void {
    if (!this.running || this.timer) return
    const interval = typeof this.intervalMs === 'function' ? this.intervalMs() : this.intervalMs
    this.timer = setTimeout(() => {
      this.timer = null
      void this.probe()
    }, interval)
  }

  private async probe(): Promise<void> {
    if (!this.running || this.inFlight) return
    this.inFlight = true
    const generation = this.generation
    let online = false
    try {
      online = await this.probeHealth()
    } catch {
      online = false
    }
    if (generation !== this.generation) return
    this.inFlight = false
    if (!this.running) return
    if (online) {
      this.stop()
      this.onOnline()
      return
    }
    this.schedule()
  }
}
