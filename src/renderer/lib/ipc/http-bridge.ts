/**
 * Workspace HTTP carried inside the `/ws` socket (`http.invoke`).
 *
 * A Troupe Connect relay to an end-to-end-encrypted-only host refuses
 * plaintext HTTP, and the client never sends file paths or contents in
 * plaintext to a relay that has not confirmed it forwards them. Only `/ws`
 * and `/terminal/ws` are encrypted end to end, so `fetchServerWithAuth` sends
 * those requests here instead: the host replays each one through its own HTTP
 * router with this socket's device attached and answers the route's response,
 * which becomes a `Response` so callers do not change.
 *
 * The host serves file, git, worktree, project, search, GitHub, skill and
 * connector routes. A refused route answers like the relay's own `E2EE_ONLY` refusal. A
 * streamed (NDJSON) response arrives whole, once the route finishes.
 */

import type { HttpInvokeReply } from '@shared/types/generated/protocol'
import { AcpTransportError } from '../acp-transport/types'

/** Host refusal codes of `http.invoke` (`web::router::http_bridge`). */
export const HTTP_INVOKE_CODES = {
  INVALID: 'HTTP_INVOKE_INVALID',
  ROUTE_REFUSED: 'HTTP_INVOKE_ROUTE_REFUSED',
  TOO_LARGE: 'HTTP_INVOKE_TOO_LARGE',
  TIMED_OUT: 'HTTP_INVOKE_TIMED_OUT',
  FAILED: 'HTTP_INVOKE_FAILED',
  UNAVAILABLE: 'HTTP_INVOKE_UNAVAILABLE'
} as const

/**
 * Route prefixes the host serves over the socket. Mirrors
 * `HTTP_INVOKE_ROUTE_PREFIXES` in `crates/troupe-protocol/src/ws/http_bridge.rs`;
 * the host stays the authority and refuses anything else.
 */
export const SOCKET_HTTP_ROUTE_PREFIXES = [
  '/fs/',
  '/git/',
  '/worktree/',
  '/projects',
  '/project/',
  '/search/',
  '/github/',
  '/skills',
  '/mcp-servers/call',
  '/mcp-servers/probe',
  '/mcp-servers/icons',
  '/mcp-servers/oauth/start',
  '/mcp-servers/oauth/complete',
  '/mcp-servers/oauth/status',
  '/mcp-servers/oauth/disconnect'
] as const

/** Whether `path` (path and query) is a workspace route `http.invoke` carries. */
export function isSocketHttpPath(path: string): boolean {
  const route = path.split('?')[0] ?? ''
  if (
    !route.startsWith('/') ||
    path.includes('#') ||
    route.includes('\\') ||
    route.includes('//') ||
    route.includes('%') ||
    route.split('/').some((segment) => segment === '.' || segment === '..')
  ) {
    return false
  }
  return SOCKET_HTTP_ROUTE_PREFIXES.some(
    (prefix) =>
      route.startsWith(prefix) &&
      (prefix.endsWith('/') || route.length === prefix.length || route[prefix.length] === '/')
  )
}

/** Headers the host forwards; the rest stay on this side. */
const FORWARDED_HEADERS = new Set([
  'accept',
  'content-type',
  'if-match',
  'if-none-match',
  'range',
  'x-command-id'
])

/** The socket call `http.invoke` goes through; `null` when the transport has none. */
type HostCall = (type: string, payload: Record<string, unknown>) => Promise<unknown>

async function socketCall(): Promise<HostCall | null> {
  // Imported lazily: the transport module graph reaches back to `ipc/http`.
  const { getAcpTransport } = await import('../acp-transport')
  const transport = getAcpTransport()
  if (!transport.callHostWs) return null
  return (type, payload) => transport.callHostWs?.(type, payload) ?? Promise.resolve(null)
}

function toBase64(bytes: Uint8Array): string {
  let binary = ''
  const chunk = 0x8000
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk))
  }
  return btoa(binary)
}

function fromBase64(encoded: string): Uint8Array<ArrayBuffer> {
  const binary = atob(encoded)
  const bytes = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i)
  return bytes
}

async function bodyBytes(body: RequestInit['body']): Promise<Uint8Array | null> {
  if (body === undefined || body === null) return null
  if (typeof body === 'string') return new TextEncoder().encode(body)
  if (body instanceof URLSearchParams) return new TextEncoder().encode(body.toString())
  if (body instanceof ArrayBuffer) return new Uint8Array(body)
  if (ArrayBuffer.isView(body)) return new Uint8Array(body.buffer, body.byteOffset, body.byteLength)
  if (body instanceof Blob) return new Uint8Array(await body.arrayBuffer())
  throw new TypeError('This request body cannot be sent over the encrypted connection')
}

