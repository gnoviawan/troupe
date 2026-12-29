import { beforeEach, describe, expect, it, vi } from 'vitest'

const { toastError, session, waiting } = vi.hoisted(() => ({
  toastError: vi.fn(),
  session: { switching: null as object | null },
  waiting: { accept: () => {} }
}))
vi.mock('sonner', () => ({ toast: { error: toastError } }))
vi.mock('@/stores/acp-store', () => ({
  useAcpStore: { getState: () => ({ sessions: { s1: session } }) }
}))
vi.mock('@/stores/acp-store/switch-accepted', () => ({
  switchAccepted: () =>
    new Promise<undefined>((resolve) => {
      waiting.accept = () => resolve(undefined)
    })
}))

import { trackComposerSend } from './track-composer-send'

describe('trackComposerSend', () => {
  beforeEach(() => {
    toastError.mockClear()
    session.switching = null
  })

  it('counts a plain send as sent at once', async () => {
    expect(trackComposerSend('s1', () => Promise.reject(new Error('no')))).toBeUndefined()
    await vi.waitFor(() => expect(toastError).toHaveBeenCalledTimes(1))
  })

  it('keeps the draft when an armed switch fails', async () => {
    session.switching = { toConfigId: 'cfg-b' }
    await expect(trackComposerSend('s1', () => Promise.reject(new Error('no')))).resolves.toBe(
      false
    )
    expect(toastError).toHaveBeenCalledTimes(1)
  })

  it('lets the composer go once the new chat exists, not when its first turn ends', async () => {
    session.switching = { toConfigId: 'cfg-b' }
    const result = trackComposerSend('s1', () => new Promise<void>(() => {}))
    waiting.accept()
    await expect(result).resolves.toBeUndefined()
  })

  it('reads the switch when the send goes out', async () => {
    const send = () => trackComposerSend('s1', () => Promise.reject(new Error('no')))
    // Armed after the caller was made, while the send waited for what it mentions.
    session.switching = { toConfigId: 'cfg-b' }
    await expect(send()).resolves.toBe(false)
  })
})
