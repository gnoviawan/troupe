import type { SidebarOp } from '@shared/types/sidebar-layout.types'
import { act, renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it } from 'vitest'
import { applySidebarOp, emptySidebarLayout } from '@/lib/sidebar-layout'
import { useSidebarLayoutStore } from '@/stores/sidebar-layout-store'
import type { ChatCardData } from '../chat-cards'
import { chatMoveKey, orderChatCards, useChatArrange } from './rail-chat-arrange'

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

  it('reads Alt+Up and Alt+Down as moves', () => {
    expect(chatMoveKey({ altKey: true, key: 'ArrowUp' })).toBe(-1)
    expect(chatMoveKey({ altKey: true, key: 'ArrowDown' })).toBe(1)
    expect(chatMoveKey({ altKey: false, key: 'ArrowUp' })).toBeNull()
    expect(chatMoveKey({ altKey: true, key: 'Enter' })).toBeNull()
  })
})