function forwardedHeaders(init: RequestInit): Record<string, string> {
  const out: Record<string, string> = {}
  new Headers(init.headers).forEach((value, name) => {
    if (FORWARDED_HEADERS.has(name)) out[name] = value
  })
  return out
}

function jsonResponse(status: number, code: string, error: string): Response {
  return new Response(JSON.stringify({ success: false, code, error }), {
    status,
    headers: { 'content-type': 'application/json' }
  })
}

function abortError(signal: AbortSignal): unknown {
  return signal.reason ?? new DOMException('The operation was aborted.', 'AbortError')
}

function withAbort<T>(promise: Promise<T>, signal?: AbortSignal | null): Promise<T> {
  if (!signal) return promise
  if (signal.aborted) return Promise.reject(abortError(signal))
  return new Promise<T>((resolve, reject) => {
    const onAbort = () => reject(abortError(signal))
    signal.addEventListener('abort', onAbort, { once: true })
    promise.then(
      (value) => {
        signal.removeEventListener('abort', onAbort)
        resolve(value)
      },
      (error: unknown) => {
        signal.removeEventListener('abort', onAbort)
        reject(error)
      }
    )
  })
}

/** Status a host refusal answers with, so callers read it like the HTTP route. */
function refusalResponse(error: AcpTransportError, routeRefused: () => Response): Response | null {
  switch (error.code) {
    case HTTP_INVOKE_CODES.ROUTE_REFUSED:
      return routeRefused()
    case HTTP_INVOKE_CODES.TOO_LARGE:
      return jsonResponse(413, error.code, error.message)
    case HTTP_INVOKE_CODES.TIMED_OUT:
      return jsonResponse(504, error.code, error.message)
    case HTTP_INVOKE_CODES.INVALID:
      return jsonResponse(400, error.code, error.message)
    case 'DEVICE_REVOKED':
    case 'DEVICE_REJECTED':
    case 'DEVICE_PENDING':
    case 'unauthorized':
      return jsonResponse(401, error.code, error.message)
    // A host without `http.invoke`, or one that cannot serve it here.
    case 'not_implemented':
    case 'unsupported':
    case HTTP_INVOKE_CODES.UNAVAILABLE:
      return null
    default:
      return jsonResponse(502, error.code, error.message)
  }
}

/**
 * Send `path` with `init` (built without auth headers) through `http.invoke`.
 * `null` when this connection cannot carry it (not a workspace route, no
 * socket call, or a host without `http.invoke`): the caller keeps its plaintext refusal. A lost
 * socket or a timed-out reply throws a `TypeError`, as a failed `fetch` does,
 * so a ledgered command is resent under the same `X-Command-Id`. `routeRefused`
 * answers a route the host does not serve over the socket.
 */
export async function invokeOverSocket(
  path: string,
  init: RequestInit,
  signal: AbortSignal | null | undefined,
  routeRefused: () => Response
): Promise<Response | null> {
  if (!isSocketHttpPath(path)) return null
  const call = await socketCall()
  if (!call) return null
  const method = (init.method ?? 'GET').toUpperCase()
  const body = await bodyBytes(init.body)
  const payload: Record<string, unknown> = {
    method,
    path,
    headers: forwardedHeaders(init)
  }
  if (body && body.length > 0) payload.bodyB64 = toBase64(body)
  let reply: HttpInvokeReply
  try {
    reply = (await withAbort(call('http.invoke', payload), signal)) as HttpInvokeReply
  } catch (error) {
    if (signal?.aborted) throw error
    if (error instanceof AcpTransportError && error.code !== 'closed' && error.code !== 'timeout') {
      return refusalResponse(error, routeRefused)
    }
    const { logFrontendError } = await import('../log-api')
    void logFrontendError({
      level: 'warn',
      source: 'ipc.http-bridge',
      message: `http.invoke ${method} ${path.split('?')[0]} failed on the socket: ${
        error instanceof AcpTransportError ? error.code : 'transport error'
      }`
    })
    throw new TypeError('The encrypted connection to this computer dropped; try again')
  }
  if (!reply || typeof reply.status !== 'number') {
    throw new TypeError('The computer answered the encrypted request with an unreadable reply')
  }
  const nullBody = method === 'HEAD' || [101, 204, 205, 304].includes(reply.status)
  return new Response(nullBody ? null : fromBase64(reply.bodyB64 ?? ''), {
    status: reply.status,
    headers: reply.headers ?? {}
  })
}
