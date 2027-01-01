/**
 * Cloudflare Worker + SQLite Durable Objects (`ControlPlaneRoom` & `RelayHostRoom`)
 * entrypoint for `connect.usetroupe.dev` / `connect-dev.usetroupe.dev`.
 */
import {
  authorizeRelayHttpAccess,
  type ConnectRuntime,
  connectCorsHeaders,
  createConnectRuntime,
  handleConnectHttp,
  stripConnectRelayHeaders
} from './app'
import { hostRelayAuthTranscript, sha256B64Url, verifyP256Transcript } from './crypto'
import {
  authorizeRelayChannelSession,
  INTERNAL_CLIENT_ADDRESS_HEADER,
  INTERNAL_CLIENT_CLASS_HEADER,
  readRelayClientOrigin,
  relayChannelSessionToken,
  relayClientAddress,
  selectedRelaySubprotocol,
  stampRelayClientOrigin
} from './relay-client-auth'
import {
  HostRelayRoom,
  NULL_BODY_STATUSES,
  type RelayClientOrigin,
  type RelayOpen,
  RelayRoomHub,
  type RelaySocketLike
} from './relay-room'
import { ConnectStore, type SqlDriver, type SqlParam } from './store-core'
import { recordRelayOpened } from './telemetry'
import { createTunnelProvider, reapIdleTunnels } from './tunnels'
import {
  type ConnectConfig,
  DPOP_SKEW_MS,
  IDLE_TUNNEL_REAP_MS,
  RELAY_CONNECT_AUTH_HEADER
} from './types'

const INTERNAL_HOST_SPKI_HEADER = 'x-troupe-host-spki'
const INTERNAL_EXPECTED_SPKI_HEADER = 'x-troupe-expected-host-spki'

interface DoSqlCursor {
  readonly rowsWritten?: number
  toArray(): Record<string, unknown>[]
}

interface DoSqlStorage {
  exec(query: string, ...bindings: unknown[]): DoSqlCursor
}

interface DoState {
  id: { toString(): string }
  waitUntil?(work: Promise<unknown>): void
  storage: {
    sql: DoSqlStorage
    transactionSync<T>(closure: () => T): T
  }
}

/** What a relay socket must still know after its room was evicted from memory. */
type RelaySocketTag =
  | { role: 'host'; spki: string | null; opens: RelayOpen[] }
  | { role: 'client'; channelId: string; origin: RelayClientOrigin }

export interface HibernatableSocket {
  send(data: string | Uint8Array<ArrayBuffer>): void
  close(code?: number, reason?: string): void
  serializeAttachment(value: RelaySocketTag | null): void
  deserializeAttachment(): RelaySocketTag | null
}

export interface RelayDoState {
  id: { toString(): string }
  acceptWebSocket(ws: HibernatableSocket): void
  getWebSockets(): HibernatableSocket[]
}

interface DoNamespace {
  idFromName(name: string): unknown
  get(id: unknown): { fetch(request: Request): Promise<Response> }
}

export interface WorkerEnv {
  DEFAULT_MAX_HOSTS?: string
  PRO_MAX_HOSTS?: string
  TEAM_MAX_HOSTS?: string
  CONNECT_PUBLIC_URL?: string
  APP_PUBLIC_URL?: string
  ENABLE_DEV_AUTH?: string
  ISSUER_PRIVATE_KEY_PKCS8?: string
  ISSUER_PUBLIC_KEY_SPKI?: string
  TOKEN_ENCRYPTION_SECRET?: string
  GITHUB_CLIENT_ID?: string
  GITHUB_CLIENT_SECRET?: string
  GITHUB_APP_ID?: string
  GITHUB_APP_PRIVATE_KEY_PEM?: string
  BILLING_WEBHOOK_SECRET?: string
  CLOUDFLARE_API_TOKEN?: string
  CLOUDFLARE_ACCOUNT_ID?: string
  CLOUDFLARE_TUNNEL_ZONE_ID?: string
  CLOUDFLARE_TUNNEL_DOMAIN?: string
  OWNER_HASH_SECRET?: string
  TELEMETRY_ENDPOINT?: string
  CONTROL_PLANE: DoNamespace
  RELAY_ROOMS: DoNamespace
}

