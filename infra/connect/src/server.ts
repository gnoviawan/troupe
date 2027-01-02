import { type ConnectRuntime, createConnectRuntime, handleConnectHttp } from './app'
import { hostRelayAuthTranscript, sha256B64Url, verifyP256Transcript } from './crypto'
import {
  authorizeRelayChannelSession,
  relayAddressKey,
  relayChannelSessionToken,
  selectedRelaySubprotocol
} from './relay-client-auth'
import { type RelayClientOrigin, RelayRoomHub, type RelaySocketLike } from './relay-room'
import { SqliteConnectStore } from './store'
import { recordRelayOpened } from './telemetry'
import { createTunnelProvider, reapIdleTunnels, type TunnelProvider } from './tunnels'
import { type ConnectConfig, DPOP_SKEW_MS, IDLE_TUNNEL_REAP_MS } from './types'

export type RelayWsData =
  | { role: 'host'; hostId: string; publicSpki: string }
  | {
      role: 'client'
      hostId: string
      target: '/ws' | '/terminal/ws'
      expectedPublicSpki: string
      origin: RelayClientOrigin
      channelId?: string
    }

const wrappedBunSockets = new WeakMap<object, RelaySocketLike>()

export function wrapBunRelaySocket(ws: {
  send(data: string | Uint8Array): number
  close(code?: number, reason?: string): void
}): RelaySocketLike {
  let wrapped = wrappedBunSockets.get(ws)
  if (!wrapped) {
    wrapped = {
      send(data: string | Uint8Array<ArrayBuffer>) {
        const res = ws.send(data)
        const nonEmpty = typeof data === 'string' ? data.length > 0 : data.byteLength > 0
        if (nonEmpty && res === 0) {
          throw new Error('WebSocket send dropped by transport')
        }
      },
      close(code?: number, reason?: string) {
        ws.close(code, reason)
      }
    }
    wrappedBunSockets.set(ws, wrapped)
  }
  return wrapped
}

export interface RunningConnectServer {
  port: number
  url: string
  runtime: ConnectRuntime
  stop: () => void
}

