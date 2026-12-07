import { act, renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { storeState, logSpy } = vi.hoisted(() => ({
  storeState: {
    sessions: {} as Record<string, unknown>,
    openingHistoryIds: {} as Record<string, true>
  },
  logSpy: vi.fn()
}))

vi.mock('@/lib/log-api', () => ({ logFrontendError: logSpy }))
vi.mock('@/stores/acp-store', () => ({
  useAcpStore: { getState: () => storeState }
}))

import { REHYDRATE_WATCHDOG_MS, useChatRehydrate } from './use-chat-rehydrate'

type Props = Parameters<typeof useChatRehydrate>[0]

function render(props: Partial<Props> & Pick<Props, 'openHistorySession'>) {
  return renderHook((p: Props) => useChatRehydrate(p), {
    initialProps: {
      sessionId: 's1',
      session: undefined,
      isVisible: true,
      hasHistoryEntry: true,
      ...props
    }
  })
}

describe('useChatRehydrate', () => {
  beforeEach(() => {
    storeState.sessions = {}
    storeState.openingHistoryIds = {}
    logSpy.mockClear()
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  it('reopens a visible restored tab once', async () => {
    const open = vi.fn(async () => {
      storeState.sessions.s1 = { id: 's1' }
    })
    const { result } = render({ openHistorySession: open })
    await act(async () => {})
    expect(open).toHaveBeenCalledTimes(1)
    expect(result.current.rehydrateError).toBeNull()
  })

  it('surfaces Retry when the open settles without a session instead of preloading forever', async () => {
    // A newer reopen superseded this one and nothing else is opening the chat.
    const open = vi.fn(async () => {})
    const { result } = render({ openHistorySession: open })
    await act(async () => {})
    expect(result.current.rehydrateError).toBe('The chat did not finish opening.')
    expect(logSpy).toHaveBeenCalledWith(expect.objectContaining({ level: 'warn' }))

    act(() => result.current.retryRehydrate())
    await act(async () => {})
    expect(open).toHaveBeenCalledTimes(2)
  })

  it('keeps waiting while another open of the same chat is still in flight', async () => {
    storeState.openingHistoryIds = { s1: true }
    const { result } = render({ openHistorySession: vi.fn(async () => {}) })
    await act(async () => {})
    expect(result.current.rehydrateError).toBeNull()
  })

  it('reports a rejected open', async () => {
    const { result } = render({
      openHistorySession: vi.fn(async () => {
        throw new Error('boom')
      })
    })
    await act(async () => {})
    expect(result.current.rehydrateError).toBe('Error: boom')
  })

  it('swaps a restore that never produces a session for Retry after the watchdog', async () => {
    vi.useFakeTimers()
    const { result } = render({ openHistorySession: () => new Promise<void>(() => {}) })
    await act(async () => {
      await vi.advanceTimersByTimeAsync(REHYDRATE_WATCHDOG_MS - 1)
    })
    expect(result.current.rehydrateError).toBeNull()
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1)
    })
    expect(result.current.rehydrateError).toBe(
      'Restoring this chat is taking longer than expected.'
    )
  })

  it('does nothing for a hidden tab', async () => {
    const open = vi.fn(async () => {})
    render({ openHistorySession: open, isVisible: false })
    await act(async () => {})
    expect(open).not.toHaveBeenCalled()
  })
})
