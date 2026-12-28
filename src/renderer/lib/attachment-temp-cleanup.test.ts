import { beforeEach, describe, expect, it, vi } from 'vitest'

const { remove } = vi.hoisted(() => ({ remove: vi.fn(async (_path: string) => {}) }))
vi.mock('@tauri-apps/plugin-fs', () => ({ remove }))

import { deleteSessionTempFiles, registerSessionTempFiles } from './attachment-temp-cleanup'

describe('deleteSessionTempFiles', () => {
  beforeEach(() => remove.mockClear())

  it('keeps a file that a queued prompt links until a close finds nothing waiting', async () => {
    const waiting = 'C:\\Temp\\my shot.png'
    registerSessionTempFiles('s1', ['/tmp/sent.png', waiting])

    await deleteSessionTempFiles('s1', ['file:///C:/Temp/my%20shot.png'])
    expect(remove.mock.calls).toEqual([['/tmp/sent.png']])

    await deleteSessionTempFiles('s1')
    expect(remove.mock.calls).toEqual([['/tmp/sent.png'], [waiting]])

    await deleteSessionTempFiles('s1')
    expect(remove).toHaveBeenCalledTimes(2)
  })
})