class CloudflareDoSqlDriver implements SqlDriver {
  constructor(private readonly storage: DoState['storage']) {}

  execScript(script: string): void {
    const statements = script
      .split(';')
      .map((s) => s.trim())
      .filter((s) => s.length > 0)
    for (const stmt of statements) {
      this.storage.sql.exec(stmt)
    }
  }

  run(sql: string, params: SqlParam[] = []): number {
    const cursor = this.storage.sql.exec(sql, ...params)
    if (typeof cursor.rowsWritten === 'number') {
      return cursor.rowsWritten
    }
    const row = this.storage.sql.exec('SELECT changes() AS c').toArray()[0]
    return Number(row?.c ?? 0)
  }

  get(sql: string, params: SqlParam[] = []): Record<string, unknown> | null {
    const rows = this.storage.sql.exec(sql, ...params).toArray()
    return rows[0] ?? null
  }

  all(sql: string, params: SqlParam[] = []): Record<string, unknown>[] {
    return this.storage.sql.exec(sql, ...params).toArray()
  }

  transaction<T>(fn: () => T): T {
    return this.storage.transactionSync(fn)
  }

  close(): void {}
}

export function buildConfigFromEnv(env: WorkerEnv, requestOrigin: string): ConnectConfig {
  return {
    connectPublicUrl: (env.CONNECT_PUBLIC_URL || requestOrigin).replace(/\/+$/, ''),
    appPublicUrl: (env.APP_PUBLIC_URL || 'https://app.usetroupe.dev').replace(/\/+$/, ''),
    defaultMaxHosts: Number(env.DEFAULT_MAX_HOSTS || '3'),
    proMaxHosts: Number(env.PRO_MAX_HOSTS || '15'),
    teamMaxHosts: Number(env.TEAM_MAX_HOSTS || '50'),
    enableDevAuth: env.ENABLE_DEV_AUTH === 'true' || env.ENABLE_DEV_AUTH === '1',
    issuerPrivateKeyPkcs8: env.ISSUER_PRIVATE_KEY_PKCS8,
    issuerPublicKeySpki: env.ISSUER_PUBLIC_KEY_SPKI,
    tokenEncryptionSecret: env.TOKEN_ENCRYPTION_SECRET,
    githubClientId: env.GITHUB_CLIENT_ID,
    githubClientSecret: env.GITHUB_CLIENT_SECRET,
    githubAppId: env.GITHUB_APP_ID,
    githubAppPrivateKeyPem: env.GITHUB_APP_PRIVATE_KEY_PEM,
    billingWebhookSecret: env.BILLING_WEBHOOK_SECRET,
    cloudflareApiToken: env.CLOUDFLARE_API_TOKEN,
    cloudflareAccountId: env.CLOUDFLARE_ACCOUNT_ID,
    cloudflareTunnelZoneId: env.CLOUDFLARE_TUNNEL_ZONE_ID,
    cloudflareTunnelDomain: env.CLOUDFLARE_TUNNEL_DOMAIN,
    ownerHashSecret: env.OWNER_HASH_SECRET,
    telemetryEndpoint: env.TELEMETRY_ENDPOINT
  }
}

export class ControlPlaneRoom {
  private readonly store: ConnectStore
  private runtimePromise: Promise<ConnectRuntime> | null = null

  constructor(
    private readonly state: DoState,
    private readonly env: WorkerEnv
  ) {
    this.store = new ConnectStore(new CloudflareDoSqlDriver(this.state.storage))
  }

