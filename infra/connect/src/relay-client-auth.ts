import { extractBearerValue, resolveSessionUserByToken } from './app'
import type { RelayClientOrigin } from './relay-admission'
import type { ConnectStore } from './store-core'
import { RELAY_CONNECT_AUTH_HEADER } from './types'

/**
 * How a relay client channel (`/ws`, `/terminal/ws`) shows the edge it holds a
 * Connect session, so it is admitted from the session budget that anonymous
 * pairing channels cannot exhaust (`relay-admission.ts`).
 *
 * Native clients send `X-Troupe-Connect-Authorization: Bearer tcs_…`. Browsers
 * cannot set headers on a WebSocket, so they offer two subprotocols:
 * `troupe-relay.v1` (the one the edge selects) and
 * `troupe-connect-bearer.<token>` (never echoed back). The token is checked at
 * the edge only; the host never sees it (the channel carries E2EE frames).
 */
export const RELAY_SUBPROTOCOL = 'troupe-relay.v1'
export const RELAY_BEARER_SUBPROTOCOL_PREFIX = 'troupe-connect-bearer.'

/** Set by the edge on the request it forwards to the relay room; client copies are stripped. */
export const INTERNAL_CLIENT_CLASS_HEADER = 'x-troupe-relay-client-class'
export const INTERNAL_CLIENT_ADDRESS_HEADER = 'x-troupe-relay-client-address'

function offeredSubprotocols(request: Request): string[] {
  const raw = request.headers.get('Sec-WebSocket-Protocol')
  if (!raw) return []
  return raw
    .split(',')
    .map((p) => p.trim())
    .filter((p) => p.length > 0)
}

/** The Connect session token the client presented for this relay channel, if any. */
export function relayChannelSessionToken(request: Request): string | null {
  const header = extractBearerValue(request.headers.get(RELAY_CONNECT_AUTH_HEADER))
  if (header) return header
  for (const proto of offeredSubprotocols(request)) {
    if (proto.startsWith(RELAY_BEARER_SUBPROTOCOL_PREFIX)) {
      const token = proto.slice(RELAY_BEARER_SUBPROTOCOL_PREFIX.length)
      if (token) return token
    }
  }
  return null
}

/** The subprotocol to select in the 101 response, when the client offered ours. */
export function selectedRelaySubprotocol(request: Request): string | null {
  return offeredSubprotocols(request).includes(RELAY_SUBPROTOCOL) ? RELAY_SUBPROTOCOL : null
}

/** The client address the edge saw (`CF-Connecting-IP` on Cloudflare). */
export function relayClientAddress(request: Request): string {
  return request.headers.get('CF-Connecting-IP')?.trim() || 'unknown'
}

/** Whether `token` is a live Connect session of the account that owns `hostId`. */
export async function authorizeRelayChannelSession(input: {
  store: ConnectStore
  hostId: string
  token: string | null
  nowMs: number
}): Promise<boolean> {
  if (!input.token) return false
  const host = input.store.getHost(input.hostId)
  if (!host) return false
  const user = await resolveSessionUserByToken({ store: input.store }, input.token, input.nowMs)
  return user !== null && user.githubUserId === host.githubUserId
}

/** Strip client-supplied copies of the internal headers, then set the edge's verdict. */
export function stampRelayClientOrigin(headers: Headers, origin: RelayClientOrigin): void {
  headers.set(INTERNAL_CLIENT_CLASS_HEADER, origin.clientClass)
  headers.set(INTERNAL_CLIENT_ADDRESS_HEADER, origin.address ?? 'unknown')
  headers.delete(RELAY_CONNECT_AUTH_HEADER)
}

/** Read the origin the edge stamped; anything unexpected is anonymous. */
export function readRelayClientOrigin(headers: Headers): RelayClientOrigin {
  const clientClass =
    headers.get(INTERNAL_CLIENT_CLASS_HEADER) === 'session' ? 'session' : 'anonymous'
  const address = headers.get(INTERNAL_CLIENT_ADDRESS_HEADER)?.trim() || 'unknown'
  return { clientClass, address }
}
