/**
 * Cloudflare Worker + Durable Object (`RelayHostRoom`) entrypoint for
 * `connect.usetroupe.dev`. Shares the exact `HostRelayRoom` blind multiplex
 * framing and protocol constants with `server.ts`.
 */
import { HostRelayRoom } from './relay-room'

export interface WorkerEnv {
  DEFAULT_MAX_HOSTS?: string
  PRO_MAX_HOSTS?: string
  TEAM_MAX_HOSTS?: string
  CONNECT_PUBLIC_URL?: string
  APP_PUBLIC_URL?: string
  RELAY_ROOMS: {
    idFromName(name: string): unknown
    get(id: unknown): { fetch(request: Request): Promise<Response> }
  }
}

export class RelayHostRoom {
  private readonly inner: HostRelayRoom

  constructor(state: { id: { toString(): string } }) {
    this.inner = new HostRelayRoom(state.id.toString())
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url)
    const upgrade = request.headers.get('Upgrade')?.toLowerCase()
    if (upgrade === 'websocket') {
      const pair = new (
        globalThis as unknown as { WebSocketPair: new () => [WebSocket, WebSocket] }
      ).WebSocketPair()
      const [clientSide, serverSide] = pair
      ;(serverSide as unknown as { accept(): void }).accept()

      if (url.pathname.endsWith('/host')) {
        this.inner.attachHost(serverSide)
        serverSide.addEventListener('message', (ev) => {
          this.inner.onHostMessage(
            typeof ev.data === 'string' ? ev.data : new Uint8Array(ev.data as ArrayBuffer)
          )
        })
        serverSide.addEventListener('close', () => this.inner.detachHost(serverSide))
      } else {
        const target = url.pathname.endsWith('/terminal/ws') ? '/terminal/ws' : '/ws'
        const channelId = this.inner.attachClient(serverSide, target)
        if (channelId) {
          serverSide.addEventListener('message', (ev) => {
            this.inner.onClientMessage(
              channelId,
              typeof ev.data === 'string' ? ev.data : new Uint8Array(ev.data as ArrayBuffer)
            )
          })
          serverSide.addEventListener('close', () => this.inner.detachClient(channelId))
        }
      }
      return new Response(null, { status: 101, webSocket: clientSide } as ResponseInit)
    }

    return this.inner.forwardHttp(request, url.pathname + url.search)
  }
}

export default {
  async fetch(request: Request, env: WorkerEnv): Promise<Response> {
    const url = new URL(request.url)
    if (url.pathname.startsWith('/v1/relay/')) {
      const rest = url.pathname.slice('/v1/relay/'.length)
      const slash = rest.indexOf('/')
      const hostId = decodeURIComponent(slash === -1 ? rest : rest.slice(0, slash))
      const id = env.RELAY_ROOMS.idFromName(hostId)
      return env.RELAY_ROOMS.get(id).fetch(request)
    }
    if (url.pathname === '/v1/health') {
      return Response.json({ ok: true, worker: 'troupe-connect' })
    }
    return Response.json({ ok: true, service: 'connect.usetroupe.dev' })
  }
}
