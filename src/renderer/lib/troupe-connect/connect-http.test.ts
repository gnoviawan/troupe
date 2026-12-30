/**
 * Desktop host transport details for Connect requests (#2806): BOM-prefixed
 * JSON parses like `Response.json()`, and an aborted signal never reaches IPC.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'

const { mockInvoke, mockIsTauriContext } = vi.hoisted(() => ({
  mockInvoke: vi.fn(),
  mockIsTauriContext: vi.fn(() => true)
}))

vi.mock('@tauri-apps/api/core', () => ({ invoke: mockInvoke }))
vi.mock('@/lib/tauri-context', () => ({ isTauriContext: mockIsTauriContext }))
vi.mock('@/lib/tauri-runtime', () => ({ isTauriContext: mockIsTauriContext }))

import { connectHttp } from './connect-http'

const CONNECT = 'https://connect.example.test'

function hostReply(body: string) {
  return {
    success: true,
    data: { status: 200, headers: { 'content-type': 'application/json' }, body }
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  mockIsTauriContext.mockReturnValue(true)
})

describe('connectHttp through the desktop host', () => {
  it('parses a reply that starts with a UTF-8 BOM, like Response.json()', async () => {
    mockInvoke.mockResolvedValueOnce(hostReply('﻿{"pollId":"p1","n":1}'))
    const reply = await connectHttp(`${CONNECT}/v1/auth/poll`, CONNECT, '/v1/auth/poll', {
      method: 'POST'
    })
    expect(reply.json).toEqual({ pollId: 'p1', n: 1 })
  })

  it('strips only one leading BOM', async () => {
    mockInvoke.mockResolvedValueOnce(hostReply('﻿﻿{"ok":true}'))
    const reply = await connectHttp(`${CONNECT}/v1/meta`, CONNECT, '/v1/meta', { method: 'GET' })
    expect(reply.json).toBeNull()
  })

  it('does not invoke the host when the signal is already aborted', async () => {
    const controller = new AbortController()
    controller.abort(new DOMException('gone', 'AbortError'))
    mockInvoke.mockResolvedValue(hostReply('{}'))
    await expect(
      connectHttp(`${CONNECT}/v1/auth/poll`, CONNECT, '/v1/auth/poll', {
        method: 'POST',
        signal: controller.signal
      })
    ).rejects.toMatchObject({ name: 'AbortError' })
    expect(mockInvoke).not.toHaveBeenCalled()
  })

  it('still rejects when the signal aborts while the host request runs', async () => {
    const controller = new AbortController()
    mockInvoke.mockReturnValueOnce(new Promise(() => {}))
    const pending = connectHttp(`${CONNECT}/v1/meta`, CONNECT, '/v1/meta', {
      method: 'GET',
      signal: controller.signal
    })
    controller.abort(new DOMException('late', 'AbortError'))
    await expect(pending).rejects.toMatchObject({ name: 'AbortError' })
    expect(mockInvoke).toHaveBeenCalledTimes(1)
  })
})
