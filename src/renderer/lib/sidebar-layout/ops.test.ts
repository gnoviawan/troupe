import type { SidebarLayoutRecord, SidebarOp } from '@shared/types/sidebar-layout.types'
import { describe, expect, it } from 'vitest'
import { applySidebarOp, emptySidebarLayout } from './ops'
import { chatDropBounds, layoutSidebarChats, layoutSidebarProjects } from './view'

const apply = (layout: SidebarLayoutRecord, ...ops: SidebarOp[]) =>
  ops.reduce(applySidebarOp, layout)

const groupsOf = (layout: SidebarLayoutRecord) =>
  layoutSidebarProjects(layout, []).groups.map(({ id }) => id)

describe('applySidebarOp: groups and projects', () => {
  it('adds and moves groups by their neighbours', () => {
    let layout = apply(
      emptySidebarLayout(),
      { op: 'addGroup', id: 'a', name: 'A', after: null, before: null },
      { op: 'addGroup', id: 'b', name: 'B', after: 'a', before: null },
      { op: 'addGroup', id: 'c', name: 'C', after: null, before: 'a' }
    )
    expect(groupsOf(layout)).toEqual(['c', 'a', 'b'])
    layout = applySidebarOp(layout, { op: 'moveGroup', id: 'c', after: 'b', before: null })
    expect(groupsOf(layout)).toEqual(['a', 'b', 'c'])
    layout = applySidebarOp(layout, { op: 'moveGroup', id: 'b', after: null, before: 'a' })
    expect(groupsOf(layout)).toEqual(['b', 'a', 'c'])
  })

  it('does not change its input and ignores ops on missing ids', () => {
    const layout = emptySidebarLayout()
    const before = structuredClone(layout)
    applySidebarOp(layout, { op: 'addGroup', id: 'a', name: 'A', after: null, before: null })
    expect(layout).toEqual(before)
    expect(applySidebarOp(layout, { op: 'moveGroup', id: 'x', after: null, before: null })).toBe(
      layout
    )
    expect(applySidebarOp(layout, { op: 'removeFolder', id: 'x' })).toBe(layout)
  })

  it('places unknown projects last, moves them into groups and back', () => {
    let layout = apply(
      emptySidebarLayout(),
      { op: 'addGroup', id: 'g', name: 'G', after: null, before: null },
      { op: 'placeProjects', ids: ['p1', 'p2', 'p3'] },
      { op: 'moveProject', id: 'p3', groupId: 'g', after: null, before: null },
      { op: 'moveProject', id: 'p1', groupId: 'g', after: 'p3', before: null }
    )
    expect(layoutSidebarProjects(layout, ['p1', 'p2', 'p3', 'p4'])).toMatchObject({
      groups: [{ id: 'g', projectIds: ['p3', 'p1'] }],
      ungrouped: ['p2', 'p4']
    })
    layout = applySidebarOp(layout, {
      op: 'moveProject',
      id: 'p1',
      groupId: null,
      after: null,
      before: 'p2'
    })
    expect(layoutSidebarProjects(layout, ['p1', 'p2', 'p3']).ungrouped).toEqual(['p1', 'p2'])
  })

  it('lands a project under its upper neighbour when the bounds crossed', () => {
    let layout = applySidebarOp(emptySidebarLayout(), {
      op: 'placeProjects',
      ids: ['a', 'b', 'c', 'd']
    })
    // "Under c, above a": a is above c now, so it lands right under c.
    layout = applySidebarOp(layout, {
      op: 'moveProject',
      id: 'd',
      groupId: null,
      after: 'c',
      before: 'a'
    })
    expect(layoutSidebarProjects(layout, ['a', 'b', 'c', 'd']).ungrouped).toEqual([
      'a',
      'b',
      'c',
      'd'
    ])
    layout = applySidebarOp(layout, {
      op: 'moveProject',
      id: 'a',
      groupId: null,
      after: 'b',
      before: 'a'
    })
    expect(layoutSidebarProjects(layout, ['a', 'b', 'c', 'd']).ungrouped).toEqual([
      'b',
      'a',
      'c',
      'd'
    ])
  })

  it('ungroups a removed group after the ungrouped projects, in group order', () => {
    const layout = apply(
      emptySidebarLayout(),
      { op: 'addGroup', id: 'g', name: 'G', after: null, before: null },
      { op: 'placeProjects', ids: ['u', 'x', 'y'] },
      { op: 'moveProject', id: 'y', groupId: 'g', after: null, before: null },
      { op: 'moveProject', id: 'x', groupId: 'g', after: 'y', before: null },
      { op: 'removeGroup', id: 'g' }
    )
    expect(layout.groups).toEqual({})
    expect(layoutSidebarProjects(layout, ['u', 'x', 'y']).ungrouped).toEqual(['u', 'y', 'x'])
  })

  it('forgets a project with its folders, and those folders leave their chats', () => {
    const layout = apply(
      emptySidebarLayout(),
      { op: 'placeProjects', ids: ['p'] },
      { op: 'addFolder', id: 'f', projectId: 'p', name: 'F', after: null, before: null },
      { op: 'moveChat', id: 'c', to: 'recent', folderId: 'f', lower: null, upper: null },
      { op: 'forgetProject', id: 'p' }
    )
    expect(layout.projects).toEqual({})
    expect(layout.folders).toEqual({})
    // The chat had no place of its own outside the folder: nothing is left to hold.
    expect(layout.chats).toEqual({})
  })
})