export async function startConnectServer(input: {
  port?: number
  hostname?: string
  dbPath?: string
  config: ConnectConfig
  tunnels?: TunnelProvider
  now?: () => number
  fetchImpl?: typeof fetch
}): Promise<RunningConnectServer> {
  const effectiveDbPath = input.dbPath ?? ':memory:'
  const store = new SqliteConnectStore(effectiveDbPath)
  const relayHub = new RelayRoomHub()
  const resolvedConfig: ConnectConfig = {
    ...input.config,
    allowEphemeralEncryptionKey:
      input.config.allowEphemeralEncryptionKey ?? effectiveDbPath === ':memory:'
  }
  const tunnels =
    input.tunnels ??
    createTunnelProvider(resolvedConfig, {
      fetchImpl: input.fetchImpl,
      onOrphanedTunnel: (orphan) => {
        const nowMs = input.now ? input.now() : Date.now()
        store.recordOrphanTunnel(orphan.tunnelId, orphan.dnsRecordId, nowMs)
      }
    })

  let runtime: ConnectRuntime
  try {
    runtime = await createConnectRuntime({
      config: resolvedConfig,
      store,
      tunnels,
      relayHub,
      now: input.now,
      fetchImpl: input.fetchImpl
    })
  } catch (err) {
    store.close()
    throw err
  }

  const reaperTimer = setInterval(() => {
    const nowMs = runtime.now ? runtime.now() : Date.now()
    store.deleteExpiredSessions(nowMs)
    void reapIdleTunnels(store, tunnels, nowMs, IDLE_TUNNEL_REAP_MS, runtime.hostLocks)
  }, 60_000)

  const server = Bun.serve<RelayWsData>({
    port: input.port ?? 0,
    hostname: input.hostname ?? '127.0.0.1',
    idleTimeout: 35,
    async fetch(request, srv) {
      const url = new URL(request.url)
      const upgrade = request.headers.get('Upgrade')?.toLowerCase()
      if (upgrade === 'websocket' && url.pathname.startsWith('/v1/relay/')) {
        const rest = url.pathname.slice('/v1/relay/'.length)
        const slash = rest.indexOf('/')
        if (slash !== -1) {
          const hostId = decodeURIComponent(rest.slice(0, slash))
          const suffix = rest.slice(slash)
          if (suffix === '/host') {
            const host = store.getHost(hostId)
            const ts = Number(url.searchParams.get('ts') ?? '0')
            const sig = url.searchParams.get('sig') ?? ''
            const nowMs = runtime.now ? runtime.now() : Date.now()
            if (
              !host ||
              !Number.isFinite(ts) ||
              !ts ||
              !sig ||
              Math.abs(nowMs - ts) > DPOP_SKEW_MS
            ) {
              return new Response('Unauthorized host relay auth', { status: 401 })
            }
            const ok = await verifyP256Transcript(
              host.publicSpki,
              hostRelayAuthTranscript(hostId, ts),
              sig
            )
            if (!ok) {
              return new Response('Invalid host relay signature', { status: 401 })
            }
            const replayKey = `rha:${await sha256B64Url(`relay-host-auth:${hostId}:${ts}:${sig}`)}`
            if (!store.consumeDpopJti(replayKey, nowMs, DPOP_SKEW_MS * 2)) {
              return new Response('Replayed host relay signature', { status: 401 })
            }
            store.touchHostLastSeen(hostId, nowMs)
            const upgraded = srv.upgrade(request, {
              data: { role: 'host', hostId, publicSpki: host.publicSpki }
            })
            if (upgraded) return undefined
            return new Response('WebSocket upgrade failed', { status: 500 })
          }
          if (suffix === '/ws' || suffix === '/terminal/ws') {
            const host = store.getHost(hostId)
            if (!host || !relayHub.isHostConnected(hostId, host.publicSpki)) {
              return new Response('Host relay tunnel offline', { status: 503 })
            }
            const nowMs = runtime.now ? runtime.now() : Date.now()
            const isSession = await authorizeRelayChannelSession({
              store,
              hostId,
              token: relayChannelSessionToken(request),
              nowMs
            })
            const origin: RelayClientOrigin = {
              clientClass: isSession ? 'session' : 'anonymous',
              // The socket peer: this server is not behind Cloudflare, so a
              // client-sent CF-Connecting-IP is not trusted here.
              address: relayAddressKey(srv.requestIP(request)?.address)
            }
            if (relayHub.room(hostId).clientAdmission(nowMs, origin) !== 'ok') {
              return new Response('Too many relay connections to this host; try again shortly', {
                status: 429,
                headers: { 'Retry-After': '30' }
              })
            }
            const subprotocol = selectedRelaySubprotocol(request)
            const upgraded = srv.upgrade(request, {
              data: {
                role: 'client',
                hostId,
                target: suffix,
                expectedPublicSpki: host.publicSpki,
                origin
              },
              ...(subprotocol ? { headers: { 'Sec-WebSocket-Protocol': subprotocol } } : {})
            })
            if (upgraded && isSession && suffix === '/ws') {
              recordRelayOpened(runtime, host, nowMs)
            }
            if (upgraded) return undefined
            return new Response('WebSocket upgrade failed', { status: 500 })
          }
        }
      }
      return handleConnectHttp(runtime, request)
    },
    websocket: {
      open(ws) {
        const sock = wrapBunRelaySocket(ws)
        if (ws.data.role === 'host') {
          relayHub.room(ws.data.hostId).attachHost(sock, ws.data.publicSpki)
        } else {
          const channelId = relayHub
            .room(ws.data.hostId)
            .attachClient(
              sock,
              ws.data.target,
              ws.data.expectedPublicSpki,
              runtime.now ? runtime.now() : Date.now(),
              ws.data.origin
            )
          if (channelId) ws.data.channelId = channelId
        }
      },
      message(ws, message) {
        const payload =
          typeof message === 'string'
            ? message
            : new Uint8Array(message.buffer, message.byteOffset, message.byteLength)
        if (ws.data.role === 'host') {
          relayHub.room(ws.data.hostId).onHostMessage(payload)
        } else if (ws.data.channelId) {
          relayHub.room(ws.data.hostId).onClientMessage(ws.data.channelId, payload)
        }
      },
      close(ws) {
        if (ws.data.role === 'host') {
          relayHub.room(ws.data.hostId).detachHost(wrapBunRelaySocket(ws))
        } else if (ws.data.channelId) {
          relayHub.room(ws.data.hostId).detachClient(ws.data.channelId)
        }
      }
    }
  })

  const actualPort = server.port ?? input.port ?? 8787
  const baseUrl = `http://${input.hostname ?? '127.0.0.1'}:${actualPort}`
  if (!input.config.connectPublicUrl) {
    runtime.config.connectPublicUrl = baseUrl
  }

  return {
    port: actualPort,
    url: baseUrl,
    runtime,
    stop: () => {
      clearInterval(reaperTimer)
      server.stop(true)
      store.close()
    }
  }
}
