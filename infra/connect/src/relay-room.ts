import { fromBase64Url, randomToken, toBase64Url } from './crypto'
import {
  ANONYMOUS_RELAY_CLIENT,
  admissionRefusalReason,
  type RelayClientAdmission,
  RelayClientAdmissions,
  type RelayClientOrigin,
  type RelayOpen
} from './relay-admission'

export const NULL_BODY_STATUSES = new Set([101, 204, 205, 304])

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

export {
  ANONYMOUS_RELAY_CLIENT,
  RELAY_ANONYMOUS_BUDGET,
  RELAY_ANONYMOUS_PER_ADDRESS_BUDGET,
  RELAY_CLIENT_OPEN_WINDOW_MS,
  RELAY_SESSION_BUDGET,
  type RelayClientAdmission,
  type RelayClientClass,
  type RelayClientOrigin,
  type RelayOpen
} from './relay-admission'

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

  isHostConnected(hostId: string, expectedPublicSpki?: string): boolean {
    return this.rooms.get(hostId)?.isHostConnected(expectedPublicSpki) ?? false
  }

  disconnectHost(hostId: string): void {
    this.rooms.get(hostId)?.disconnectHost()
  }
}

export class HostRelayRoom {
  private hostSocket: RelaySocketLike | null = null
  private hostPublicSpki: string | null = null
  private readonly channels = new Map<string, RelaySocketLike>()
  private readonly pendingHttp = new Map<string, PendingHttp>()
  /** Per-host client channel budgets (see `relay-admission.ts`). */
  private readonly admissions = new RelayClientAdmissions()
  /** Optional wire tap used only in E2EE verification tests to prove zero plaintext crosses the relay. */
  public onWireTap?: (rawFrame: string) => void

  constructor(readonly hostId: string) {}

  isHostConnected(expectedPublicSpki?: string): boolean {
    if (this.hostSocket === null) return false
    if (expectedPublicSpki !== undefined && this.hostPublicSpki !== expectedPublicSpki) {
      return false
    }
    return true
  }

  getHostPublicSpki(): string | null {
    return this.hostPublicSpki
  }

  attachHost(ws: RelaySocketLike, publicSpki: string | null = null): void {
    if (this.hostSocket && this.hostSocket !== ws) {
      const prev = this.hostSocket
      this.detachHost(prev)
      try {
        prev.close(4000, 'superseded')
      } catch {
        // ignore
      }
    }
    this.hostSocket = ws
    this.hostPublicSpki = publicSpki
  }

  disconnectHost(): void {
    const sock = this.hostSocket
    if (!sock) return
    this.detachHost(sock)
    try {
      sock.close(1000, 'host_unlinked')
    } catch {
      // ignore
    }
  }

