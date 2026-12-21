import { describe, expect, it } from 'vitest'
import { applySidebarOp, emptySidebarLayout } from './ops'
import { parseSidebarLayout } from './parse'
import {
  arrangementFromGroups,
  isProjectExpanded,
  layoutSidebarChats,
  layoutSidebarProjects,
  orderedChatIds,
  planChatMove,
  planChatPin,
  planChatPlace,
  projectArrangement,
  pruneSidebarLayout,
  sameArrangement,
  sidebarLayoutFromProjectPrefs
} from './view'

describe('isProjectExpanded', () => {
  it('shows only the open project in focus mode unless the user folded one', () => {
    let layout = applySidebarOp(emptySidebarLayout(), { op: 'placeProjects', ids: ['a', 'b'] })
    expect(isProjectExpanded(layout, 'a', 'a')).toBe(true)
    expect(isProjectExpanded(layout, 'b', 'a')).toBe(false)
    layout = applySidebarOp(layout, {
      op: 'setCollapsed',
      target: 'project',
      id: 'b',
      collapsed: false
    })
    expect(isProjectExpanded(layout, 'b', 'a')).toBe(true)
    layout = applySidebarOp(layout, {
      op: 'setCollapsed',
      target: 'project',
      id: 'a',
      collapsed: true
    })
    expect(isProjectExpanded(layout, 'a', 'a')).toBe(false)
  })

  it('shows every project without focus mode', () => {
    const layout = applySidebarOp(emptySidebarLayout(), { op: 'setFocusMode', on: false })
    expect(isProjectExpanded(layout, 'b', 'a')).toBe(true)
  })
})

describe('sidebarLayoutFromProjectPrefs', () => {
  it('keeps the device order, groups, colours and folds', () => {
    const layout = sidebarLayoutFromProjectPrefs(
      [
        { id: 'g1', name: 'Work', projectIds: ['b', 'c'], isCollapsed: true, color: 'red' },
        { id: 'g2', name: 'Home', projectIds: ['e'] }
      ],
      ['c', 'a', 'b', 'd']
    )
    expect(layout.groups).toEqual({
      g1: { name: 'Work', color: 'red', key: 'K', collapsed: true },
      g2: { name: 'Home', key: 'f' }
    })
    expect(layoutSidebarProjects(layout, ['a', 'b', 'c', 'd', 'e', 'new'])).toMatchObject({
      groups: [
        { id: 'g1', projectIds: ['c', 'b'] },
        { id: 'g2', projectIds: ['e'] }
      ],
      ungrouped: ['a', 'd', 'new']
    })
  })
})

describe('pruneSidebarLayout', () => {
  it('drops gone projects, their folders and gone chats', () => {
    let layout = applySidebarOp(emptySidebarLayout(), {
      op: 'placeProjects',
      ids: ['keep', 'gone']
    })
    layout = applySidebarOp(layout, {
      op: 'addFolder',
      id: 'f',
      projectId: 'gone',
      name: 'F',
      after: null,
      before: null
    })
    layout = applySidebarOp(layout, {
      op: 'moveChat',
      id: 'c1',
      to: 'recent',
      folderId: 'f',
      lower: null,
      upper: null
    })
    layout = applySidebarOp(layout, {
      op: 'setPinned',
      id: 'c2',
      pinned: true,
      lower: null,
      upper: null
    })
    const pruned = pruneSidebarLayout(layout, { projectIds: ['keep'], chatIds: ['c1'] })
    expect(Object.keys(pruned.projects)).toEqual(['keep'])
    expect(pruned.folders).toEqual({})
    // c1 leaves the gone folder with no place of its own: it sorts by activity again.
    expect(pruned.chats).toEqual({})
  })
})

describe('parseSidebarLayout', () => {
  it('reads anything that is not a version-1 record as empty', () => {
    for (const value of [null, 'x', [], {}, { version: 2 }]) {
      expect(parseSidebarLayout(value)).toEqual(emptySidebarLayout())
    }
  })

  it('drops entries without a valid key and invalid optional fields', () => {
    const layout = parseSidebarLayout({
      version: 1,
      focusMode: false,
      groups: {
        g: { name: 'G', key: 'V', color: 3, collapsed: 'yes' },
        bad: { name: 'B', key: 'V0' }
      },
      projects: {
        p: { groupId: 'g', key: 'a' },
        q: { groupId: '', key: 'b', collapsed: true },
        r: { key: 1 }
      },
      folders: { f: { projectId: 'p', name: 'F', key: 'V' }, x: { name: 'X', key: 'V' } },
      chats: { c: { pinKey: 'V', orderKey: '!', archivedAt: 'later' }, empty: { orderKey: 'V0' } },
      sections: { s: { showAll: true }, t: {} },
      extra: true
    })
    expect(layout).toEqual({
      version: 1,
      focusMode: false,
      groups: { g: { name: 'G', key: 'V' } },
      projects: { p: { groupId: 'g', key: 'a' }, q: { groupId: null, key: 'b', collapsed: true } },
      folders: { f: { projectId: 'p', name: 'F', key: 'V' } },
      chats: { c: { pinKey: 'V' } },
      sections: { s: { showAll: true } }
    })
  })

  it('reads back what the ops write', () => {
    const layout = applySidebarOp(
      applySidebarOp(emptySidebarLayout(), { op: 'placeProjects', ids: ['p'] }),
      { op: 'setArchived', id: 'c', archived: true, at: 5 }
    )
    expect(parseSidebarLayout(JSON.parse(JSON.stringify(layout)))).toEqual(layout)
  })
})