  private getRuntime(requestOrigin: string): Promise<ConnectRuntime> {
    if (!this.runtimePromise) {
      const config = buildConfigFromEnv(this.env, requestOrigin)
      const tunnels = createTunnelProvider(config, {
        onOrphanedTunnel: (orphan) => {
          this.store.recordOrphanTunnel(orphan.tunnelId, orphan.dnsRecordId, Date.now())
        }
      })
      const relayHub = new RelayRoomHub()
      this.runtimePromise = createConnectRuntime({
        config,
        store: this.store,
        tunnels,
        relayHub,
        waitUntil: (work) => this.state.waitUntil?.(work),
        isHostRelayOnline: async (hostId: string, expectedPublicSpki?: string) => {
          try {
            const stub = this.env.RELAY_ROOMS.get(this.env.RELAY_ROOMS.idFromName(hostId))
            const statusUrl = new URL('https://relay.internal/__internal/status')
            if (expectedPublicSpki) {
              statusUrl.searchParams.set('spki', expectedPublicSpki)
            }
            const res = await stub.fetch(new Request(statusUrl.toString()))
            if (!res.ok) return false
            const data = (await res.json()) as { connected?: boolean }
            return Boolean(data.connected)
          } catch {
            return false
          }
        }
      })
    }
    return this.runtimePromise
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url)
    if (url.pathname.startsWith('/__internal/host-key/')) {
      const hostId = decodeURIComponent(url.pathname.slice('/__internal/host-key/'.length))
      const host = this.store.getHost(hostId)
      if (!host) return new Response('Not found', { status: 404 })
      return Response.json({ hostId: host.hostId, publicSpki: host.publicSpki })
    }

    if (request.method === 'POST' && url.pathname.startsWith('/__internal/host-touch/')) {
      const hostId = decodeURIComponent(url.pathname.slice('/__internal/host-touch/'.length))
      this.store.touchHostLastSeen(hostId, Date.now())
      return Response.json({ ok: true })
    }

    if (request.method === 'POST' && url.pathname === '/__internal/consume-relay-proof') {
      const body = (await request.json().catch(() => ({}))) as {
        hostId?: string
        replayKey?: string
        nowMs?: number
      }
      if (!body.hostId || !body.replayKey) {
        return Response.json({ ok: false }, { status: 400 })
      }
      const nowMs =
        typeof body.nowMs === 'number' && Number.isFinite(body.nowMs) ? body.nowMs : Date.now()
      if (!this.store.consumeDpopJti(body.replayKey, nowMs, DPOP_SKEW_MS * 2)) {
        return Response.json({ ok: false, code: 'REPLAYED_PROOF' }, { status: 401 })
      }
      this.store.touchHostLastSeen(body.hostId, nowMs)
      return Response.json({ ok: true })
    }

    if (request.method === 'POST' && url.pathname === '/__internal/authorize-relay-http') {
      const body = (await request.json().catch(() => ({}))) as {
        hostId?: string
        subpath?: string
        connectAuthHeader?: string | null
        authorizationHeader?: string | null
      }
      const verdict = await authorizeRelayHttpAccess({
        store: this.store,
        hostId: body.hostId ?? '',
        subpath: body.subpath ?? '/',
        connectAuthHeader: body.connectAuthHeader ?? null,
        authorizationHeader: body.authorizationHeader ?? null,
        nowMs: Date.now()
      })
      return Response.json(verdict, { status: verdict.ok ? 200 : verdict.status })
    }

    if (request.method === 'POST' && url.pathname === '/__internal/authorize-relay-channel') {
      const body = (await request.json().catch(() => ({}))) as {
        hostId?: string
        token?: string | null
      }
      const ok = await authorizeRelayChannelSession({
        store: this.store,
        hostId: body.hostId ?? '',
        token: body.token ?? null,
        nowMs: Date.now()
      })
      return Response.json({ ok })
    }

    if (request.method === 'POST' && url.pathname.startsWith('/__internal/relay-opened/')) {
      const hostId = decodeURIComponent(url.pathname.slice('/__internal/relay-opened/'.length))
      const host = this.store.getHost(hostId)
      if (host) {
        recordRelayOpened(
          {
            store: this.store,
            config: buildConfigFromEnv(this.env, url.origin),
            waitUntil: (work) => this.state.waitUntil?.(work)
          },
          host,
          Date.now()
        )
      }
      return Response.json({ ok: host !== null })
    }

