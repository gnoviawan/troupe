import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('../log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

import { __resetActiveRemoteRouteForTesting } from '../active-remote-route'
import { WebTerminalClient } from '../web-terminal-api'

const sockets: FakeSocket[] = []

class FakeSocket {
  static readonly CONNECTING = 0
  static readonly OPEN = 1
  static readonly CLOSING = 2
  static readonly CLOSED = 3
  readyState = 0
  sent: Array<{ type?: string; payload?: Record<string, unknown> }> = []
  onopen: (() => void) | null = null
  onmessage: ((ev: { data: string }) => void) | null = null
  onerror: (() => void) | null = null
  onclose: ((ev?: { code?: number }) => void) | null = null

  constructor(readonly url: string) {
    sockets.push(this)
    queueMicrotask(() => {
      this.readyState = 1
      this.onopen?.()
    })
  }

  send(text: string): void {
    this.sent.push(JSON.parse(text))
  }

  close(): void {
    this.readyState = 3
  }
}

describe('WebTerminalClient auth on the page host after Connect sign-in', () => {
  beforeEach(() => {
    sockets.length = 0
    __resetActiveRemoteRouteForTesting()
    localStorage.setItem(
      'troupe.connect.session.v1',
      JSON.stringify({ connectUrl: 'https://connect.example', sessionToken: 'tcs_abc' })
    )
  })

  afterEach(() => {
    localStorage.clear()
  })

  it('keeps the same-origin handshake instead of waiting for a Connect enrollment challenge', async () => {
    const client = new WebTerminalClient(undefined, FakeSocket as unknown as typeof WebSocket)
    void client.connect().catch(() => {})
    await vi.waitFor(() => expect(sockets).toHaveLength(1))
    expect(sockets[0].url).toBe(`ws://${window.location.host}/terminal/ws`)
    await vi.waitFor(() =>
      expect(sockets[0].sent.some((frame) => frame.type === 'authenticate')).toBe(true)
    )
    const auth = sockets[0].sent.find((frame) => frame.type === 'authenticate')
    expect(auth?.payload).not.toHaveProperty('connectGrant')
    client.dispose()
  })
})