  detachHost(ws: RelaySocketLike): void {
    if (this.hostSocket !== ws) return
    this.hostSocket = null
    this.hostPublicSpki = null
    for (const [, client] of this.channels) {
      try {
        client.close(1012, 'host relay disconnected')
      } catch {
        // ignore
      }
    }
    this.channels.clear()
    this.admissions.releaseAll()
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
      try {
        if (frame.binary) {
          client.send(fromBase64Url(frame.data))
        } else {
          client.send(frame.data)
        }
      } catch {
        // #2844 review: a client that cannot take the frame (Bun's send fails
        // at its backpressure limit without closing) is ended, not just
        // forgotten: the socket is closed, the host told, and later frames
        // from it refused, before its admission slot is released.
        this.endChannel(frame.channelId, client, 1013, 'client too slow')
      }
    } else if (frame.type === 'ws_close') {
      const client = this.channels.get(frame.channelId)
      this.dropChannel(frame.channelId)
      try {
        client?.close(1000, 'closed by host')
      } catch {
        // ignore
      }
    } else if (frame.type === 'http_res') {
      const pending = this.pendingHttp.get(frame.reqId)
      if (!pending) return
      clearTimeout(pending.timer)
      this.pendingHttp.delete(frame.reqId)

      let res: Response
      try {
        const isNullBody = NULL_BODY_STATUSES.has(frame.status) || !frame.bodyB64
        const body = isNullBody ? null : fromBase64Url(frame.bodyB64)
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
        res = new Response(body, {
          status: frame.status,
          headers: cleanHeaders
        })
      } catch {
        res = new Response(
          JSON.stringify({
            success: false,
            error: 'Invalid HTTP response from relayed host',
            code: 'RELAY_BAD_RESPONSE'
          }),
          {
            status: 502,
            headers: { 'Content-Type': 'application/json' }
          }
        )
      }
      pending.resolve(res)
    }
  }

  /**
   * Whether one more client channel from `origin` may open now. Read-only:
   * the open is only counted once `attachClient` admits it.
   */
  clientAdmission(
    nowMs: number = Date.now(),
    origin: RelayClientOrigin = ANONYMOUS_RELAY_CLIENT
  ): RelayClientAdmission {
    return this.admissions.check(origin, nowMs)
  }

  /** Open client channels admitted from `clientClass`'s budget. */
  openClientChannels(clientClass: RelayClientOrigin['clientClass']): number {
    return this.admissions.openCount(clientClass)
  }

  attachClient(
    ws: RelaySocketLike,
    target: '/ws' | '/terminal/ws',
    expectedPublicSpki?: string,
    nowMs: number = Date.now(),
    origin: RelayClientOrigin = ANONYMOUS_RELAY_CLIENT
  ): string | null {
    if (!this.isHostConnected(expectedPublicSpki)) {
      ws.close(1013, 'host offline')
      return null
    }
    const admission = this.clientAdmission(nowMs, origin)
    if (admission !== 'ok') {
      console.warn(
        `relay client refused for host ${this.hostId} (${origin.clientClass}): ${admission}`
      )
      ws.close(1013, admissionRefusalReason(admission))
      return null
    }
    const channelId = randomToken(12)
    this.channels.set(channelId, ws)
    this.admissions.admit(channelId, origin, nowMs)
    this.sendToHost({ type: 'ws_open', channelId, target })
    if (!this.channels.has(channelId)) {
      return null
    }
    return channelId
  }

  /** Take back a channel admitted before hibernation; the host already knows it. */
  restoreClient(ws: RelaySocketLike, channelId: string, origin: RelayClientOrigin): void {
    this.channels.set(channelId, ws)
    this.admissions.hold(channelId, origin, Date.now())
  }

  recentOpens(nowMs: number): RelayOpen[] {
    return this.admissions.recentOpens(nowMs)
  }

  restoreOpens(opens: RelayOpen[], nowMs: number): void {
    this.admissions.restoreOpens(opens, nowMs)
  }

  private dropChannel(channelId: string): boolean {
    this.admissions.release(channelId)
    return this.channels.delete(channelId)
  }

  /** Close `client`, tell the host, and release the channel's admission. */
  private endChannel(
    channelId: string,
    client: RelaySocketLike,
    code: number,
    reason: string
  ): void {
    if (!this.dropChannel(channelId)) return
    try {
      client.close(code, reason)
    } catch {
      // ignore
    }
    this.sendToHost({ type: 'ws_close', channelId })
  }

  onClientMessage(channelId: string, raw: string | Uint8Array): void {
    // A frame for a channel this room no longer holds (ended or never opened)
    // never reaches the host (#2844 review).
    if (!this.channels.has(channelId)) return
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
    if (!this.dropChannel(channelId)) return
    this.sendToHost({ type: 'ws_close', channelId })
  }

  async forwardHttp(
    request: Request,
    subpathAndSearch: string,
    expectedPublicSpki?: string
  ): Promise<Response> {
    if (!this.isHostConnected(expectedPublicSpki)) {
      return new Response(
        JSON.stringify({ success: false, error: 'Host tunnel offline', code: 'HOST_OFFLINE' }),
        { status: 503, headers: { 'Content-Type': 'application/json' } }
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
    const sock = this.hostSocket
    if (!sock) return
    try {
      sock.send(JSON.stringify(frame))
    } catch {
      this.detachHost(sock)
      try {
        sock.close(1011, 'host send failed')
      } catch {
        // ignore
      }
    }
  }
}