    if (request.method === 'POST' && url.pathname === '/__internal/reap') {
      this.store.deleteExpiredSessions(Date.now())
      const rt = await this.getRuntime(url.origin)
      const reaped = await reapIdleTunnels(
        this.store,
        rt.tunnels,
        Date.now(),
        IDLE_TUNNEL_REAP_MS,
        rt.hostLocks
      )
      return Response.json({ ok: true, reaped })
    }

    const rt = await this.getRuntime(url.origin)
    return handleConnectHttp(rt, request)
  }
}

function echoCloseFrame(ws: HibernatableSocket, closeCode: number, reason: string): void {
  const code = closeCode === 1000 || (closeCode >= 3000 && closeCode <= 4999) ? closeCode : 1000
  try {
    ws.close(code, reason)
  } catch {
    // ignore
  }
}

/**
 * A relay socket the room can end for good. A socket the room closed stays in
 * `getWebSockets()` until its peer answers, so closing drops the tag first:
 * a room that wakes in between must not take the socket back.
 */
class TaggedSocket implements RelaySocketLike {
  constructor(private readonly ws: HibernatableSocket) {}

  send(data: string | Uint8Array<ArrayBuffer>): void {
    this.ws.send(data)
  }

  close(code?: number, reason?: string): void {
    this.ws.serializeAttachment(null)
    this.ws.close(code, reason)
  }
}

/**
 * Accepts sockets through the Hibernation API: `accept()` bills duration for as
 * long as a host stays connected, idle or not. Every field here is lost on
 * hibernation and rebuilt from the socket tags in the constructor.
 */
export class RelayHostRoom {
  private readonly inner: HostRelayRoom
  private host: { ws: HibernatableSocket; socket: TaggedSocket } | null = null

  constructor(private readonly state: RelayDoState) {
    this.inner = new HostRelayRoom(state.id.toString())
    for (const ws of state.getWebSockets()) this.restore(ws, ws.deserializeAttachment())
  }

  private restore(ws: HibernatableSocket, tag: RelaySocketTag | null): void {
    if (tag?.role === 'host') {
      this.attachHost(ws, tag.spki)
      this.inner.restoreOpens(tag.opens, Date.now())
    } else if (tag?.role === 'client') {
      this.inner.restoreClient(new TaggedSocket(ws), tag.channelId, tag.origin)
    }
  }

  private attachHost(ws: HibernatableSocket, spki: string | null): void {
    const socket = new TaggedSocket(ws)
    this.inner.attachHost(socket, spki)
    this.host = { ws, socket }
  }

  private saveHostTag(): void {
    this.host?.ws.serializeAttachment({
      role: 'host',
      spki: this.inner.getHostPublicSpki(),
      opens: this.inner.recentOpens(Date.now())
    })
  }

  webSocketMessage(ws: HibernatableSocket, message: string | ArrayBuffer): void {
    const tag = ws.deserializeAttachment()
    const data = typeof message === 'string' ? message : new Uint8Array(message)
    if (tag?.role === 'host') this.inner.onHostMessage(data)
    else if (tag?.role === 'client') this.inner.onClientMessage(tag.channelId, data)
  }

  webSocketClose(ws: HibernatableSocket, code: number, reason: string): void {
    this.detach(ws)
    echoCloseFrame(ws, code, reason)
  }

  webSocketError(ws: HibernatableSocket): void {
    this.detach(ws)
  }

  private detach(ws: HibernatableSocket): void {
    const tag = ws.deserializeAttachment()
    if (tag?.role === 'host' && this.host) this.inner.detachHost(this.host.socket)
    else if (tag?.role === 'client') this.inner.detachClient(tag.channelId)
    ws.serializeAttachment(null)
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url)
    if (url.pathname === '/__internal/status') {
      const expectedSpki = url.searchParams.get('spki') ?? undefined
      return Response.json({ connected: this.inner.isHostConnected(expectedSpki) })
    }

