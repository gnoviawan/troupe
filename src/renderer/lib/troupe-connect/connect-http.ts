/**
 * Transport for Troupe Connect control-plane requests.
 *
 * Web and hosted builds call `fetch` (Connect answers CORS for them). The
 * Tauri webview's CSP does not allow the Connect origin, default or
 * self-hosted, so there every request goes through the host
 * `connect_http_request` command (#2806), the way Rune sends them from Rust.
 */

import { invokeIpc } from '@/lib/ipc/tauri'
import { isTauriContext } from '@/lib/tauri-context'

export interface ConnectHttpInit {
  method: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE'
  headers?: Record<string, string>
  body?: string
  signal?: AbortSignal
  /**
   * The caller's deadline, if it has one. The host gets a little longer so
   * the caller's `signal` decides the timeout and a late reply is dropped.
   */
  timeoutMs?: number
}

export interface ConnectHttpReply {
  status: number
  ok: boolean
  /** The body parsed as JSON, or `null` when it is empty or not JSON. */
  json: unknown
}

/** Thrown when the host could not send the request or read the reply. */
export class ConnectTransportError extends Error {
  constructor(
    message: string,
    readonly code: string
  ) {
    super(message)
    this.name = 'ConnectTransportError'
  }
}

/** Host deadline when the caller sets none (fleet, repos, grants, …). */
const DEFAULT_HOST_TIMEOUT_MS = 30_000
const HOST_TIMEOUT_GRACE_MS = 1_000

interface HostReply {
  status: number
  headers: Record<string, string>
  body: string
}

function parseJson(raw: string): unknown {
  // `Response.json()` decodes UTF-8 and drops one leading BOM; the host hands
  // back the decoded text with the BOM kept, so drop it here the same way.
  const text = raw.startsWith('\uFEFF') ? raw.slice(1) : raw
  if (!text) return null
  try {
    return JSON.parse(text)
  } catch {
    return null
  }
}

/** Reject with the signal's reason once it aborts; the late reply is ignored. */
function raceAbort<T>(promise: Promise<T>, signal: AbortSignal | undefined): Promise<T> {
  if (!signal) return promise
  signal.throwIfAborted()
  return new Promise<T>((resolve, reject) => {
    const onAbort = () => reject(signal.reason)
    signal.addEventListener('abort', onAbort, { once: true })
    promise.then(
      (value) => {
        signal.removeEventListener('abort', onAbort)
        resolve(value)
      },
      (err: unknown) => {
        signal.removeEventListener('abort', onAbort)
        reject(err)
      }
    )
  })
}

async function viaHost(
  connectUrl: string,
  path: `/v1/${string}`,
  init: ConnectHttpInit
): Promise<ConnectHttpReply> {
  const timeoutMs =
    (init.timeoutMs !== undefined
      ? Math.max(1, Math.ceil(init.timeoutMs))
      : DEFAULT_HOST_TIMEOUT_MS) + HOST_TIMEOUT_GRACE_MS
  // An already-aborted request must not reach the host, which would send it;
  // `raceAbort` covers aborts that happen while the host request runs.
  init.signal?.throwIfAborted()
  const result = await raceAbort(
    invokeIpc<HostReply>('connect_http_request', {
      request: {
        connectUrl,
        path,
        method: init.method,
        ...(init.body !== undefined ? { body: init.body } : {}),
        headers: init.headers ?? {},
        timeoutMs
      }
    }),
    init.signal
  )
  if (!result.success) {
    throw new ConnectTransportError(
      result.error || 'Troupe Connect request failed',
      result.code || 'CONNECT_HTTP_ERROR'
    )
  }
  if (!result.data) {
    throw new ConnectTransportError('Troupe Connect request failed', 'CONNECT_HTTP_ERROR')
  }
  const { status, body } = result.data
  return { status, ok: status >= 200 && status < 300, json: parseJson(body) }
}

async function viaFetch(url: string, init: ConnectHttpInit): Promise<ConnectHttpReply> {
  const res = await fetch(url, {
    method: init.method,
    headers: init.headers,
    body: init.body,
    signal: init.signal
  })
  const json = (await res.json().catch(() => null)) as unknown
  return { status: res.status, ok: res.ok, json }
}

/**
 * Send one Connect API request. `url` is the already-validated absolute URL
 * (`buildConnectApiUrl`); `connectUrl` and `path` are its parts for the host.
 */
export async function connectHttp(
  url: string,
  connectUrl: string,
  path: `/v1/${string}`,
  init: ConnectHttpInit
): Promise<ConnectHttpReply> {
  const reply = isTauriContext() ? await viaHost(connectUrl, path, init) : await viaFetch(url, init)
  // An abort while reading the body must not pass for an empty reply.
  init.signal?.throwIfAborted()
  return reply
}