describe('applySidebarOp: chats', () => {
  const chats = [
    { id: 'new', lastActivityAt: 3_000 },
    { id: 'mid', lastActivityAt: 2_000 },
    { id: 'old', lastActivityAt: 1_000 }
  ]

  it('pins, orders the pinned block and unpins', () => {
    let layout = apply(
      emptySidebarLayout(),
      { op: 'setPinned', id: 'old', pinned: true, lower: null, upper: null },
      { op: 'setPinned', id: 'new', pinned: true, lower: 'V', upper: null }
    )
    expect(layoutSidebarChats(layout, 'p', chats)).toMatchObject({
      pinned: ['old', 'new'],
      recent: ['mid']
    })
    layout = applySidebarOp(layout, {
      op: 'setPinned',
      id: 'old',
      pinned: false,
      lower: null,
      upper: null
    })
    expect(layout.chats.old).toBeUndefined()
    expect(layoutSidebarChats(layout, 'p', chats).recent).toEqual(['mid', 'old'])
  })

  it('keeps a moved chat in place while others get newer activity', () => {
    // Drop "old" at the top of the list.
    const rows = chats.filter((chat) => chat.id !== 'old')
    let layout = applySidebarOp(emptySidebarLayout(), {
      op: 'moveChat',
      id: 'old',
      to: 'recent',
      folderId: null,
      ...chatDropBounds(emptySidebarLayout(), rows, 0)
    })
    const placed = layout.chats.old!.orderKey!
    expect(layoutSidebarChats(layout, 'p', chats).recent).toEqual(['old', 'new', 'mid'])
    // "mid" gets newer activity: it rises above "old", which keeps its key and its place over "new".
    const later = [
      { id: 'mid', lastActivityAt: 4_000 },
      ...chats.filter((chat) => chat.id !== 'mid')
    ]
    expect(layoutSidebarChats(layout, 'p', later).recent).toEqual(['mid', 'old', 'new'])
    expect(layout.chats.old!.orderKey).toBe(placed)
    layout = applySidebarOp(layout, { op: 'resetChatPosition', id: 'old' })
    expect(layout.chats).toEqual({})
  })

  it('drops a chat between two rows and at the bottom', () => {
    const rows = chats.filter((chat) => chat.id !== 'new')
    const between = applySidebarOp(emptySidebarLayout(), {
      op: 'moveChat',
      id: 'new',
      to: 'recent',
      folderId: null,
      ...chatDropBounds(emptySidebarLayout(), rows, 1)
    })
    expect(layoutSidebarChats(between, 'p', chats).recent).toEqual(['mid', 'new', 'old'])
    const bottom = applySidebarOp(emptySidebarLayout(), {
      op: 'moveChat',
      id: 'new',
      to: 'recent',
      folderId: null,
      ...chatDropBounds(emptySidebarLayout(), rows, 9)
    })
    expect(layoutSidebarChats(bottom, 'p', chats).recent).toEqual(['mid', 'old', 'new'])
    expect(chatDropBounds(emptySidebarLayout(), [], 0)).toEqual({ lower: null, upper: null })
  })

  it('moves chats into folders, and a removed folder releases them', () => {
    let layout = apply(
      emptySidebarLayout(),
      { op: 'addFolder', id: 'f', projectId: 'p', name: 'Release', after: null, before: null },
      { op: 'moveChat', id: 'mid', to: 'recent', folderId: 'f', lower: null, upper: null }
    )
    expect(layoutSidebarChats(layout, 'p', chats)).toMatchObject({
      folders: [{ id: 'f', chatIds: ['mid'] }],
      recent: ['new', 'old']
    })
    // Another project does not list the folder.
    expect(layoutSidebarChats(layout, 'q', chats).folders).toEqual([])
    layout = applySidebarOp(layout, { op: 'removeFolder', id: 'f' })
    // No manual place before the folder: it sorts by its activity again.
    expect(layout.chats.mid).toBeUndefined()
    expect(layoutSidebarChats(layout, 'p', chats).recent).toEqual(['new', 'mid', 'old'])
  })

  it("keeps a chat's place among the unpinned while it sits in a folder", () => {
    let layout = apply(
      emptySidebarLayout(),
      { op: 'addFolder', id: 'f', projectId: 'p', name: 'Release', after: null, before: null },
      // `old` placed at the top of the unpinned, then filed.
      { op: 'moveChat', id: 'old', to: 'recent', folderId: null, lower: null, upper: 'V' },
      { op: 'moveChat', id: 'old', to: 'recent', folderId: 'f', lower: null, upper: null }
    )
    expect(layout.chats.old).toMatchObject({ folderId: 'f', folderKey: 'V' })
    // Reset in the folder clears the folder place only.
    layout = applySidebarOp(layout, { op: 'resetChatPosition', id: 'old' })
    expect(layout.chats.old?.folderKey).toBeUndefined()
    expect(layout.chats.old?.orderKey).toBeDefined()
    layout = applySidebarOp(layout, { op: 'removeFolder', id: 'f' })
    expect(layoutSidebarChats(layout, 'p', chats).recent).toEqual(['old', 'new', 'mid'])
  })

  it('leaves a chat where it is when its destination folder is gone', () => {
    const layout = apply(
      emptySidebarLayout(),
      { op: 'addFolder', id: 'g', projectId: 'p', name: 'From', after: null, before: null },
      { op: 'moveChat', id: 'old', to: 'recent', folderId: 'g', lower: null, upper: null }
    )
    // Another device removed `f` before this retried drop landed: no Recent move instead.
    const moved = applySidebarOp(layout, {
      op: 'moveChat',
      id: 'old',
      to: 'recent',
      folderId: 'f',
      lower: null,
      upper: 'V'
    })
    expect(moved).toBe(layout)
    expect(moved.chats.old).toEqual({ folderId: 'g', folderKey: 'V' })
    // An explicit move out of folders still lands in Recent.
    const out = applySidebarOp(layout, {
      op: 'moveChat',
      id: 'old',
      to: 'recent',
      folderId: null,
      lower: null,
      upper: 'V'
    })
    expect(out.chats.old?.folderId).toBeUndefined()
    expect(out.chats.old?.orderKey).toBeDefined()
  })

  it('archives and restores, newest archive first in the shelf', () => {
    let layout = apply(
      emptySidebarLayout(),
      { op: 'setPinned', id: 'new', pinned: true, lower: null, upper: null },
      { op: 'setArchived', id: 'new', archived: true, at: 10 },
      { op: 'setArchived', id: 'old', archived: true, at: 20 }
    )
    expect(layoutSidebarChats(layout, 'p', chats)).toMatchObject({
      pinned: [],
      recent: ['mid'],
      archived: ['old', 'new']
    })
    layout = applySidebarOp(layout, { op: 'setArchived', id: 'new', archived: false, at: 30 })
    expect(layoutSidebarChats(layout, 'p', chats).pinned).toEqual(['new'])
    expect(applySidebarOp(layout, { op: 'setArchived', id: 'mid', archived: false, at: 0 })).toBe(
      layout
    )
  })
})

