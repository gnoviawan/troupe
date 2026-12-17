import type { SidebarOp } from '@shared/types/sidebar-layout.types'
import { act, renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { applySidebarOp, emptySidebarLayout, planChatMove } from '@/lib/sidebar-layout'
import { useSidebarLayoutStore } from '@/stores/sidebar-layout-store'
import type { ChatCardData } from '../chat-cards'
import {
  archivedChatCards,
  chatDropEdge,
  chatMoveKey,
  orderChatCards,
  planChatDrop,
  useChatArrange
} from './rail-chat-arrange'

// Counts the move plans a list builds: rendering rows must build none.
vi.mock('@/lib/sidebar-layout', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/sidebar-layout')>()
  return { ...actual, planChatMove: vi.fn(actual.planChatMove) }
})

const card = (id: string, lastActivityAt: number, chainIds?: string[]): ChatCardData =>
  ({ entry: { id, title: id, lastActivityAt, chainIds } }) as unknown as ChatCardData

const cards = [card('c1', 3000), card('c2', 2000), card('c3', 1000)]
const ids = (list: ChatCardData[]) => list.map((c) => c.entry.id)

function shared(): SidebarOp[] {
  const sent: SidebarOp[] = []
  useSidebarLayoutStore.setState({
    layout: emptySidebarLayout(),
    dispatch: (op) => {
      sent.push(op)
      const layout = useSidebarLayoutStore.getState().layout
      if (!layout) return false
      useSidebarLayoutStore.setState({ layout: applySidebarOp(layout, op) })
      return true
    }
  })
  return sent
}

