import { act, renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { resetChatActivity, seedChatActivity } from '@/lib/test-utils/chat-activity'
import { useChatActivityStore } from '@/stores/chat-activity-store'
import type { Project } from '@/types/project'
import {
  combineRailHits,
  ORDER_HOLD_RELEASE_MS,
  railChatState,
  railOrderHoldHandlers,
  railViewLabel,
  sortProjects,
  useHeldOrder,
  useRailOrderHold
} from './rail-view'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(), logFrontendInfo: vi.fn() }))

const project = (id: string, name: string): Project => ({ id, name, color: 'blue' }) as Project

describe('rail view helpers', () => {
  beforeEach(() => resetChatActivity())

  it('names the button by what is on', () => {
    expect(railViewLabel({ projectSort: 'manual', chatSort: 'activity', show: 'all' })).toBe(
      'View options'
    )
    expect(railViewLabel({ projectSort: 'name', chatSort: 'activity', show: 'all' })).toBe(
      'View options (sorted)'
    )
    expect(railViewLabel({ projectSort: 'manual', chatSort: 'activity', show: 'unread' })).toBe(
      'View options (filtered)'
    )
  })

  it('sorts projects by recent activity and by name', () => {
    const projects = [project('a', 'web 10'), project('b', 'Web 9'), project('c', 'api')]
    const activity = new Map([
      ['a', 5],
      ['c', 9]
    ])
    expect(sortProjects(projects, 'manual', activity).map((p) => p.id)).toEqual(['a', 'b', 'c'])
    expect(sortProjects(projects, 'activity', activity).map((p) => p.id)).toEqual(['c', 'a', 'b'])
    expect(sortProjects(projects, 'name', activity).map((p) => p.id)).toEqual(['c', 'b', 'a'])
  })

  it('needs both the text filter and Show only to keep a chat', () => {
    const show = new Map([
      ['p', ['c1', 'c2']],
      ['q', ['c3']]
    ])
    expect(combineRailHits(null, null)).toBeNull()
    expect(combineRailHits(null, show)).toEqual(
      new Map([
        ['p', { all: false, chatIds: ['c1', 'c2'], folderIds: [] }],
        ['q', { all: false, chatIds: ['c3'], folderIds: [] }]
      ])
    )
    const text = new Map([
      ['p', { all: false, chatIds: ['c2', 'c9'], folderIds: ['f'] }],
      ['q', { all: true, chatIds: [], folderIds: [] }],
      ['r', { all: true, chatIds: [], folderIds: [] }]
    ])
    expect(combineRailHits(text, show)).toEqual(
      new Map([
        ['p', { all: false, chatIds: ['c2'], folderIds: [] }],
        ['q', { all: false, chatIds: ['c3'], folderIds: [] }]
      ])
    )
    expect(combineRailHits(text, new Map())).toEqual(new Map())
  })

  it('reads each chat state as its row does: needs you, then running, then unread', () => {
    seedChatActivity(
      {
        a: { needsYou: true, busy: true },
        b: { busy: true, unread: true },
        c: { unread: true },
        d: { unread: true }
      },
      ['d']
    )
    const read = (id: string) => railChatState(id, {}, {}, useChatActivityStore.getState())
    expect(['a', 'b', 'c', 'd', 'e'].map(read)).toEqual([
      'needs-you',
      'running',
      'done',
      'idle',
      'idle'
    ])
  })
})

describe('order hold', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    useRailOrderHold.setState({ pointerIn: false, pressed: false, lingering: false })
  })
  afterEach(() => vi.useRealTimers())

  it('keeps the drawn order while held, adds new rows, and lets go a second after the pointer leaves', () => {
    const resets: unknown[] = ['layout-1']
    const { result, rerender } = renderHook(({ ids }) => useHeldOrder(ids, resets), {
      initialProps: { ids: ['a', 'b', 'c'] }
    })
    expect(result.current).toEqual(['a', 'b', 'c'])
    act(() => railOrderHoldHandlers.onPointerEnter())
    rerender({ ids: ['c', 'a', 'b'] })
    expect(result.current).toEqual(['a', 'b', 'c'])
    rerender({ ids: ['n', 'c', 'a', 'b'] })
    expect(result.current).toEqual(['n', 'a', 'b', 'c'])
    act(() => railOrderHoldHandlers.onPointerLeave())
    rerender({ ids: ['n', 'c', 'a', 'b'] })
    expect(result.current).toEqual(['n', 'a', 'b', 'c'])
    act(() => vi.advanceTimersByTime(ORDER_HOLD_RELEASE_MS))
    expect(result.current).toEqual(['n', 'c', 'a', 'b'])
  })

  it('holds during a press, and a layout change (a user edit) re-sorts at once', () => {
    let resets: unknown[] = ['layout-1']
    const { result, rerender } = renderHook(({ ids }) => useHeldOrder(ids, resets), {
      initialProps: { ids: ['a', 'b'] }
    })
    act(() => railOrderHoldHandlers.onPointerDown())
    rerender({ ids: ['b', 'a'] })
    expect(result.current).toEqual(['a', 'b'])
    resets = ['layout-2']
    rerender({ ids: ['b', 'a'] })
    expect(result.current).toEqual(['b', 'a'])
    act(() => railOrderHoldHandlers.onPointerUp())
  })

  /** A list the hold covers and a portal (a menu) outside it, in the real document. */
  function listAndPortal() {
    const list = document.createElement('div')
    list.setAttribute('data-rail-order-hold', '')
    const row = document.createElement('button')
    list.append(row)
    const portal = document.createElement('div')
    document.body.append(list, portal)
    const over = (target: Element) =>
      act(() => {
        target.dispatchEvent(new MouseEvent('pointerover', { bubbles: true }))
      })
    const remove = () => {
      list.remove()
      portal.remove()
    }
    return { row, portal, over, remove }
  }

  it('lets go a second after the pointer moves into a portal, where React sends no leave', () => {
    const { row, portal, over, remove } = listAndPortal()
    const { result, rerender } = renderHook(({ ids }) => useHeldOrder(ids, ['layout-1']), {
      initialProps: { ids: ['a', 'b'] }
    })
    // The View options button sits on the list: React saw the pointer enter.
    act(() => railOrderHoldHandlers.onPointerEnter())
    over(row)
    expect(useRailOrderHold.getState().pointerIn).toBe(true)
    // Its menu opens in a portal (a React child of the list: no pointerleave), then unmounts.
    over(portal)
    portal.remove()
    rerender({ ids: ['b', 'a'] })
    expect(result.current).toEqual(['a', 'b'])
    act(() => vi.advanceTimersByTime(ORDER_HOLD_RELEASE_MS))
    // Not hovering any more: new activity re-sorts at once.
    expect(result.current).toEqual(['b', 'a'])
    rerender({ ids: ['a', 'b'] })
    expect(result.current).toEqual(['a', 'b'])
    remove()
  })

  it('ends a press released outside the list, and the hover when the window loses focus', () => {
    const { remove } = listAndPortal()
    act(() => railOrderHoldHandlers.onPointerDown())
    act(() => {
      window.dispatchEvent(new MouseEvent('pointerup'))
    })
    expect(useRailOrderHold.getState().pressed).toBe(false)
    act(() => railOrderHoldHandlers.onPointerEnter())
    act(() => {
      window.dispatchEvent(new Event('blur'))
    })
    expect(useRailOrderHold.getState().pointerIn).toBe(false)
    act(() => vi.advanceTimersByTime(ORDER_HOLD_RELEASE_MS))
    expect(useRailOrderHold.getState().lingering).toBe(false)
    remove()
  })
})