    if (request.method === 'POST' && url.pathname === '/__internal/disconnect') {
      this.inner.disconnectHost()
      return Response.json({ ok: true })
    }

    if (request.method === 'OPTIONS') {
      return new Response(null, { status: 204, headers: connectCorsHeaders(request) })
    }

    const upgrade = request.headers.get('Upgrade')?.toLowerCase()
    if (upgrade === 'websocket') {
      const isHost = url.pathname.endsWith('/host')
      const expectedSpki = request.headers.get(INTERNAL_EXPECTED_SPKI_HEADER)?.trim() || undefined
      if (!isHost && !this.inner.isHostConnected(expectedSpki)) {
        return new Response('Host relay tunnel offline', { status: 503 })
      }
      const origin = readRelayClientOrigin(request.headers)
      if (!isHost) {
        const admission = this.inner.clientAdmission(Date.now(), origin)
        if (admission !== 'ok') {
          console.warn(
            `relay client refused for host ${this.inner.hostId} (${origin.clientClass}): ${admission}`
          )
          return new Response('Too many relay connections to this host; try again shortly', {
            status: 429,
            headers: { 'Retry-After': '30' }
          })
        }
      }

      const WebSocketPairCtor = (
        globalThis as unknown as {
          WebSocketPair: new () => { 0: WebSocket; 1: HibernatableSocket }
        }
      ).WebSocketPair
      const pair = new WebSocketPairCtor()
      const clientSide = pair[0]
      const serverSide = pair[1]
      this.state.acceptWebSocket(serverSide)

      if (isHost) {
        this.attachHost(serverSide, request.headers.get(INTERNAL_HOST_SPKI_HEADER)?.trim() || null)
        this.saveHostTag()
      } else {
        const target = url.pathname.endsWith('/terminal/ws') ? '/terminal/ws' : '/ws'
        const channelId = this.inner.attachClient(
          new TaggedSocket(serverSide),
          target,
          expectedSpki,
          Date.now(),
          origin
        )
        if (channelId) {
          serverSide.serializeAttachment({ role: 'client', channelId, origin })
          this.saveHostTag()
        }
      }
      const subprotocol = isHost ? null : selectedRelaySubprotocol(request)
      return new Response(null, {
        status: 101,
        webSocket: clientSide,
        ...(subprotocol ? { headers: { 'Sec-WebSocket-Protocol': subprotocol } } : {})
      } as unknown as ResponseInit)
    }

    const expectedSpki = request.headers.get(INTERNAL_EXPECTED_SPKI_HEADER)?.trim() || undefined
    const cleanHeaders = new Headers(request.headers)
    cleanHeaders.delete(INTERNAL_HOST_SPKI_HEADER)
    cleanHeaders.delete(INTERNAL_EXPECTED_SPKI_HEADER)
    const cleanReq = new Request(request, { headers: cleanHeaders })

    // Strip `/v1/relay/<hostId>` prefix before forwarding HTTP over the host relay room
    const rest = url.pathname.startsWith('/v1/relay/')
      ? url.pathname.slice('/v1/relay/'.length)
      : url.pathname
    const slash = rest.indexOf('/')
    const subpath = (slash === -1 ? '/' : rest.slice(slash)) + url.search
    const res = await this.inner.forwardHttp(cleanReq, subpath, expectedSpki)
    const mergedHeaders = new Headers(res.headers)
    for (const [k, v] of Object.entries(connectCorsHeaders(request))) mergedHeaders.set(k, v)
    const body = NULL_BODY_STATUSES.has(res.status) ? null : res.body
    return new Response(body, { status: res.status, headers: mergedHeaders })
  }
}

