import type { PersistedRejectedOptionValues } from '@shared/types/persistence.types'
import { act, renderHook, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { SessionConfigOption } from '@/lib/acp-api'
import { useRejectedOptionValues } from './use-option-values'

const mocks = vi.hoisted(() => ({
  read: vi.fn(),
  write: vi.fn()
}))

vi.mock('@/lib/api', () => ({
  persistenceApi: { read: mocks.read, write: mocks.write }
}))

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))

const KEY = 'agents/rejected-option-values/agent-1'

const OPTIONS: SessionConfigOption[] = [
  { id: 'a', name: 'A', type: 'select', currentValue: 'x' },
  { id: 'b', name: 'B', type: 'select', currentValue: 'y' },
  { id: 'c', name: 'C', type: 'select', currentValue: 'z' }
]

let stored: PersistedRejectedOptionValues | undefined
let readFails: boolean

beforeEach(() => {
  mocks.read.mockReset()
  mocks.write.mockReset()
  stored = undefined
  readFails = false
  mocks.read.mockImplementation(async () => {
    if (readFails) return { success: false, error: 'read failed', code: 'STORE_READ_FAILED' }
    return { success: true, data: stored ? structuredClone(stored) : null }
  })
  mocks.write.mockImplementation(async (_key: string, data: PersistedRejectedOptionValues) => {
    stored = structuredClone(data)
    return { success: true, data: undefined }
  })
})

const rejectSet = () => vi.fn(() => Promise.reject(new Error('the agent refused it')))

describe('useRejectedOptionValues persistence', () => {
  it('never writes a near-empty record when the read before a save fails', async () => {
    stored = { a: ['x'] }
    readFails = true
    const onSetConfig = rejectSet()
    const { result, rerender } = renderHook(
      ({ options }) => useRejectedOptionValues('agent-1', options, onSetConfig),
      { initialProps: { options: OPTIONS } }
    )

    // The panel's own read fails too; nothing has been written yet.
    await waitFor(() => expect(mocks.read).toHaveBeenCalledTimes(1))

    await act(async () => {
      await result.current.trySet('b', 'y').catch(() => undefined)
    })
    // The save's read ran and failed: no write may follow it.
    await waitFor(() => expect(mocks.read).toHaveBeenCalledTimes(2))
    await act(async () => {
      await Promise.resolve()
    })

    expect(result.current.isRejected('b', 'y')).toBe(true)
    expect(mocks.write).not.toHaveBeenCalled()
    expect(stored).toEqual({ a: ['x'] })

    // The next successful read (the panel's effect on a new options reference)
    // merges the queued refusal into the stored record.
    readFails = false
    rerender({ options: [...OPTIONS] })

    await waitFor(() => expect(stored).toEqual({ a: ['x'], b: ['y'] }))
    expect(mocks.write).toHaveBeenCalledTimes(1)
    expect(mocks.write).toHaveBeenCalledWith(KEY, { a: ['x'], b: ['y'] })
  })

  it('keeps both values when two rejections happen in a row', async () => {
    const onSetConfig = rejectSet()
    const { result } = renderHook(() => useRejectedOptionValues('agent-1', OPTIONS, onSetConfig))
    await waitFor(() => expect(mocks.read).toHaveBeenCalledTimes(1))

    await act(async () => {
      await result.current.trySet('b', 'y').catch(() => undefined)
    })
    await waitFor(() => expect(stored).toEqual({ b: ['y'] }))

    await act(async () => {
      await result.current.trySet('c', 'z').catch(() => undefined)
    })
    await waitFor(() => expect(stored).toEqual({ b: ['y'], c: ['z'] }))
    expect(result.current.isRejected('b', 'y')).toBe(true)
    expect(result.current.isRejected('c', 'z')).toBe(true)
  })

  it('merges a queued refusal only after the effect read succeeds', async () => {
    const onSetConfig = rejectSet()
    const { result, rerender } = renderHook(
      ({ options }) => useRejectedOptionValues('agent-1', options, onSetConfig),
      { initialProps: { options: OPTIONS } }
    )
    await waitFor(() => expect(mocks.read).toHaveBeenCalledTimes(1))

    // The refusal's own read fails: the value waits in the queue.
    mocks.read.mockImplementationOnce(async () => ({
      success: false,
      error: 'read failed',
      code: 'STORE_READ_FAILED'
    }))
    await act(async () => {
      await result.current.trySet('b', 'y').catch(() => undefined)
    })
    await waitFor(() => expect(mocks.read).toHaveBeenCalledTimes(2))

    // The panel's effect read fails too: it must not flush the queue.
    mocks.read.mockImplementationOnce(async () => ({
      success: false,
      error: 'read failed',
      code: 'STORE_READ_FAILED'
    }))
    rerender({ options: [...OPTIONS] })
    await waitFor(() => expect(mocks.read).toHaveBeenCalledTimes(3))
    await act(async () => {
      await Promise.resolve()
    })
    expect(mocks.write).not.toHaveBeenCalled()

    // The next successful read merges it.
    rerender({ options: [...OPTIONS] })
    await waitFor(() => expect(stored).toEqual({ b: ['y'] }))
    expect(mocks.write).toHaveBeenCalledTimes(1)
  })

  it('catches a throwing effect read instead of leaving an unhandled rejection', async () => {
    mocks.read.mockImplementationOnce(async () => {
      throw new Error('read threw')
    })
    const { result } = renderHook(() => useRejectedOptionValues('agent-1', OPTIONS, rejectSet()))
    await waitFor(() => expect(mocks.read).toHaveBeenCalledTimes(1))
    await act(async () => {
      await Promise.resolve()
    })

    // The hook still works: a later refusal is saved.
    await act(async () => {
      await result.current.trySet('b', 'y').catch(() => undefined)
    })
    await waitFor(() => expect(stored).toEqual({ b: ['y'] }))
  })
})