describe('arrangements', () => {
  const store = [
    { id: 'g2', name: 'Home', projectIds: ['c', 'gone'], isCollapsed: true },
    { id: 'g1', name: 'Work', color: 'red', projectIds: ['a', 'c'] },
    { id: 'g2', name: 'Dup', projectIds: ['b'] }
  ]

  it('reads the store: listed projects only, first group wins, the rest ungrouped in order', () => {
    expect(arrangementFromGroups(store, ['d', 'c', 'b', 'a'])).toEqual({
      groups: [
        { id: 'g2', name: 'Home', collapsed: true, projectIds: ['c'] },
        { id: 'g1', name: 'Work', color: 'red', collapsed: false, projectIds: ['a'] }
      ],
      ungrouped: ['d', 'b']
    })
  })

  it('round-trips through arrangeProjects and keeps a project fold', () => {
    const arrangement = arrangementFromGroups(store, ['d', 'c', 'b', 'a'])
    let layout = applySidebarOp(emptySidebarLayout(), { op: 'placeProjects', ids: ['a'] })
    layout = applySidebarOp(layout, {
      op: 'setCollapsed',
      target: 'project',
      id: 'a',
      collapsed: true
    })
    layout = applySidebarOp(layout, { op: 'arrangeProjects', arrangement })
    expect(sameArrangement(projectArrangement(layout, ['d', 'c', 'b', 'a']), arrangement)).toBe(
      true
    )
    expect(layout.projects.a).toMatchObject({ groupId: 'g1', collapsed: true })
    expect(layout.groups.g2).toEqual({ name: 'Home', key: 'K', collapsed: true })
  })

  it('tells a moved project apart', () => {
    const before = arrangementFromGroups([], ['a', 'b'])
    expect(sameArrangement(before, arrangementFromGroups([], ['b', 'a']))).toBe(false)
    expect(sameArrangement(before, arrangementFromGroups([], ['a', 'b']))).toBe(true)
  })
})