export default {
  async fetch(
    request: Request,
    env: WorkerEnv,
    ctx?: { waitUntil(work: Promise<unknown>): void }
  ): Promise<Response> {
    const url = new URL(request.url)
    // Never expose Durable Object internal RPC paths to external callers.
    if (url.pathname.startsWith('/__internal/')) {
      return new Response('Not found', { status: 404 })
    }

    if (request.method === 'OPTIONS') {
      return new Response(null, { status: 204, headers: connectCorsHeaders(request) })
    }

    // Clients that dial Connect as if it were a host retry these for hours; a
    // Durable Object request each time is billed for the same 404.
    if (url.pathname === '/ws' || url.pathname === '/terminal/ws') {
      return new Response('Not found', { status: 404, headers: connectCorsHeaders(request) })
    }

    if (url.pathname.startsWith('/v1/relay/')) {
      const rest = url.pathname.slice('/v1/relay/'.length)
      const slash = rest.indexOf('/')
      if (slash === -1) {
        return new Response('Invalid relay path', {
          status: 400,
          headers: connectCorsHeaders(request)
        })
      }
      const hostId = decodeURIComponent(rest.slice(0, slash))
      const suffix = rest.slice(slash)
      const upgrade = request.headers.get('Upgrade')?.toLowerCase()

      if (upgrade === 'websocket') {
        const cpStub = env.CONTROL_PLANE.get(env.CONTROL_PLANE.idFromName('global'))
        const roomHeaders = new Headers(request.headers)
        roomHeaders.delete(INTERNAL_HOST_SPKI_HEADER)
        roomHeaders.delete(INTERNAL_EXPECTED_SPKI_HEADER)
        roomHeaders.delete(INTERNAL_CLIENT_CLASS_HEADER)
        roomHeaders.delete(INTERNAL_CLIENT_ADDRESS_HEADER)
        let ownerSession = false

        if (suffix === '/host') {
          const ts = Number(url.searchParams.get('ts') ?? '0')
          const sig = url.searchParams.get('sig') ?? ''
          const nowMs = Date.now()
          if (!Number.isFinite(ts) || !ts || !sig || Math.abs(nowMs - ts) > DPOP_SKEW_MS) {
            return new Response('Unauthorized host relay auth', { status: 401 })
          }
          const keyRes = await cpStub.fetch(
            new Request(`https://cp.internal/__internal/host-key/${encodeURIComponent(hostId)}`)
          )
          if (!keyRes.ok) {
            return new Response('Unknown host', { status: 401 })
          }
          const { publicSpki } = (await keyRes.json()) as { publicSpki: string }
          const valid = await verifyP256Transcript(
            publicSpki,
            hostRelayAuthTranscript(hostId, ts),
            sig
          )
          if (!valid) {
            return new Response('Invalid host relay signature', { status: 401 })
          }
          const replayKey = `rha:${await sha256B64Url(`relay-host-auth:${hostId}:${ts}:${sig}`)}`
          const consumeRes = await cpStub.fetch(
            new Request('https://cp.internal/__internal/consume-relay-proof', {
              method: 'POST',
              headers: { 'Content-Type': 'application/json' },
              body: JSON.stringify({ hostId, replayKey, nowMs })
            })
          )
          if (!consumeRes.ok) {
            return new Response('Replayed host relay signature', { status: 401 })
          }
          roomHeaders.set(INTERNAL_HOST_SPKI_HEADER, publicSpki)
        } else if (suffix === '/ws' || suffix === '/terminal/ws') {
          const keyRes = await cpStub.fetch(
            new Request(`https://cp.internal/__internal/host-key/${encodeURIComponent(hostId)}`)
          )
          if (!keyRes.ok) {
            return new Response('Host relay tunnel offline', { status: 503 })
          }
          const { publicSpki } = (await keyRes.json()) as { publicSpki: string }
          roomHeaders.set(INTERNAL_EXPECTED_SPKI_HEADER, publicSpki)
          // Session channels get their own budget; everything else is anonymous
          // and also limited per client address (#2844 review).
          const token = relayChannelSessionToken(request)
          let clientClass: 'session' | 'anonymous' = 'anonymous'
          if (token) {
            const verdict = await cpStub
              .fetch(
                new Request('https://cp.internal/__internal/authorize-relay-channel', {
                  method: 'POST',
                  headers: { 'Content-Type': 'application/json' },
                  body: JSON.stringify({ hostId, token })
                })
              )
              .then((r) => r.json() as Promise<{ ok?: boolean }>)
              .catch(() => ({ ok: false }))
            ownerSession = verdict.ok === true
            if (ownerSession) clientClass = 'session'
          }
          stampRelayClientOrigin(roomHeaders, {
            clientClass,
            address: relayClientAddress(request)
          })
        } else {
          return new Response('Invalid relay websocket target', { status: 404 })
        }
        const roomStub = env.RELAY_ROOMS.get(env.RELAY_ROOMS.idFromName(hostId))
        const res = await roomStub.fetch(new Request(request, { headers: roomHeaders }))
        if (res.status === 101 && suffix === '/ws' && ownerSession) {
          const counted = cpStub
            .fetch(
              new Request(
                `https://cp.internal/__internal/relay-opened/${encodeURIComponent(hostId)}`,
                {
                  method: 'POST'
                }
              )
            )
            .catch((err) => console.warn(`relay session not counted: ${err}`))
          ctx?.waitUntil(counted)
        }
        return res
      }

      // Non-WebSocket relayed HTTP: verify account ownership & E2EE policy at edge before touching RelayHostRoom
      const cpStub = env.CONTROL_PLANE.get(env.CONTROL_PLANE.idFromName('global'))
      const authRes = await cpStub.fetch(
        new Request('https://cp.internal/__internal/authorize-relay-http', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            hostId,
            subpath: suffix + url.search,
            connectAuthHeader: request.headers.get(RELAY_CONNECT_AUTH_HEADER),
            authorizationHeader: request.headers.get('Authorization')
          })
        })
      )
      if (!authRes.ok) {
        const verdict = (await authRes.json().catch(() => ({
          error: 'Unauthorized',
          code: 'UNAUTHORIZED'
        }))) as { error?: string; code?: string }
        return new Response(
          JSON.stringify({
            success: false,
            error: verdict.error ?? 'Unauthorized',
            code: verdict.code ?? 'UNAUTHORIZED'
          }),
          {
            status: authRes.status,
            headers: {
              'Content-Type': 'application/json',
              ...connectCorsHeaders(request)
            }
          }
        )
      }
      const authVerdict = (await authRes.json().catch(() => ({}))) as {
        hostPublicSpki?: string
      }

      const sanitized = stripConnectRelayHeaders(request)
      const roomHeaders = new Headers(sanitized.headers)
      if (authVerdict.hostPublicSpki) {
        roomHeaders.set(INTERNAL_EXPECTED_SPKI_HEADER, authVerdict.hostPublicSpki)
      }
      const roomStub = env.RELAY_ROOMS.get(env.RELAY_ROOMS.idFromName(hostId))
      return roomStub.fetch(new Request(sanitized, { headers: roomHeaders }))
    }

    const cpStub = env.CONTROL_PLANE.get(env.CONTROL_PLANE.idFromName('global'))
    const res = await cpStub.fetch(request)
    if (request.method === 'DELETE' && url.pathname.startsWith('/v1/hosts/') && res.ok) {
      const hostId = decodeURIComponent(url.pathname.slice('/v1/hosts/'.length))
      if (hostId) {
        const roomStub = env.RELAY_ROOMS.get(env.RELAY_ROOMS.idFromName(hostId))
        await roomStub
          .fetch(new Request('https://relay.internal/__internal/disconnect', { method: 'POST' }))
          .catch(() => null)
      }
    }
    return res
  },

  async scheduled(_event: unknown, env: WorkerEnv): Promise<void> {
    const cpStub = env.CONTROL_PLANE.get(env.CONTROL_PLANE.idFromName('global'))
    await cpStub.fetch(new Request('https://cp.internal/__internal/reap', { method: 'POST' }))
  }
}