describe('chat arrange', () => {
  beforeEach(() => useSidebarLayoutStore.setState({ layout: null, dispatch: () => false }))

  it('keeps activity order and offers nothing without a shared layout', () => {
    expect(ids(orderChatCards(cards, null, 'p'))).toEqual(['c1', 'c2', 'c3'])
    const { result } = renderHook(() => useChatArrange('p', cards))
    expect(result.current('c1')).toBeUndefined()
  })

  it('pins, moves and resets through the shared layout', () => {
    const sent = shared()
    const hook = renderHook(() => useChatArrange('p', cards))
    const order = () => ids(orderChatCards(cards, useSidebarLayoutStore.getState().layout, 'p'))
    expect(hook.result.current('c1')).toMatchObject({ canMoveUp: false, canMoveDown: true })
    act(() => hook.result.current('c3')?.pin(true))
    expect(order()).toEqual(['c3', 'c1', 'c2'])
    expect(hook.result.current('c3')).toMatchObject({
      pinned: true,
      canMoveUp: false,
      canMoveDown: false
    })
    act(() => hook.result.current('c2')?.move(-1))
    expect(order()).toEqual(['c3', 'c2', 'c1'])
    expect(hook.result.current('c2')?.placed).toBe(true)
    act(() => hook.result.current('c2')?.reset())
    expect(order()).toEqual(['c3', 'c1', 'c2'])
    expect(sent.map((op) => op.op)).toEqual(['setPinned', 'moveChat', 'resetChatPosition'])
  })

  it('drops a dragged chat above or below another row, pinning it on a pinned row', () => {
    const sent = shared()
    const hook = renderHook(() => useChatArrange('p', cards))
    const order = () => ids(orderChatCards(cards, useSidebarLayoutStore.getState().layout, 'p'))
    expect(hook.result.current('c2')?.takes('c1')).toBe(true)
    expect(hook.result.current('c2')?.takes('c2')).toBe(false)
    expect(hook.result.current('c2')?.takes('elsewhere')).toBe(false)
    act(() => {
      hook.result.current('c1')?.drop('c3', 'before')
    })
    expect(order()).toEqual(['c3', 'c1', 'c2'])
    // Dropped back where it is: nothing is written.
    let changed = true
    act(() => {
      changed = hook.result.current('c1')?.drop('c3', 'before') ?? true
    })
    expect(changed).toBe(false)
    act(() => hook.result.current('c1')?.pin(true))
    act(() => {
      hook.result.current('c1')?.drop('c2', 'after')
    })
    expect(order()).toEqual(['c1', 'c2', 'c3'])
    expect(useSidebarLayoutStore.getState().layout?.chats.c2?.pinKey).toBeDefined()
    expect(sent.map((op) => op.op)).toEqual(['moveChat', 'setPinned', 'moveChat'])
  })

  it('plans no drop onto itself or onto a chat the project does not list', () => {
    const layout = emptySidebarLayout()
    const chats = cards.map((c) => ({ id: c.entry.id, lastActivityAt: c.entry.lastActivityAt }))
    expect(planChatDrop(layout, 'p', chats, 'c1', 'c1', 'after')).toBeNull()
    expect(planChatDrop(layout, 'p', chats, 'c1', 'gone', 'after')).toBeNull()
    expect(planChatDrop(layout, 'p', chats, 'c1', 'c2', 'before')).toBeNull()
    expect(planChatDrop(layout, 'p', chats, 'c1', 'c2', 'after')).toHaveLength(1)
  })

  it('archives a chat out of the lists and unarchives it back to its place', () => {
    const sent = shared()
    const hook = renderHook(() => useChatArrange('p', cards))
    const layout = () => useSidebarLayoutStore.getState().layout
    act(() => hook.result.current('c2')?.archive(true))
    expect(ids(orderChatCards(cards, layout(), 'p'))).toEqual(['c1', 'c3'])
    expect(ids(archivedChatCards(cards, layout(), 'p'))).toEqual(['c2'])
    expect(hook.result.current('c2')).toMatchObject({ archived: true })
    expect(hook.result.current('c2')?.takes('c1')).toBe(false)
    act(() => hook.result.current('c2')?.archive(false))
    expect(ids(orderChatCards(cards, layout(), 'p'))).toEqual(['c1', 'c2', 'c3'])
    expect(sent.map((op) => op.op)).toEqual(['setArchived', 'setArchived'])
  })

  it('reads the half of the row the pointer is over', () => {
    expect(chatDropEdge(104, { top: 100, height: 28 })).toBe('before')
    expect(chatDropEdge(120, { top: 100, height: 28 })).toBe('after')
  })

  it('keeps the place of a chat an agent switch moved to a new session', () => {
    const sent = shared()
    const before = renderHook(() => useChatArrange('p', cards))
    act(() => before.result.current('c3')?.pin(true))
    // The switch folds c3 into session c4: one row, keyed by the newest session.
    const switched = [card('c1', 3000), card('c2', 2000), card('c4', 4000, ['c3', 'c4'])]
    const layout = () => useSidebarLayoutStore.getState().layout
    expect(ids(orderChatCards(switched, layout(), 'p'))).toEqual(['c4', 'c1', 'c2'])
    const after = renderHook(() => useChatArrange('p', switched))
    expect(after.result.current('c4')).toMatchObject({ pinned: true, canMoveDown: false })
    act(() => after.result.current('c4')?.pin(false))
    expect(sent.at(-1)).toMatchObject({ op: 'setPinned', id: 'c3', pinned: false })
    expect(ids(orderChatCards(switched, layout(), 'p'))).toEqual(['c4', 'c1', 'c2'])
    // Unpinning left c3 no entry, so a new pin goes under the row's own id.
    after.rerender()
    act(() => after.result.current('c4')?.pin(true))
    expect(sent.at(-1)).toMatchObject({ op: 'setPinned', id: 'c4', pinned: true })
    after.rerender()
    expect(after.result.current('c4')?.pinned).toBe(true)
  })

  it('tells which rows can move without building a move plan', () => {
    shared()
    const many = [5, 4, 3, 2, 1].map((n) => card(`c${6 - n}`, n * 1000))
    const first = renderHook(() => useChatArrange('p', many))
    act(() => first.result.current('c4')?.pin(true))
    first.rerender()
    act(() => first.result.current('c2')?.pin(true))
    const layout = useSidebarLayoutStore.getState().layout!
    const chats = many.map((c) => ({ id: c.entry.id, lastActivityAt: c.entry.lastActivityAt }))
    const expected = many.map((c) => ({
      canMoveUp: planChatMove(layout, 'p', chats, c.entry.id, -1) !== null,
      canMoveDown: planChatMove(layout, 'p', chats, c.entry.id, 1) !== null
    }))
    vi.mocked(planChatMove).mockClear()
    const { result } = renderHook(() => useChatArrange('p', many))
    expect(
      many.map((c) => {
        const arrange = result.current(c.entry.id)
        return { canMoveUp: arrange?.canMoveUp, canMoveDown: arrange?.canMoveDown }
      })
    ).toEqual(expected)
    expect(planChatMove).not.toHaveBeenCalled()
    act(() => result.current('c5')?.move(-1))
    expect(planChatMove).toHaveBeenCalledTimes(1)
  })

  it('reads Alt+Up and Alt+Down as moves', () => {
    expect(chatMoveKey({ altKey: true, key: 'ArrowUp' })).toBe(-1)
    expect(chatMoveKey({ altKey: true, key: 'ArrowDown' })).toBe(1)
    expect(chatMoveKey({ altKey: false, key: 'ArrowUp' })).toBeNull()
    expect(chatMoveKey({ altKey: true, key: 'Enter' })).toBeNull()
    expect(chatMoveKey({ altKey: true, shiftKey: true, key: 'ArrowUp' })).toBeNull()
    expect(chatMoveKey({ altKey: true, ctrlKey: true, key: 'ArrowDown' })).toBeNull()
    expect(chatMoveKey({ altKey: true, metaKey: true, key: 'ArrowUp' })).toBeNull()
  })
})
