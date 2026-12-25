import { renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { report } = vi.hoisted(() => ({ report: vi.fn() }))

vi.mock('./telemetry-api', () => ({ reportChatsOpened: report }))

import { chatOpenAsked, REPORT_AFTER_MS, useChatOpenTiming } from './chat-open-timing'

const show = (sessionId: string, showsChat: boolean) =>
  renderHook(({ shows }) => useChatOpenTiming(sessionId, shows), {
    initialProps: { shows: showsChat }
  })

const FRAME_MS = 16

beforeEach(() => {
  vi.useFakeTimers({
    toFake: [
      'setTimeout',
      'clearTimeout',
      'performance',
      'requestAnimationFrame',
      'cancelAnimationFrame'
    ]
  })
})

afterEach(() => {
  vi.advanceTimersByTime(REPORT_AFTER_MS)
  vi.useRealTimers()
  report.mockClear()
})

describe('chat open timing', () => {
  it('sends the opens of 30 seconds in one report', () => {
    for (const [chat, restoreMs] of [
      ['a', 0],
      ['b', 400]
    ] as const) {
      chatOpenAsked(chat)
      const panel = show(chat, false)
      vi.advanceTimersByTime(restoreMs)
      panel.rerender({ shows: true })
      vi.advanceTimersByTime(FRAME_MS)
      panel.unmount()
    }
    expect(report).not.toHaveBeenCalled()

    vi.advanceTimersByTime(REPORT_AFTER_MS)

    expect(report).toHaveBeenCalledTimes(1)
    const [first, second] = report.mock.calls[0][0] as number[]
    expect(first).toBeGreaterThanOrEqual(0)
    expect(first).toBeLessThanOrEqual(2 * FRAME_MS)
    expect(second).toBeGreaterThanOrEqual(400)
    expect(second).toBeLessThanOrEqual(400 + 2 * FRAME_MS)
  })

  it('counts no open for a tab switch, a chat already on screen or a restored tab', () => {
    const panel = show('a', true)
    vi.advanceTimersByTime(FRAME_MS)
    chatOpenAsked('a')
    panel.rerender({ shows: false })
    panel.rerender({ shows: true })
    vi.advanceTimersByTime(FRAME_MS + REPORT_AFTER_MS)
    panel.unmount()

    expect(report).not.toHaveBeenCalled()
  })

  it.each([
    ['navigate', '#/c/a', 1],
    ['navigate', '#/', 0],
    ['reload', '#/c/a', 0],
    ['back_forward', '#/c/a', 0]
  ])('a page %s on %s counts %i opens of the chat', async (type, hash, opens) => {
    vi.resetModules()
    window.location.hash = hash
    performance.getEntriesByType = () => [{ type } as unknown as PerformanceEntry]
    const page = await import('./chat-open-timing')
    page.chatRouteLoaded('a')
    page.chatRouteLoaded('a')
    const panel = renderHook(() => page.useChatOpenTiming('a', true))
    vi.advanceTimersByTime(FRAME_MS + REPORT_AFTER_MS)
    panel.unmount()
    window.location.hash = ''

    expect(report.mock.calls.flat(2)).toHaveLength(opens)
  })

  it('drops an open that showed its chat only after a minute', () => {
    chatOpenAsked('a')
    const panel = show('a', false)
    vi.advanceTimersByTime(61_000)
    panel.rerender({ shows: true })
    vi.advanceTimersByTime(FRAME_MS + REPORT_AFTER_MS)
    panel.unmount()

    expect(report).not.toHaveBeenCalled()
  })
})
