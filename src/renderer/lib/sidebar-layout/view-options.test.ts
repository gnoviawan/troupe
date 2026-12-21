import { describe, expect, it } from 'vitest'
import { applySidebarOp, emptySidebarLayout } from './ops'
import { parseSidebarLayout } from './parse'
import { layoutSidebarChats } from './view'
import {
  compareNames,
  holdOrder,
  isDefaultRailView,
  matchRailShow,
  railView,
  sortChatLayout,
  sortProjectIds
} from './view-options'

describe('setView', () => {
  it('keeps only the options off their default, and Reset drops the field', () => {
    let layout = applySidebarOp(emptySidebarLayout(), {
      op: 'setView',
      projectSort: 'name',
      show: 'running'
    })
    expect(layout.view).toEqual({ projectSort: 'name', show: 'running' })
    expect(railView(layout)).toEqual({ projectSort: 'name', chatSort: 'activity', show: 'running' })
    expect(isDefaultRailView(railView(layout))).toBe(false)
    layout = applySidebarOp(layout, { op: 'setView', show: 'all' })
    expect(layout.view).toEqual({ projectSort: 'name' })
    layout = applySidebarOp(layout, {
      op: 'setView',
      projectSort: 'manual',
      chatSort: 'activity',
      show: 'all'
    })
    expect('view' in layout).toBe(false)
    expect(isDefaultRailView(railView(layout))).toBe(true)
  })

  it('returns the same record when nothing changes', () => {
    const layout = applySidebarOp(emptySidebarLayout(), { op: 'setView', chatSort: 'name' })
    expect(applySidebarOp(layout, { op: 'setView', chatSort: 'name' })).toBe(layout)
    const empty = emptySidebarLayout()
    expect(applySidebarOp(empty, { op: 'setView', projectSort: 'manual' })).toBe(empty)
  })

  it('reads unknown or absent view values as defaults', () => {
    const parsed = parseSidebarLayout({
      version: 1,
      view: { projectSort: 'activity', chatSort: 'later', show: 3 }
    })
    expect(parsed.view).toEqual({ projectSort: 'activity' })
    expect('view' in parseSidebarLayout({ version: 1, view: 'name' })).toBe(false)
    expect(railView(parseSidebarLayout({ version: 1 }))).toEqual({
      projectSort: 'manual',
      chatSort: 'activity',
      show: 'all'
    })
    expect(railView(null).projectSort).toBe('manual')
  })
})

describe('sorts', () => {
  it('compares names case-insensitively with numbers by value', () => {
    expect(compareNames('chat 2', 'chat 10')).toBe(-1)
    expect(compareNames('Alpha', 'alpha')).toBe(0)
    expect(compareNames('item9', 'Item10')).toBe(-1)
    expect(compareNames('b', 'a')).toBe(1)
  })

  it('sorts projects by activity or name, ties in the given order', () => {
    const projects = [
      { id: 'a', name: 'beta', lastActivityAt: 1 },
      { id: 'b', name: 'Alpha', lastActivityAt: 5 },
      { id: 'c', name: 'alpha', lastActivityAt: 5 }
    ]
    expect(sortProjectIds(projects, 'manual')).toEqual(['a', 'b', 'c'])
    expect(sortProjectIds(projects, 'activity')).toEqual(['b', 'c', 'a'])
    expect(sortProjectIds(projects, 'name')).toEqual(['b', 'c', 'a'])
  })

  it('sorts unpinned chats by created or title, and keeps Pinned on top', () => {
    const chats = [
      { id: 'c1', lastActivityAt: 30, title: 'zed', createdAt: 1 },
      { id: 'c2', lastActivityAt: 20, title: 'Chat 10', createdAt: 3 },
      { id: 'c3', lastActivityAt: 10, title: 'chat 9', createdAt: 2 }
    ]
    const layout = applySidebarOp(emptySidebarLayout(), {
      op: 'setPinned',
      id: 'c3',
      pinned: true,
      lower: null,
      upper: null
    })
    const base = layoutSidebarChats(layout, 'p', chats)
    expect(sortChatLayout(base, 'activity', chats)).toBe(base)
    expect(sortChatLayout(base, 'created', chats)).toMatchObject({
      pinned: ['c3'],
      recent: ['c2', 'c1']
    })
    expect(sortChatLayout(base, 'name', chats)).toMatchObject({
      pinned: ['c3'],
      recent: ['c2', 'c1']
    })
    const unpinned = layoutSidebarChats(emptySidebarLayout(), 'p', chats)
    expect(sortChatLayout(unpinned, 'name', chats).recent).toEqual(['c3', 'c2', 'c1'])
  })
})

describe('holdOrder', () => {
  it('keeps drawn rows where they were and places new ones', () => {
    expect(holdOrder(['a', 'b', 'c'], ['c', 'a', 'b'])).toEqual(['a', 'b', 'c'])
    expect(holdOrder(['a', 'b', 'c'], ['n', 'c', 'm', 'b'])).toEqual(['n', 'b', 'c', 'm'])
  })
})

describe('matchRailShow', () => {
  const chats = [
    { id: 'a', state: 'needs-you' as const },
    { id: 'b', state: 'done' as const },
    { id: 'd', state: 'idle' as const }
  ]
  it('keeps the matching chats and the open one', () => {
    expect(matchRailShow('all', chats, null)).toBeNull()
    expect(matchRailShow('needs-you', chats, 'd')).toEqual(['a', 'd'])
    expect(matchRailShow('unread', chats, null)).toEqual(['b'])
    expect(matchRailShow('running', chats, null)).toEqual([])
  })
})