describe('chat pins and moves', () => {
  const chats = [
    { id: 'c1', lastActivityAt: 5_000 },
    { id: 'c2', lastActivityAt: 4_000 },
    { id: 'c3', lastActivityAt: 3_000 },
    { id: 'c4', lastActivityAt: 2_000 }
  ]
  const run = (
    layout: ReturnType<typeof emptySidebarLayout>,
    op: SidebarOp | SidebarOp[] | null
  ) => (op ? [op].flat().reduce(applySidebarOp, layout) : layout)

  it('pins at the end of the Pinned block and unpins back to its place', () => {
    let layout = emptySidebarLayout()
    layout = run(layout, planChatPin(layout, 'p', chats, 'c3', true))
    layout = run(layout, planChatPin(layout, 'p', chats, 'c1', true))
    expect(orderedChatIds(layout, 'p', chats)).toEqual(['c3', 'c1', 'c2', 'c4'])
    expect(planChatPin(layout, 'p', chats, 'c3', true)).toBeNull()
    layout = run(layout, planChatPin(layout, 'p', chats, 'c3', false))
    expect(orderedChatIds(layout, 'p', chats)).toEqual(['c1', 'c2', 'c3', 'c4'])
  })

  it('moves a chat one row inside its block and stops at the edges', () => {
    let layout = emptySidebarLayout()
    expect(planChatMove(layout, 'p', chats, 'c1', -1)).toBeNull()
    expect(planChatMove(layout, 'p', chats, 'c4', 1)).toBeNull()
    expect(planChatMove(layout, 'p', chats, 'gone', 1)).toBeNull()
    layout = run(layout, planChatMove(layout, 'p', chats, 'c3', -1))
    expect(orderedChatIds(layout, 'p', chats)).toEqual(['c1', 'c3', 'c2', 'c4'])
    layout = run(layout, planChatMove(layout, 'p', chats, 'c3', -1))
    expect(orderedChatIds(layout, 'p', chats)).toEqual(['c3', 'c1', 'c2', 'c4'])
    layout = run(layout, planChatMove(layout, 'p', chats, 'c1', 1))
    expect(orderedChatIds(layout, 'p', chats)).toEqual(['c3', 'c2', 'c1', 'c4'])
    // Newer activity still rises above a chat moved to the top.
    const later = [{ id: 'c4', lastActivityAt: 9_000 }, ...chats.slice(0, 3)]
    expect(orderedChatIds(layout, 'p', later)[0]).toBe('c4')
  })

  it('moves inside the Pinned block without leaving it', () => {
    let layout = emptySidebarLayout()
    for (const id of ['c4', 'c2', 'c3'])
      layout = run(layout, planChatPin(layout, 'p', chats, id, true))
    layout = run(layout, planChatMove(layout, 'p', chats, 'c3', -1))
    expect(orderedChatIds(layout, 'p', chats)).toEqual(['c4', 'c3', 'c2', 'c1'])
    expect(planChatMove(layout, 'p', chats, 'c2', 1)).toBeNull()
  })

  it('drops a chat into any slot of its block, between tied rows too', () => {
    // Three chats active in the same millisecond share one implied key.
    const tied = [
      { id: 'a', lastActivityAt: 5_000 },
      { id: 'b', lastActivityAt: 5_000 },
      { id: 'c', lastActivityAt: 5_000 },
      { id: 'd', lastActivityAt: 1_000 }
    ]
    let layout = emptySidebarLayout()
    expect(orderedChatIds(layout, 'p', tied)).toEqual(['a', 'b', 'c', 'd'])
    const ops = planChatPlace(layout, 'p', tied, 'd', 'recent', 1)!
    // b and c take keys of their own under a, then d lands between a and b.
    expect(ops.map((op) => ('id' in op ? op.id : ''))).toEqual(['b', 'c', 'd'])
    layout = run(layout, ops)
    expect(orderedChatIds(layout, 'p', tied)).toEqual(['a', 'd', 'b', 'c'])
    layout = run(layout, planChatMove(layout, 'p', tied, 'c', -1))
    expect(orderedChatIds(layout, 'p', tied)).toEqual(['a', 'd', 'c', 'b'])
    // A slot past the end is the end; a chat the project does not list has no plan.
    layout = run(layout, planChatPlace(layout, 'p', tied, 'a', 'recent', 99))
    expect(orderedChatIds(layout, 'p', tied)).toEqual(['d', 'c', 'b', 'a'])
    expect(planChatPlace(layout, 'p', tied, 'gone', 'recent', 0)).toBeNull()
    // The re-keyed tie stays above a chat with older activity than it.
    const older = { id: 'e', lastActivityAt: 4_000 }
    const fresh = run(
      emptySidebarLayout(),
      planChatPlace(emptySidebarLayout(), 'p', tied, 'd', 'recent', 1)
    )
    expect(orderedChatIds(fresh, 'p', [...tied, older])).toEqual(['a', 'd', 'b', 'c', 'e'])
  })

  it('drops a chat into the Pinned block, pinning it there', () => {
    let layout = emptySidebarLayout()
    for (const id of ['c4', 'c2']) layout = run(layout, planChatPin(layout, 'p', chats, id, true))
    layout = run(layout, planChatPlace(layout, 'p', chats, 'c1', 'pinned', 1))
    expect(orderedChatIds(layout, 'p', chats)).toEqual(['c4', 'c1', 'c2', 'c3'])
    layout = run(layout, planChatPlace(layout, 'p', chats, 'c1', 'recent', 0))
    expect(orderedChatIds(layout, 'p', chats)).toEqual(['c4', 'c2', 'c1', 'c3'])
  })
})

describe('the reserved id', () => {
  it('is never a table entry, read or written', () => {
    const layout = parseSidebarLayout(
      JSON.parse(
        '{"version":1,"groups":{"__proto__":{"name":"G","key":"V"}},"projects":{"p":{"groupId":"__proto__","key":"V"}}}'
      )
    )
    expect(Object.keys(layout.groups)).toEqual([])
    expect(Object.getPrototypeOf(layout.groups)).toBe(Object.prototype)
    expect(layoutSidebarProjects(layout, ['p'])).toEqual({ groups: [], ungrouped: ['p'] })
    const same = applySidebarOp(layout, { op: 'placeProjects', ids: ['x', '__proto__'] })
    expect(same).toBe(layout)
  })
})

describe('chat keys by list', () => {
  it('sorts a chat filed in another project’s folder by its place among the unpinned', () => {
    let layout = applySidebarOp(emptySidebarLayout(), {
      op: 'addFolder',
      id: 'f',
      projectId: 'q',
      name: 'Elsewhere',
      after: null,
      before: null
    })
    layout = applySidebarOp(layout, {
      op: 'moveChat',
      id: 'x',
      to: 'recent',
      folderId: null,
      lower: null,
      upper: 'B'
    })
    layout = applySidebarOp(layout, {
      op: 'moveChat',
      id: 'y',
      to: 'recent',
      folderId: null,
      lower: 'B',
      upper: null
    })
    // x keeps its unpinned place (`orderKey`) and takes a folder place of another project.
    layout = applySidebarOp(layout, {
      op: 'moveChat',
      id: 'x',
      to: 'recent',
      folderId: 'f',
      lower: 'c',
      upper: null
    })
    const chats = [
      { id: 'x', lastActivityAt: 1 },
      { id: 'y', lastActivityAt: 2 }
    ]
    expect(layout.chats.x).toMatchObject({ folderId: 'f' })
    expect(layoutSidebarChats(layout, 'p', chats).recent).toEqual(['x', 'y'])
  })
})
