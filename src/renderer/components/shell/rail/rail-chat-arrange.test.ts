import type { SidebarOp } from '@shared/types/sidebar-layout.types'
import { act, renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it } from 'vitest'
import { applySidebarOp, emptySidebarLayout } from '@/lib/sidebar-layout'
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

const card = (id: string, lastActivityAt: number): ChatCardData =>
  ({ entry: { id, title: id, lastActivityAt } }) as unknown as ChatCardData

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

  it('reads Alt+Up and Alt+Down as moves', () => {
    expect(chatMoveKey({ altKey: true, key: 'ArrowUp' })).toBe(-1)
    expect(chatMoveKey({ altKey: true, key: 'ArrowDown' })).toBe(1)
    expect(chatMoveKey({ altKey: false, key: 'ArrowUp' })).toBeNull()
    expect(chatMoveKey({ altKey: true, key: 'Enter' })).toBeNull()
  })
})
