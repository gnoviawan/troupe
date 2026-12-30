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

/** The client address the edge saw (`CF-Connecting-IP` on Cloudflare), as a rate-limit key. */
export function relayClientAddress(request: Request): string {
  return relayAddressKey(request.headers.get('CF-Connecting-IP'))
}

/**
 * The per-address rate-limit key for a client address. IPv4 is used as is. An
 * IPv6 address is grouped by its /64: one subscriber usually holds a whole /64,
 * so keying on the full address would hand a single client 2^64 budgets
 * (#2844 review). IPv4-mapped IPv6 (`::ffff:a.b.c.d`) keys as the IPv4.
 */
export function relayAddressKey(raw: string | null | undefined): string {
  const address = raw?.trim()
  if (!address) return 'unknown'
  if (!address.includes(':')) return address
  const hextets = expandIpv6(address)
  if (!hextets) return address
  if (hextets.slice(0, 5).every((h) => h === 0) && hextets[5] === 0xffff) {
    const [hi, lo] = [hextets[6] ?? 0, hextets[7] ?? 0]
    return `${hi >> 8}.${hi & 0xff}.${lo >> 8}.${lo & 0xff}`
  }
  return `${hextets
    .slice(0, 4)
    .map((h) => h.toString(16))
    .join(':')}::/64`
}

/** The eight 16-bit groups of an IPv6 address, or `null` when it does not parse. */
function expandIpv6(raw: string): number[] | null {
  let address = raw.replace(/^\[|\]$/g, '')
  const zone = address.indexOf('%')
  if (zone >= 0) address = address.slice(0, zone)
  const tail: number[] = []
  const dotted = address.match(/^(.*:)(\d{1,3}(?:\.\d{1,3}){3})$/)
  if (dotted) {
    const octets = (dotted[2] ?? '').split('.').map(Number)
    if (octets.some((o) => o > 255)) return null
    const [a = 0, b = 0, c = 0, d = 0] = octets
    tail.push((a << 8) | b, (c << 8) | d)
    address = `${dotted[1]}`
    if (address.endsWith(':') && !address.endsWith('::')) address = address.slice(0, -1)
  }
  const halves = address.split('::')
  if (halves.length > 2) return null
  const parse = (part: string): number[] | null => {
    if (part === '') return []
    const groups = part.split(':')
    if (groups.some((g) => !/^[0-9a-fA-F]{1,4}$/.test(g))) return null
    return groups.map((g) => Number.parseInt(g, 16))
  }
  const head = parse(halves[0] ?? '')
  const rest = halves.length === 2 ? parse(halves[1] ?? '') : []
  if (!head || !rest) return null
  const known = head.length + rest.length + tail.length
  if (halves.length === 1) return known === 8 ? [...head, ...tail] : null
  if (known > 7) return null
  return [...head, ...new Array<number>(8 - known).fill(0), ...rest, ...tail]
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