describe('applySidebarOp: folds', () => {
  it('folds groups, projects, folders and sections, and toggles focus mode', () => {
    const layout = apply(
      emptySidebarLayout(),
      { op: 'addGroup', id: 'g', name: 'G', after: null, before: null },
      { op: 'placeProjects', ids: ['p'] },
      { op: 'setCollapsed', target: 'group', id: 'g', collapsed: true },
      { op: 'setCollapsed', target: 'project', id: 'p', collapsed: false },
      { op: 'setCollapsed', target: 'folder', id: 'missing', collapsed: true },
      { op: 'setCollapsed', target: 'section', id: 'quick-chats', collapsed: true },
      { op: 'setShowAll', section: 'project:p', showAll: true },
      { op: 'setFocusMode', on: false }
    )
    expect(layout.groups.g!.collapsed).toBe(true)
    expect(layout.projects.p!.collapsed).toBe(false)
    expect(layout.folders).toEqual({})
    expect(layout.sections).toEqual({
      'quick-chats': { collapsed: true },
      'project:p': { showAll: true }
    })
    expect(layout.focusMode).toBe(false)
  })
})

describe('applySidebarOp: collapse all, expand all, focus mode', () => {
  it('folds and unfolds placed projects, and focus mode drops their folds', () => {
    let layout = applySidebarOp(emptySidebarLayout(), { op: 'placeProjects', ids: ['a', 'b'] })
    layout = applySidebarOp(layout, {
      op: 'foldProjects',
      ids: ['a', 'b', 'gone'],
      collapsed: true
    })
    expect(layout.projects.a!.collapsed).toBe(true)
    // A project with no entry gets one with its fold and no place.
    expect(layout.projects.gone).toEqual({ groupId: null, collapsed: true })
    // Dropping a fold places nothing.
    expect(
      applySidebarOp(layout, { op: 'foldProjects', ids: ['never'], collapsed: null }).projects.never
    ).toBeUndefined()
    expect(applySidebarOp(layout, { op: 'foldProjects', ids: ['a'], collapsed: true })).toBe(layout)
    layout = applySidebarOp(layout, { op: 'foldProjects', ids: ['b'], collapsed: null })
    expect(layout.projects.b!.collapsed).toBeUndefined()
    layout = applySidebarOp(layout, { op: 'setFocusMode', on: true })
    expect(layout.projects.a!.collapsed).toBeUndefined()
    expect(applySidebarOp(layout, { op: 'setFocusMode', on: true })).toBe(layout)
    // The entry that held only a fold went with it.
    expect(layout.projects.gone).toBeUndefined()
  })

  it('keeps the project order when an unplaced project is folded', () => {
    const order = ['a', 'b', 'c']
    let layout = applySidebarOp(emptySidebarLayout(), {
      op: 'foldProjects',
      ids: ['b'],
      collapsed: true
    })
    expect(layoutSidebarProjects(layout, order).ungrouped).toEqual(['a', 'b', 'c'])
    // Placing it later keeps its fold; dropping the fold of an unplaced project drops its entry.
    expect(applySidebarOp(layout, { op: 'placeProjects', ids: ['b'] }).projects.b).toMatchObject({
      collapsed: true,
      key: expect.any(String)
    })
    layout = applySidebarOp(layout, { op: 'foldProjects', ids: ['b'], collapsed: null })
    expect(layout.projects).toEqual({})
    // A placed project keeps its key.
    layout = applySidebarOp(emptySidebarLayout(), { op: 'placeProjects', ids: ['c'] })
    const key = layout.projects.c!.key
    layout = applySidebarOp(layout, { op: 'foldProjects', ids: ['c', 'b'], collapsed: true })
    expect(layout.projects.c).toEqual({ groupId: null, key, collapsed: true })
    expect(layoutSidebarProjects(layout, order).ungrouped).toEqual(['c', 'a', 'b'])
  })
})

