import type { HibernatableSocket, RelayDoState } from './worker'

/** A relay socket as a Durable Object sees it: the attachment outlives the room, by copy. */
export class FakeHibernatableSocket implements HibernatableSocket {
  readonly sent: string[] = []
  readonly closed: Array<{ code?: number; reason?: string }> = []
  private attachment: ReturnType<HibernatableSocket['deserializeAttachment']> = null

  send(data: string | Uint8Array): void {
    this.sent.push(typeof data === 'string' ? data : new TextDecoder().decode(data))
  }

  close(code?: number, reason?: string): void {
    this.closed.push({ code, reason })
  }

  serializeAttachment(value: Parameters<HibernatableSocket['serializeAttachment']>[0]): void {
    this.attachment = structuredClone(value)
  }

  deserializeAttachment(): ReturnType<HibernatableSocket['deserializeAttachment']> {
    return structuredClone(this.attachment)
  }
}

/** Durable Object state that keeps its sockets, so a second room built on it is a woken room. */
export function fakeRelayState(id: string): RelayDoState & { sockets: FakeHibernatableSocket[] } {
  const sockets: FakeHibernatableSocket[] = []
  return {
    id: { toString: () => id },
    sockets,
    acceptWebSocket: (ws) => void sockets.push(ws as FakeHibernatableSocket),
    getWebSockets: () => sockets
  }
}

export function installFakeWebSocketPair(): () => void {
  const globals = globalThis as Record<string, unknown>
  const prev = globals.WebSocketPair
  globals.WebSocketPair = class {
    0 = {}
    1 = new FakeHibernatableSocket()
  }
  return () => {
    globals.WebSocketPair = prev
  }
}
