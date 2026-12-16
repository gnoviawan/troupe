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
  railChatListRows,
  useChatArrange
} from './rail-chat-arrange'
import { useRailFolderRename } from './rail-chat-folders'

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

  it('files a chat into a folder, moves it there, and takes it back out to its place', () => {
    const sent = shared()
    const hook = renderHook(() => useChatArrange('p', cards))
    const layout = () => useSidebarLayoutStore.getState().layout
    act(() => hook.result.current('c2')?.move(1))
    act(() => hook.result.current('c3')?.fileNew())
    const folderId = Object.keys(layout()?.folders ?? {})[0]!
    expect(layout()?.folders[folderId]).toMatchObject({ projectId: 'p', name: 'New folder' })
    expect(useRailFolderRename.getState().editingId).toBe(folderId)
    act(() => hook.result.current('c1')?.file(folderId))
    expect(hook.result.current('c1')).toMatchObject({
      folderId,
      folders: [{ id: folderId, name: 'New folder' }],
      canMoveUp: false,
      canMoveDown: true
    })
    // Inside the folder, the chats keep their own order.
    expect(
      railChatListRows(cards, layout(), 'p').map((row) =>
        row.kind === 'chat' ? row.card.entry.id : `folder ${row.count}`
      )
    ).toEqual(['folder 2', 'c1', 'c3', 'c2'])
    act(() => hook.result.current('c1')?.move(1))
    expect(hook.result.current('c1')?.placed).toBe(true)
    expect(ids(orderChatCards(cards, layout(), 'p'))).toEqual(['c3', 'c1', 'c2'])
    // Out of the folder, c1 is back where it was among the unpinned.
    act(() => hook.result.current('c1')?.file(null))
    expect(hook.result.current('c1')?.folderId).toBeNull()
    expect(ids(orderChatCards(cards, layout(), 'p'))).toEqual(['c3', 'c1', 'c2'])
    expect(sent.map((op) => op.op)).toEqual([
      'moveChat',
      'addFolder',
      'fileChat',
      'fileChat',
      'moveChat',
      'fileChat'
    ])
    useRailFolderRename.getState().stop()
  })

  it('drops a chat between the rows of a folder, filing it there', () => {
    let layout = emptySidebarLayout()
    layout = applySidebarOp(layout, {
      op: 'addFolder',
      id: 'f',
      projectId: 'p',
      name: 'F',
      before: null,
      after: null
    })
    layout = applySidebarOp(layout, { op: 'fileChat', id: 'c1', folderId: 'f' })
    const chats = cards.map((c) => ({ id: c.entry.id, lastActivityAt: c.entry.lastActivityAt }))
    const ops = planChatDrop(layout, 'p', chats, 'c3', 'c1', 'before')
    expect(ops).toEqual([
      expect.objectContaining({ op: 'moveChat', id: 'c3', to: 'recent', folderId: 'f' })
    ])
    for (const op of ops ?? []) layout = applySidebarOp(layout, op)
    expect(ids(orderChatCards(cards, layout, 'p'))).toEqual(['c3', 'c1', 'c2'])
    expect(layout.chats.c3).toMatchObject({ folderId: 'f' })
  })

  it('lists folder rows between Pinned and the rest, a folded one without its chats', () => {
    let layout = emptySidebarLayout()
    layout = applySidebarOp(layout, {
      op: 'addFolder',
      id: 'f',
      projectId: 'p',
      name: 'F',
      before: null,
      after: null
    })
    layout = applySidebarOp(layout, { op: 'fileChat', id: 'c3', folderId: 'f' })
    layout = applySidebarOp(layout, {
      op: 'setPinned',
      id: 'c2',
      pinned: true,
      lower: null,
      upper: null
    })
    const shape = (list: ReturnType<typeof railChatListRows>) =>
      list.map((row) => (row.kind === 'chat' ? row.card.entry.id : `folder ${row.name}`))
    expect(shape(railChatListRows(cards, layout, 'p'))).toEqual(['c2', 'folder F', 'c3', 'c1'])
    layout = applySidebarOp(layout, {
      op: 'setCollapsed',
      target: 'folder',
      id: 'f',
      collapsed: true
    })
    expect(shape(railChatListRows(cards, layout, 'p'))).toEqual(['c2', 'folder F', 'c1'])
    // The collapsed Rail, and no layout: the chats alone.
    expect(shape(railChatListRows(cards, layout, 'p', true))).toEqual(['c1', 'c2', 'c3'])
    expect(shape(railChatListRows(cards, null, 'p'))).toEqual(['c1', 'c2', 'c3'])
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
