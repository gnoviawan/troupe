import { act, renderHook } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
// The store first: importing a slice alone hits the slices' import cycle.
import '@/stores/acp-store'
import { nextOpencodeNotice } from '@/stores/acp-store/slices/transcript'
import { opencodeDetail, opencodeStatusLine, useOpencodeStatusLine } from './opencode-status'

const AT = Date.parse('2026-10-02T12:00:05.000Z')

describe('opencodeStatusLine', () => {
  it('keeps the plain lines when OpenCode sent no detail', () => {
    expect(opencodeStatusLine({ compaction: 'started', retryAttempt: 2 })).toBe(
      'Retrying, attempt 2'
    )
    expect(opencodeStatusLine({ compaction: 'started', retryAttempt: null })).toBe(
      'Compacting context'
    )
    expect(opencodeStatusLine({ compaction: 'failed', retryAttempt: null })).toBe(
      'Compaction failed'
    )
    expect(opencodeStatusLine({ compaction: null, retryAttempt: null })).toBeNull()
    expect(opencodeStatusLine(undefined)).toBeNull()
  })

  it('counts a retry down in whole seconds, rounded up, then drops the countdown', () => {
    const notice = { compaction: null, retryAttempt: 1, retryAt: AT }
    expect(opencodeStatusLine(notice, AT - 4200)).toBe('Retrying in 5s, attempt 1')
    expect(opencodeStatusLine(notice, AT - 1000)).toBe('Retrying in 1s, attempt 1')
    expect(opencodeStatusLine(notice, AT)).toBe('Retrying, attempt 1')
    expect(opencodeStatusLine(notice, AT + 3000)).toBe('Retrying, attempt 1')
  })

  it('adds the provider error and the compaction reason', () => {
    expect(
      opencodeStatusLine(
        { compaction: null, retryAttempt: 2, retryAt: AT, retryError: 'Rate limit exceeded' },
        AT - 2000
      )
    ).toBe('Retrying in 2s, attempt 2 · Rate limit exceeded')
    expect(
      opencodeStatusLine({ compaction: 'started', retryAttempt: null, compactionReason: 'auto' })
    ).toBe('Compacting context automatically')
    expect(
      opencodeStatusLine({ compaction: 'started', retryAttempt: null, compactionReason: 'manual' })
    ).toBe('Compacting context')
    expect(
      opencodeStatusLine({
        compaction: 'failed',
        retryAttempt: null,
        compactionError: 'context too large'
      })
    ).toBe('Compaction failed · context too large')
  })

  it('keeps a provider error to one short line', () => {
    expect(opencodeDetail('  line one\n\tline two  ')).toBe('line one line two')
    expect(opencodeDetail('   ')).toBeNull()
    const long = opencodeDetail('x'.repeat(500))
    expect(long).toHaveLength(120)
    expect(long?.endsWith('…')).toBe(true)
  })
})

describe('nextOpencodeNotice', () => {
  it('keeps the retry time and error, and clears them with the retry', () => {
    const retrying = nextOpencodeNotice(undefined, {
      retry: { attempt: 1, nextRetryAt: '2026-10-02T12:00:05.000Z', errorMessage: 'Rate limit' }
    })
    expect(retrying).toEqual({
      compaction: null,
      retryAttempt: 1,
      retryAt: AT,
      retryError: 'Rate limit'
    })
    const next = nextOpencodeNotice(retrying, { retry: { attempt: 2 } })
    expect(next).toEqual({ compaction: null, retryAttempt: 2 })
    expect(nextOpencodeNotice(next, { retry: null })).toBeUndefined()
  })

  it('drops a retry time that does not parse', () => {
    expect(nextOpencodeNotice(undefined, { retry: { attempt: 1, nextRetryAt: 'soon' } })).toEqual({
      compaction: null,
      retryAttempt: 1
    })
  })

  it('keeps the compaction reason and failure, and clears them on completion', () => {
    const started = nextOpencodeNotice(undefined, {
      compaction: { status: 'started', reason: 'auto', messageId: 'm1' }
    })
    expect(started).toEqual({ compaction: 'started', retryAttempt: null, compactionReason: 'auto' })
    const failed = nextOpencodeNotice(started, {
      compaction: { status: 'failed', reason: 'auto', errorMessage: 'too large' }
    })
    expect(failed).toEqual({
      compaction: 'failed',
      retryAttempt: null,
      compactionReason: 'auto',
      compactionError: 'too large'
    })
    expect(nextOpencodeNotice(failed, { compaction: { status: 'completed' } })).toBeUndefined()
  })

  it('keeps a plain notice in its old shape', () => {
    expect(nextOpencodeNotice(undefined, { compaction: { status: 'started' } })).toEqual({
      compaction: 'started',
      retryAttempt: null
    })
  })
})

describe('useOpencodeStatusLine', () => {
  afterEach(() => {
    vi.useRealTimers()
  })

  it('ticks each second until the retry time, then stops', () => {
    vi.useFakeTimers()
    vi.setSystemTime(AT - 2500)
    const notice = { compaction: null, retryAttempt: 1, retryAt: AT }
    const { result } = renderHook(() => useOpencodeStatusLine(notice))
    expect(result.current).toBe('Retrying in 3s, attempt 1')
    act(() => {
      vi.advanceTimersByTime(1000)
    })
    expect(result.current).toBe('Retrying in 2s, attempt 1')
    act(() => {
      vi.advanceTimersByTime(3000)
    })
    expect(result.current).toBe('Retrying, attempt 1')
    expect(vi.getTimerCount()).toBe(0)
  })

  it('never paints a stale countdown, even for one frame, when a retry time arrives', () => {
    vi.useFakeTimers()
    vi.setSystemTime(AT - 600_000)
    const painted: Array<string | null> = []
    const { rerender } = renderHook(
      ({ notice }: { notice: Parameters<typeof useOpencodeStatusLine>[0] }) => {
        const line = useOpencodeStatusLine(notice)
        painted.push(line)
        return line
      },
      { initialProps: { notice: { compaction: 'started' as const, retryAttempt: null } } }
    )
    // Minutes later a retry arrives 5 s ahead: no render may read the mount time.
    vi.setSystemTime(AT - 5000)
    painted.length = 0
    rerender({ notice: { compaction: null, retryAttempt: 1, retryAt: AT } as never })
    expect(painted.length).toBeGreaterThan(0)
    expect(painted.every((line) => line === 'Retrying in 5s, attempt 1')).toBe(true)
  })

  it('runs no timer without a retry time', () => {
    vi.useFakeTimers()
    renderHook(() => useOpencodeStatusLine({ compaction: 'started', retryAttempt: null }))
    expect(vi.getTimerCount()).toBe(0)
  })
})
