import { fromBase64Url, randomToken, toBase64Url } from './crypto'

export interface RelaySocketLike {
  send(data: string | Uint8Array<ArrayBuffer>): void
  close(code?: number, reason?: string): void
}

export type HostControlFrame =
  | { type: 'ws_open'; channelId: string; target: '/ws' | '/terminal/ws' }
  | { type: 'ws_frame'; channelId: string; data: string; binary?: boolean }
  | { type: 'ws_close'; channelId: string }
  | {
      type: 'http_req'
      reqId: string
      method: string
      path: string
      headers: Record<string, string>
      bodyB64: string
    }
  | {
      type: 'http_res'
      reqId: string
      status: number
      headers: Record<string, string>
      bodyB64: string
    }

interface PendingHttp {
  resolve: (res: Response) => void
  timer: ReturnType<typeof setTimeout>
}

export class RelayRoomHub {
  private readonly rooms = new Map<string, HostRelayRoom>()

  room(hostId: string): HostRelayRoom {
    let r = this.rooms.get(hostId)
    if (!r) {
      r = new HostRelayRoom(hostId)
      this.rooms.set(hostId, r)
    }
    return r
  }

  isHostConnected(hostId: string): boolean {
    return this.rooms.get(hostId)?.isHostConnected() ?? false
  }
}

export class HostRelayRoom {
  private hostSocket: RelaySocketLike | null = null
  private readonly channels = new Map<string, RelaySocketLike>()
  private readonly pendingHttp = new Map<string, PendingHttp>()
  /** Optional wire tap used only in E2EE verification tests to prove zero plaintext crosses the relay. */
  public onWireTap?: (rawFrame: string) => void

  constructor(readonly hostId: string) {}

  isHostConnected(): boolean {
    return this.hostSocket !== null
  }

  attachHost(ws: RelaySocketLike): void {
    if (this.hostSocket && this.hostSocket !== ws) {
      try {
        this.hostSocket.close(4000, 'superseded')
      } catch {
        // ignore
      }
    }
    this.hostSocket = ws
  }

  detachHost(ws: RelaySocketLike): void {
    if (this.hostSocket !== ws) return
    this.hostSocket = null
    for (const [, client] of this.channels) {
      try {
        client.close(1012, 'host relay disconnected')
      } catch {
        // ignore
      }
    }
    this.channels.clear()
    for (const [, pending] of this.pendingHttp) {
      clearTimeout(pending.timer)
      pending.resolve(
        new Response(
          JSON.stringify({ success: false, error: 'Host offline', code: 'HOST_OFFLINE' }),
          {
            status: 502,
            headers: { 'Content-Type': 'application/json' }
          }
        )
      )
    }
    this.pendingHttp.clear()
  }

  onHostMessage(raw: string | Uint8Array): void {
    const text = typeof raw === 'string' ? raw : new TextDecoder().decode(raw)
    this.onWireTap?.(text)
    let frame: HostControlFrame
    try {
      frame = JSON.parse(text) as HostControlFrame
    } catch {
      return
    }
    if (frame.type === 'ws_frame') {
      const client = this.channels.get(frame.channelId)
      if (!client) return
      if (frame.binary) {
        client.send(fromBase64Url(frame.data))
      } else {
        client.send(frame.data)
      }
    } else if (frame.type === 'ws_close') {
      const client = this.channels.get(frame.channelId)
      this.channels.delete(frame.channelId)
      client?.close(1000, 'closed by host')
    } else if (frame.type === 'http_res') {
      const pending = this.pendingHttp.get(frame.reqId)
      if (!pending) return
      this.pendingHttp.delete(frame.reqId)
      clearTimeout(pending.timer)
      const body = frame.bodyB64 ? fromBase64Url(frame.bodyB64) : new Uint8Array(new ArrayBuffer(0))
      const cleanHeaders: Record<string, string> = {}
      for (const [k, v] of Object.entries(frame.headers ?? {})) {
        const lower = k.toLowerCase()
        if (
          lower !== 'content-encoding' &&
          lower !== 'transfer-encoding' &&
          lower !== 'content-length'
        ) {
          cleanHeaders[k] = v
        }
      }
      pending.resolve(
        new Response(body, {
          status: frame.status,
          headers: cleanHeaders
        })
      )
    }
  }

  attachClient(ws: RelaySocketLike, target: '/ws' | '/terminal/ws'): string | null {
    if (!this.hostSocket) {
      ws.close(1013, 'host offline')
      return null
    }
    const channelId = randomToken(12)
    this.channels.set(channelId, ws)
    this.sendToHost({ type: 'ws_open', channelId, target })
    return channelId
  }

  onClientMessage(channelId: string, raw: string | Uint8Array): void {
    if (typeof raw === 'string') {
      this.onWireTap?.(raw)
      this.sendToHost({ type: 'ws_frame', channelId, data: raw, binary: false })
    } else {
      const encoded = toBase64Url(raw)
      this.onWireTap?.(encoded)
      this.sendToHost({ type: 'ws_frame', channelId, data: encoded, binary: true })
    }
  }

  detachClient(channelId: string): void {
    if (!this.channels.delete(channelId)) return
    this.sendToHost({ type: 'ws_close', channelId })
  }

  async forwardHttp(request: Request, subpathAndSearch: string): Promise<Response> {
    if (!this.hostSocket) {
      return new Response(
        JSON.stringify({ success: false, error: 'Host tunnel offline', code: 'HOST_OFFLINE' }),
        { status: 502, headers: { 'Content-Type': 'application/json' } }
      )
    }
    const reqId = randomToken(12)
    const headers: Record<string, string> = {}
    request.headers.forEach((value, key) => {
      const k = key.toLowerCase()
      if (k !== 'host' && k !== 'connection' && k !== 'content-length' && k !== 'accept-encoding') {
        headers[key] = value
      }
    })
    const bodyBytes =
      request.method === 'GET' || request.method === 'HEAD'
        ? new Uint8Array(0)
        : new Uint8Array(await request.arrayBuffer())

    return new Promise<Response>((resolve) => {
      const timer = setTimeout(() => {
        this.pendingHttp.delete(reqId)
        resolve(
          new Response(
            JSON.stringify({
              success: false,
              error: 'Host relay timed out',
              code: 'RELAY_TIMEOUT'
            }),
            { status: 504, headers: { 'Content-Type': 'application/json' } }
          )
        )
      }, 25_000)

      this.pendingHttp.set(reqId, { resolve, timer })
      this.sendToHost({
        type: 'http_req',
        reqId,
        method: request.method,
        path: subpathAndSearch,
        headers,
        bodyB64: bodyBytes.length > 0 ? toBase64Url(bodyBytes) : ''
      })
    })
  }

  private sendToHost(frame: HostControlFrame): void {
    if (!this.hostSocket) return
    try {
      this.hostSocket.send(JSON.stringify(frame))
    } catch {
      this.hostSocket = null
    }
  }
}
