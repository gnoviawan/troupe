/** The E2E scripts' own connection to the isolated troupe-server. */

import { randomUUID } from 'node:crypto'
import { WS_PROTOCOL_VERSION } from '../../../src/shared/types/generated/protocol'

export const TOKEN = 'rune-crew-e2e-token'

type Frame = {
  id?: string
  type?: string
  ok?: boolean
  payload?: Record<string, unknown>
  err?: { code?: string; message?: string }
}

/** One authenticated `/ws` connection with id-correlated requests. */
export class Ws {
  private next = 0
  private readonly waiters = new Map<string, (frame: Frame) => void>()

  private constructor(private readonly socket: WebSocket) {
    socket.addEventListener('message', (event) => {
      let frame: Frame
      try {
        frame = JSON.parse(String(event.data)) as Frame
      } catch {
        return
      }
      if (frame.id && frame.ok !== undefined) {
        this.waiters.get(frame.id)?.(frame)
        this.waiters.delete(frame.id)
      }
    })
  }

  static async open(port: number): Promise<Ws> {
    const socket = new WebSocket(`ws://127.0.0.1:${port}/ws`)
    await new Promise<void>((done, fail) => {
      socket.addEventListener('open', () => done(), { once: true })
      socket.addEventListener('error', () => fail(new Error('ws open failed')), { once: true })
    })
    const ws = new Ws(socket)
    await ws.request('authenticate', {
      token: TOKEN,
      protocolVersion: WS_PROTOCOL_VERSION,
      deviceId: 'rune-crew-e2e-fixture',
      clientInstanceId: `fixture-${randomUUID()}`
    })
    return ws
  }

  request<T = Record<string, unknown>>(
    type: string,
    payload: unknown,
    timeoutMs = 30_000,
    commandId?: string
  ): Promise<T> {
    const id = `fx-${++this.next}`
    return new Promise<T>((done, fail) => {
      const timer = setTimeout(() => {
        this.waiters.delete(id)
        fail(new Error(`${type} timed out after ${timeoutMs} ms`))
      }, timeoutMs)
      this.waiters.set(id, (frame) => {
        clearTimeout(timer)
        if (frame.ok) done((frame.payload ?? {}) as T)
        else fail(new Error(`${type} refused: ${frame.err?.code} ${frame.err?.message}`))
      })
      this.socket.send(JSON.stringify({ id, type, command_id: commandId, payload }))
    })
  }

  /** A request the host records by its command id, such as saving a routine. */
  command<T = Record<string, unknown>>(type: string, payload: unknown): Promise<T> {
    return this.request<T>(type, payload, 30_000, randomUUID())
  }

  close(): void {
    this.socket.close()
  }
}