describe('applySidebarOp: ids', () => {
  it('allows `__proto__` as a name but not as an id', () => {
    const layout = apply(
      emptySidebarLayout(),
      { op: 'addGroup', id: 'g', name: '__proto__', after: null, before: null },
      { op: 'addGroup', id: '__proto__', name: 'G', after: null, before: null }
    )
    expect(Object.keys(layout.groups)).toEqual(['g'])
    expect(layout.groups.g?.name).toBe('__proto__')
  })

  it('treats inherited names as missing entries, and own ones as entries', () => {
    const empty = emptySidebarLayout()
    for (const op of [
      { op: 'updateGroup', id: 'toString', name: 'X' },
      { op: 'moveGroup', id: 'constructor', after: null, before: null },
      { op: 'updateFolder', id: 'toString', name: 'X' },
      { op: 'moveFolder', id: 'valueOf', after: null, before: null },
      { op: 'setCollapsed', target: 'group', id: 'constructor', collapsed: true },
      { op: 'setCollapsed', target: 'project', id: 'toString', collapsed: true }
    ] as SidebarOp[]) {
      expect(applySidebarOp(empty, op)).toBe(empty)
    }
    expect(({} as { collapsed?: boolean }).constructor).toBe(Object)
    const owned = apply(
      empty,
      { op: 'addGroup', id: 'toString', name: 'T', after: null, before: null },
      { op: 'updateGroup', id: 'toString', name: 'Tools' }
    )
    expect(owned.groups.toString?.name).toBe('Tools')
  })
})
