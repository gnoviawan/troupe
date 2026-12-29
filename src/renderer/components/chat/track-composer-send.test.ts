import { beforeEach, describe, expect, it, vi } from 'vitest'

const { toastError } = vi.hoisted(() => ({ toastError: vi.fn() }))
vi.mock('sonner', () => ({ toast: { error: toastError } }))

import { trackComposerSend } from './track-composer-send'

describe('trackComposerSend', () => {
  beforeEach(() => toastError.mockClear())

  it('counts a plain send as sent at once', async () => {
    expect(trackComposerSend(false, () => Promise.reject(new Error('no')))).toBeUndefined()
    await vi.waitFor(() => expect(toastError).toHaveBeenCalledTimes(1))
  })

  it('waits for an armed switch and keeps the draft when it fails', async () => {
    await expect(trackComposerSend(true, () => Promise.resolve())).resolves.toBeUndefined()
    expect(toastError).not.toHaveBeenCalled()
    await expect(trackComposerSend(true, () => Promise.reject(new Error('no')))).resolves.toBe(
      false
    )
    expect(toastError).toHaveBeenCalledTimes(1)
  })
})
