import {
  applySidebarOp,
  arrangementFromGroups,
  chatDropBounds,
  chatMoveBlocks,
  compareNames,
  emptySidebarLayout,
  holdOrder,
  impliedKey,
  isProjectExpanded,
  keyBetween,
  layoutSidebarChats,
  layoutSidebarProjects,
  matchRailFilter,
  matchRailShow,
  normalizeRailFilter,
  orderedChatIds,
  parseSidebarLayout,
  planChatMove,
  planChatPin,
  planChatPlace,
  projectArrangement,
  pruneSidebarLayout,
  railView,
  type SidebarChat,
  type SortableChat,
  type SortableProject,
  sidebarLayoutFromProjectPrefs,
  sortChatLayout,
  sortProjectIds,
  spreadKeys
} from '../../../../src/renderer/lib/sidebar-layout'
import type {
  SidebarChatSort,
  SidebarLayoutRecord,
  SidebarOp,
  SidebarProjectSort,
  SidebarShow
} from '../../../../src/shared/types/sidebar-layout.types'
import type { Scenario, StoreRecorder, VectorEvent } from '../record'

/**
 * The Rail's shared layout model (issue #2957). Its state is the
 * `sidebar/layout` record; `apply` runs one op, `parse`, `prune` and
 * `fromProjectPrefs` replace the record, and the queries read it the way the
 * Rail lists it. `model::sidebar_layout` replays these.
 */

const op = (value: SidebarOp): VectorEvent => ({ action: 'apply', args: [value] })
const ev = (action: string, ...args: unknown[]): VectorEvent => ({ action, args })
const q = (action: string, ...args: unknown[]): VectorEvent & { query: true } => ({
  action,
  args,
  query: true
})

const chats: SidebarChat[] = [
  { id: 'c1', lastActivityAt: 1_700_000_005_000 },
  { id: 'c2', lastActivityAt: 1_700_000_004_000 },
  { id: 'c3', lastActivityAt: 1_700_000_003_000 },
  { id: 'c4', lastActivityAt: 1_700_000_002_000 },
  { id: 'c5', lastActivityAt: 1_700_000_001_000 }
]
/** Three chats active in the same millisecond: one implied key between them. */
const tied: SidebarChat[] = [
  { id: 'a', lastActivityAt: 1_700_000_005_000 },
  { id: 'b', lastActivityAt: 1_700_000_005_000 },
  { id: 'c', lastActivityAt: 1_700_000_005_000 },
  { id: 'd', lastActivityAt: 1_700_000_001_000 }
]
const rowsWithout = (id: string) => chats.filter((chat) => chat.id !== id)
/** Chats in the order given: rows as the Rail shows them after a move. */
const rows = (...ids: string[]) => ids.map((id) => chats.find((chat) => chat.id === id)!)
/** Where the Rail drops `c4` at the top of the untouched list. */
const topBounds = chatDropBounds(emptySidebarLayout(), rowsWithout('c4'), 0)
/** A chat newer than every other: it rises above chats with no manual place. */
const newer: SidebarChat = { id: 'c6', lastActivityAt: 1_700_000_006_000 }
/** Chats with the titles and creation times the chat sorts read. */
const titled: (SidebarChat & SortableChat)[] = [
  { id: 'c1', lastActivityAt: 1_700_000_005_000, title: 'chat 10', createdAt: 300 },
  { id: 'c2', lastActivityAt: 1_700_000_004_000, title: 'Chat 2', createdAt: 500 },
  { id: 'c3', lastActivityAt: 1_700_000_003_000, title: 'alpha', createdAt: 100 },
  { id: 'c4', lastActivityAt: 1_700_000_002_000, title: 'Beta', createdAt: 500 },
  { id: 'c5', lastActivityAt: 1_700_000_001_000, title: 'chat 2', createdAt: 200 }
]
/** Project names the name sort must order alike on both clients (ASCII). */
const named: SortableProject[] = [
  { id: 'p1', name: 'project 10', lastActivityAt: 30 },
  { id: 'p2', name: 'Project 9', lastActivityAt: 0 },
  { id: 'p3', name: 'api', lastActivityAt: 30 },
  { id: 'p4', name: 'API', lastActivityAt: 50 },
  { id: 'p5', name: 'my_app', lastActivityAt: 10 },
  { id: 'p6', name: 'my app', lastActivityAt: 20 },
  { id: 'p7', name: 'Zeta', lastActivityAt: 40 },
  { id: 'p8', name: 'v01', lastActivityAt: 0 },
  { id: 'p9', name: 'v1', lastActivityAt: 0 },
  { id: 'p10', name: 'web-2', lastActivityAt: 0 },
  { id: 'p11', name: 'web', lastActivityAt: 0 }
]

export const sidebarLayoutScenarios: Scenario[] = [
  {
    name: 'order_keys',
    steps: [
      q('keyBetween', null, null),
      q('keyBetween', null, 'V'),
      q('keyBetween', 'V', null),
      q('keyBetween', 'V', 'W'),
      q('keyBetween', 'Vz', 'W'),
      q('keyBetween', 'V', 'V1'),
      q('keyBetween', 'z', null),
      q('keyBetween', null, '1'),
      q('keyBetween', 'a0V', 'a1'),
      q('keyBetween', 'zzzzzzzzV', null),
      q('keyBetween', 'W', 'V'),
      q('keyBetween', 'V0', null),
      q('spreadKeys', 0),
      q('spreadKeys', 1),
      q('spreadKeys', 5),
      q('spreadKeys', 61),
      q('spreadKeys', 62),
      q('spreadKeys', 70),
      q('impliedKey', 0),
      q('impliedKey', -3),
      q('impliedKey', 1_700_000_000_000.7),
      q('impliedKey', 1e20)
    ]
  },
  {
    name: 'groups_and_projects',
    steps: [
      op({ op: 'addGroup', id: 'g1', name: 'Work', color: 'red', after: null, before: null }),
      op({ op: 'addGroup', id: 'g2', name: 'Home', after: 'g1', before: null }),
      op({ op: 'addGroup', id: 'g3', name: 'Side', after: null, before: 'g1' }),
      op({ op: 'addGroup', id: 'g1', name: 'Again', after: null, before: null }),
      op({ op: 'placeProjects', ids: ['a', 'b', 'c', 'd', 'e'] }),
      op({ op: 'placeProjects', ids: ['a', 'f'] }),
      op({ op: 'moveProject', id: 'c', groupId: 'g1', after: null, before: null }),
      op({ op: 'moveProject', id: 'a', groupId: 'g1', after: 'c', before: null }),
      op({ op: 'moveProject', id: 'e', groupId: 'g1', after: null, before: 'c' }),
      op({ op: 'moveProject', id: 'b', groupId: 'missing', after: null, before: 'd' }),
      op({ op: 'moveProject', id: 'f', groupId: null, after: 'd', before: 'b' }),
      q('layoutProjects', ['a', 'b', 'c', 'd', 'e', 'f', 'new']),
      op({ op: 'moveGroup', id: 'g3', after: 'g2', before: null }),
      op({ op: 'moveGroup', id: 'gone', after: null, before: null }),
      op({ op: 'updateGroup', id: 'g2', name: 'House', color: 'green' }),
      op({ op: 'updateGroup', id: 'gone', name: 'X' }),
      op({ op: 'removeGroup', id: 'g1' }),
      q('layoutProjects', ['a', 'b', 'c', 'd', 'e', 'f']),
      op({ op: 'forgetProject', id: 'd' }),
      op({ op: 'forgetProject', id: 'd' })
    ]
  },
  {
    name: 'folds_and_focus',
    steps: [
      op({ op: 'placeProjects', ids: ['a', 'b'] }),
      op({ op: 'addGroup', id: 'g', name: 'G', after: null, before: null }),
      q('isExpanded', 'a', 'a'),
      q('isExpanded', 'b', 'a'),
      q('isExpanded', 'b', null),
      op({ op: 'setCollapsed', target: 'project', id: 'b', collapsed: false }),
      op({ op: 'setCollapsed', target: 'project', id: 'a', collapsed: true }),
      op({ op: 'setCollapsed', target: 'project', id: 'zz', collapsed: true }),
      op({ op: 'setCollapsed', target: 'group', id: 'g', collapsed: true }),
      op({ op: 'setCollapsed', target: 'folder', id: 'f', collapsed: true }),
      op({ op: 'setCollapsed', target: 'section', id: 'quick-chats', collapsed: true }),
      op({ op: 'setShowAll', section: 'quick-chats', showAll: true }),
      q('isExpanded', 'a', 'a'),
      q('isExpanded', 'b', 'a'),
      op({ op: 'setFocusMode', on: false }),
      op({ op: 'setFocusMode', on: false }),
      q('isExpanded', 'c', 'a'),
      op({ op: 'foldProjects', ids: ['a', 'b', 'missing'], collapsed: true }),
      q('isExpanded', 'b', 'a'),
      op({ op: 'foldProjects', ids: ['a'], collapsed: false }),
      op({ op: 'foldProjects', ids: ['a'], collapsed: false }),
      op({ op: 'foldProjects', ids: ['b'], collapsed: null }),
      q('isExpanded', 'b', 'a'),
      // Folding unplaced projects gives them no place: they list where they did.
      op({ op: 'foldProjects', ids: ['n2', 'n1'], collapsed: true }),
      q('layoutProjects', ['a', 'b', 'n1', 'n2', 'n3']),
      // Placing one later keeps its fold; dropping the fold of an unplaced one drops its entry.
      op({ op: 'placeProjects', ids: ['n2'] }),
      q('layoutProjects', ['a', 'b', 'n1', 'n2', 'n3']),
      op({ op: 'foldProjects', ids: ['missing'], collapsed: null }),
      op({ op: 'setFocusMode', on: true }),
      q('isExpanded', 'a', 'b'),
      q('isExpanded', 'b', 'b'),
      op({ op: 'setFocusMode', on: true })
    ]
  },
  {
    name: 'chats_pins_moves_folders_archive',
    steps: [
      q('layoutChats', 'p', chats),
      q('dropBounds', rowsWithout('c4'), 0),
      op({ op: 'moveChat', id: 'c4', to: 'recent', folderId: null, ...topBounds }),
      // c4 now shows first.
      q('layoutChats', 'p', chats),
      // Between c2 and c3 as shown: [c4, c2, c3, c5] without the dragged c1.
      q('dropBounds', rows('c4', 'c2', 'c3', 'c5'), 2),
      q('dropBounds', rows('c4', 'c2', 'c3', 'c5'), 99),
      // Crossed bounds (another device moved a neighbour): the chat lands right under `lower`.
      op({
        op: 'moveChat',
        id: 'c1',
        to: 'recent',
        folderId: null,
        lower: 'eFNBmUpnV',
        upper: 'eFNBmUpmV'
      }),
      q('layoutChats', 'p', chats),
      q('dropBounds', [], 0),
      op({ op: 'setPinned', id: 'c3', pinned: true, lower: null, upper: null }),
      op({ op: 'setPinned', id: 'c5', pinned: true, lower: 'V', upper: null }),
      op({ op: 'moveChat', id: 'c5', to: 'pinned', folderId: null, lower: null, upper: 'V' }),
      op({ op: 'setPinned', id: 'c2', pinned: false, lower: null, upper: null }),
      op({ op: 'setPinned', id: 'c2', pinned: true, lower: 'V0', upper: '!' }),
      op({ op: 'setPinned', id: 'c2', pinned: false, lower: null, upper: null }),
      op({ op: 'addFolder', id: 'f1', projectId: 'p', name: 'Release', after: null, before: null }),
      op({
        op: 'addFolder',
        id: 'f2',
        projectId: 'p',
        name: 'Ideas',
        color: 'blue',
        after: null,
        before: 'f1'
      }),
      op({ op: 'addFolder', id: 'f3', projectId: 'q', name: 'Other', after: null, before: null }),
      op({ op: 'moveFolder', id: 'f2', after: 'f1', before: null }),
      op({ op: 'updateFolder', id: 'f1', name: 'Releases', color: 'red' }),
      op({ op: 'moveChat', id: 'c1', to: 'recent', folderId: 'f1', lower: null, upper: null }),
      op({ op: 'moveChat', id: 'c4', to: 'recent', folderId: 'f1', lower: null, upper: null }),
      op({ op: 'resetChatPosition', id: 'c4' }),
      op({ op: 'moveChat', id: 'c2', to: 'recent', folderId: 'f3', lower: null, upper: null }),
      // A folder that is gone by now: c3 stays where it is, no Recent move.
      op({ op: 'moveChat', id: 'c3', to: 'recent', folderId: 'gone', lower: 'W', upper: 'V' }),
      q('layoutChats', 'p', chats),
      q('chatMoveBlocks', 'p', chats),
      op({ op: 'setArchived', id: 'c5', archived: true, at: 100 }),
      op({ op: 'setArchived', id: 'c4', archived: true, at: 200 }),
      op({ op: 'setArchived', id: 'c1', archived: false, at: 300 }),
      q('layoutChats', 'p', chats),
      op({ op: 'resetChatPosition', id: 'c3' }),
      op({ op: 'resetChatPosition', id: 'c3' }),
      op({ op: 'removeFolder', id: 'f1' }),
      op({ op: 'setArchived', id: 'c5', archived: false, at: 400 }),
      op({ op: 'forgetChat', id: 'c4' }),
      op({ op: 'forgetChat', id: 'c4' }),
      // c1 left f1 with its own place among the unpinned again; c6 is newer and lists above
      // the chats with no manual place.
      q('layoutChats', 'p', [...chats, newer]),
      op({ op: 'forgetProject', id: 'q' })
    ]
  },
  {
    name: 'project_arrangement',
    steps: [
      op({ op: 'placeProjects', ids: ['a', 'b'] }),
      op({ op: 'setCollapsed', target: 'project', id: 'a', collapsed: true }),
      q(
        'arrangementFromGroups',
        [
          { id: 'g2', name: 'Home', projectIds: ['c', 'gone'], isCollapsed: true },
          { id: 'g1', name: 'Work', color: 'red', projectIds: ['a', 'c'] },
          { id: 'g2', name: 'Dup', projectIds: ['b'] }
        ],
        ['d', 'c', 'b', 'a']
      ),
      op({
        op: 'arrangeProjects',
        arrangement: {
          groups: [
            { id: 'g2', name: 'Home', collapsed: true, projectIds: ['c'] },
            { id: 'g1', name: 'Work', color: 'red', collapsed: false, projectIds: ['a', 'c'] },
            { id: 'g2', name: 'Dup', collapsed: false, projectIds: ['b'] }
          ],
          ungrouped: ['d', 'b', 'a']
        }
      }),
      q('projectArrangement', ['a', 'b', 'c', 'd', 'e']),
      op({ op: 'arrangeProjects', arrangement: { groups: [], ungrouped: ['e', 'd'] } }),
      q('projectArrangement', ['a', 'b', 'c', 'd', 'e'])
    ]
  },
  {
    name: 'chat_pins_and_moves',
    steps: [
      q('planChatMove', 'p', chats, 'c1', -1),
      q('planChatMove', 'p', chats, 'c5', 1),
      q('planChatMove', 'p', chats, 'gone', 1),
      q('planChatMove', 'p', chats, 'c3', -1),
      ev('applyPlan', 'move', 'p', chats, 'c3', -1),
      ev('applyPlan', 'move', 'p', chats, 'c3', -1),
      ev('applyPlan', 'move', 'p', chats, 'c1', 1),
      q('orderedChatIds', 'p', chats),
      q('planChatPin', 'p', chats, 'c4', false),
      ev('applyPlan', 'pin', 'p', chats, 'c4', true),
      ev('applyPlan', 'pin', 'p', chats, 'c2', true),
      ev('applyPlan', 'pin', 'p', chats, 'c5', true),
      q('planChatPin', 'p', chats, 'c2', true),
      ev('applyPlan', 'move', 'p', chats, 'c5', -1),
      ev('applyPlan', 'move', 'p', chats, 'c5', -1),
      q('planChatMove', 'p', chats, 'c5', -1),
      q('orderedChatIds', 'p', chats),
      q('chatMoveBlocks', 'p', chats),
      ev('applyPlan', 'pin', 'p', chats, 'c2', false),
      q('orderedChatIds', 'p', chats),
      q('planChatPlace', 'p', chats, 'c1', 'pinned', 1),
      ev('applyPlan', 'place', 'p', chats, 'c1', ['pinned', 1]),
      ev('applyPlan', 'place', 'p', chats, 'c4', ['recent', 99]),
      q('planChatPlace', 'p', chats, 'gone', 'recent', 0),
      q('orderedChatIds', 'p', chats)
    ]
  },
  {
    name: 'chat_folders',
    steps: [
      op({ op: 'addFolder', id: 'f1', projectId: 'p', name: 'Docs', before: null, after: null }),
      op({ op: 'addFolder', id: 'f2', projectId: 'p', name: 'Ops', before: null, after: 'f1' }),
      ev('applyPlan', 'pin', 'p', chats, 'c2', true),
      op({ op: 'fileChat', id: 'c1', folderId: 'f1' }),
      op({ op: 'fileChat', id: 'c3', folderId: 'f1' }),
      // Filing a pinned chat takes it out of Pinned.
      op({ op: 'fileChat', id: 'c2', folderId: 'f1' }),
      // Already there, or a folder the layout does not hold: nothing changes.
      op({ op: 'fileChat', id: 'c3', folderId: 'f1' }),
      op({ op: 'fileChat', id: 'c4', folderId: 'gone' }),
      op({ op: 'fileChat', id: 'c5', folderId: null }),
      q('layoutChats', 'p', chats),
      q('planChatMove', 'p', chats, 'c1', -1),
      q('planChatMove', 'p', chats, 'c2', -1),
      ev('applyPlan', 'move', 'p', chats, 'c1', 1),
      q('layoutChats', 'p', chats),
      // Into a folder at a slot, out of one into the unpinned, and a folder of no project of p.
      q('planChatPlace', 'p', chats, 'c4', 'recent', 0, 'f2'),
      ev('applyPlan', 'place', 'p', chats, 'c4', ['recent', 0, 'f2']),
      ev('applyPlan', 'place', 'p', chats, 'c1', ['recent', 1, 'f2']),
      ev('applyPlan', 'place', 'p', chats, 'c3', ['recent', 0]),
      q('planChatPlace', 'p', chats, 'c5', 'recent', 0, 'nope'),
      q('layoutChats', 'p', chats),
      // Out of its folder: back to its place among the unpinned (its `orderKey` kept).
      op({ op: 'fileChat', id: 'c2', folderId: null }),
      ev('applyPlan', 'move', 'p', chats, 'c1', -1),
      op({ op: 'removeFolder', id: 'f2' }),
      q('layoutChats', 'p', chats)
    ]
  },
  {
    name: 'rail_filter',
    steps: [
      q('filter', '  RAIL ', {
        name: 'Troupe Web',
        groupName: 'Work',
        chats: [
          { id: 'a', title: 'Fix the Rail drag', folderName: null },
          { id: 'b', title: 'Release notes', folderName: 'Écrits' },
          { id: 'c', title: 'Settle spec', folderName: null }
        ],
        folders: [
          { id: 'f1', name: 'Écrits' },
          { id: 'f2', name: 'Specs' }
        ]
      }),
      // JavaScript's trim strips U+FEFF but not U+0085 (NEL): Rust's trim differs on both.
      q('filter', '\uFEFFrail', {
        name: 'Troupe Web',
        groupName: 'Work',
        chats: [
          { id: 'a', title: 'Fix the Rail drag', folderName: null },
          { id: 'b', title: 'Release notes', folderName: 'Écrits' },
          { id: 'c', title: 'Settle spec', folderName: null }
        ],
        folders: [
          { id: 'f1', name: 'Écrits' },
          { id: 'f2', name: 'Specs' }
        ]
      }),
      q('filter', 'rail', {
        name: 'Troupe Web',
        groupName: 'Work',
        chats: [
          { id: 'a', title: 'Fix the Rail drag', folderName: null },
          { id: 'b', title: 'Release notes', folderName: 'Écrits' },
          { id: 'c', title: 'Settle spec', folderName: null }
        ],
        folders: [
          { id: 'f1', name: 'Écrits' },
          { id: 'f2', name: 'Specs' }
        ]
      }),
      q('filter', '\u0085rail', {
        name: 'Troupe Web',
        groupName: 'Work',
        chats: [
          { id: 'a', title: 'Fix the Rail drag', folderName: null },
          { id: 'b', title: 'Release notes', folderName: 'Écrits' },
          { id: 'c', title: 'Settle spec', folderName: null }
        ],
        folders: [
          { id: 'f1', name: 'Écrits' },
          { id: 'f2', name: 'Specs' }
        ]
      }),
      q('filter', 'écrits', {
        name: 'Troupe Web',
        groupName: 'Work',
        chats: [
          { id: 'a', title: 'Fix the Rail drag', folderName: null },
          { id: 'b', title: 'Release notes', folderName: 'Écrits' },
          { id: 'c', title: 'Settle spec', folderName: null }
        ],
        folders: [
          { id: 'f1', name: 'Écrits' },
          { id: 'f2', name: 'Specs' }
        ]
      }),
      // An empty folder matches by its own name.
      q('filter', 'specs', {
        name: 'Troupe Web',
        groupName: 'Work',
        chats: [
          { id: 'a', title: 'Fix the Rail drag', folderName: null },
          { id: 'b', title: 'Release notes', folderName: 'Écrits' },
          { id: 'c', title: 'Settle spec', folderName: null }
        ],
        folders: [
          { id: 'f1', name: 'Écrits' },
          { id: 'f2', name: 'Specs' }
        ]
      }),
      q('filter', 'web', {
        name: 'Troupe Web',
        groupName: 'Work',
        chats: [
          { id: 'a', title: 'Fix the Rail drag', folderName: null },
          { id: 'b', title: 'Release notes', folderName: 'Écrits' },
          { id: 'c', title: 'Settle spec', folderName: null }
        ],
        folders: [
          { id: 'f1', name: 'Écrits' },
          { id: 'f2', name: 'Specs' }
        ]
      }),
      q('filter', 'work', {
        name: 'Troupe Web',
        groupName: 'Work',
        chats: [
          { id: 'a', title: 'Fix the Rail drag', folderName: null },
          { id: 'b', title: 'Release notes', folderName: 'Écrits' },
          { id: 'c', title: 'Settle spec', folderName: null }
        ],
        folders: [
          { id: 'f1', name: 'Écrits' },
          { id: 'f2', name: 'Specs' }
        ]
      }),
      q('filter', 'nothing', {
        name: 'Troupe Web',
        groupName: 'Work',
        chats: [
          { id: 'a', title: 'Fix the Rail drag', folderName: null },
          { id: 'b', title: 'Release notes', folderName: 'Écrits' },
          { id: 'c', title: 'Settle spec', folderName: null }
        ],
        folders: [
          { id: 'f1', name: 'Écrits' },
          { id: 'f2', name: 'Specs' }
        ]
      }),
      q('filter', 'e', { name: 'X', groupName: null, chats: [], folders: [] })
    ]
  },
  {
    name: 'chat_drops_between_tied_rows',
    steps: [
      q('orderedChatIds', 'p', tied),
      q('planChatPlace', 'p', tied, 'd', 'recent', 1),
      ev('applyPlan', 'place', 'p', tied, 'd', ['recent', 1]),
      q('orderedChatIds', 'p', tied),
      ev('applyPlan', 'move', 'p', tied, 'c', -1),
      q('orderedChatIds', 'p', tied),
      ev('applyPlan', 'place', 'p', tied, 'a', ['recent', 99]),
      q('orderedChatIds', 'p', tied),
      // A chat with older activity than the tie still lists under it.
      q('orderedChatIds', 'p', [...tied, { id: 'e', lastActivityAt: 1_700_000_004_000 }])
    ]
  },
  {
    name: 'parse_prune_and_import',
    steps: [
      ev('parse', null),
      ev('parse', { version: 2 }),
      ev('parse', {
        version: 1,
        focusMode: false,
        groups: {
          g: { name: 'G', key: 'V', color: 3, collapsed: 'yes' },
          bad: { name: 'B', key: 'V0' }
        },
        projects: {
          p: { groupId: 'g', key: 'a' },
          q: { groupId: '', key: 'b', collapsed: true },
          r: { key: 1 },
          // Only a fold: kept with no place and no group.
          s: { collapsed: false },
          t: { groupId: 'g', key: 1, collapsed: true }
        },
        folders: { f: { projectId: 'p', name: 'F', key: 'V' }, x: { name: 'X', key: 'V' } },
        chats: {
          c: { pinKey: 'V', orderKey: '!', archivedAt: 'later' },
          d: { folderId: 'f', archivedAt: 5 },
          empty: { orderKey: 'V0' }
        },
        sections: { s: { showAll: true }, t: {} },
        extra: true
      }),
      // JSON.parse: an object literal's `__proto__` would set the prototype, not a key.
      ev(
        'parse',
        JSON.parse(
          '{"version":1,"groups":{"__proto__":{"name":"G","key":"V"}},"projects":{"p":{"groupId":"__proto__","key":"V"}}}'
        )
      ),
      op({ op: 'addGroup', id: '__proto__', name: 'X', after: null, before: null }),
      op({ op: 'placeProjects', ids: ['ok', '__proto__'] }),
      q('layoutProjects', ['p']),
      // Prune against chats and folders: `f` belongs to the gone project `p`, `c` (live) is
      // filed in it and keeps its other places, `d` (live) had only that folder, `e` is gone.
      ev('parse', {
        version: 1,
        projects: { p: { key: 'V' }, q: { key: 'W' } },
        folders: {
          f: { projectId: 'p', name: 'F', key: 'V' },
          k: { projectId: 'q', name: 'K', key: 'V' }
        },
        chats: {
          c: { folderId: 'f', folderKey: 'V', orderKey: 'W', pinKey: 'X' },
          d: { folderId: 'f', folderKey: 'W' },
          e: { orderKey: 'V' },
          h: { folderId: 'k', folderKey: 'V' }
        }
      }),
      ev('prune', { projectIds: ['q'], chatIds: ['c', 'd', 'h'] }),
      ev(
        'fromProjectPrefs',
        [
          { id: 'g1', name: 'Work', projectIds: ['b', 'c'], isCollapsed: true, color: 'red' },
          { id: 'g2', name: 'Home', projectIds: ['e', 'b'] }
        ],
        ['c', 'a', 'b', 'd']
      ),
      q('layoutProjects', ['a', 'b', 'c', 'd', 'e', 'new'])
    ]
  },
  {
    name: 'view_options',
    steps: [
      q('railView'),
      op({ op: 'setView', projectSort: 'name' }),
      op({ op: 'setView', chatSort: 'created', show: 'running' }),
      q('railView'),
      // The default drops its field; an op that changes nothing leaves the record as it was.
      op({ op: 'setView', projectSort: 'manual' }),
      op({ op: 'setView', show: 'running' }),
      q('railView'),
      // Reset to defaults: no `view` left.
      op({ op: 'setView', projectSort: 'manual', chatSort: 'activity', show: 'all' }),
      q('railView'),
      // Another build's value reads as the default; the other fields keep theirs.
      ev('parse', {
        version: 1,
        view: { projectSort: 'activity', chatSort: 'later', show: 'unread', extra: 1 }
      }),
      q('railView'),
      ev('parse', { version: 1, view: { projectSort: 'manual', show: 3 } }),
      ev('parse', { version: 1, view: 'name' }),
      q('compareNames', 'chat 2', 'chat 10'),
      q('compareNames', 'Alpha', 'alpha'),
      q('compareNames', 'v01', 'v1'),
      q('compareNames', 'web', 'web-2'),
      q('compareNames', 'my app', 'my_app'),
      q('compareNames', 'a1b', 'a01c'),
      q('compareNames', '', 'a'),
      q('sortProjectIds', named, 'manual'),
      q('sortProjectIds', named, 'activity'),
      q('sortProjectIds', named, 'name'),
      // Pinned and Archived keep their order; folders and the rest sort.
      ev('applyPlan', 'pin', 'p', titled, 'c4', true),
      op({ op: 'addFolder', id: 'f', projectId: 'p', name: 'F', after: null, before: null }),
      op({ op: 'fileChat', id: 'c1', folderId: 'f' }),
      op({ op: 'fileChat', id: 'c5', folderId: 'f' }),
      ev('applyPlan', 'move', 'p', titled, 'c3', -1),
      q('sortChatLayout', 'p', titled, 'activity'),
      q('sortChatLayout', 'p', titled, 'created'),
      q('sortChatLayout', 'p', titled, 'name'),
      q('holdOrder', ['a', 'b', 'c'], ['c', 'a', 'b']),
      q('holdOrder', ['a', 'b', 'c'], ['n', 'c', 'm', 'b']),
      q('holdOrder', [], ['x', 'y']),
      q(
        'matchShow',
        'needs-you',
        [
          { id: 'a', state: 'needs-you' },
          { id: 'b', state: 'running' },
          { id: 'c', state: 'done' },
          { id: 'd', state: 'idle' }
        ],
        'd'
      ),
      q('matchShow', 'running', [{ id: 'a', state: 'idle' }], null),
      q('matchShow', 'unread', [{ id: 'a', state: 'done' }], null),
      q('matchShow', 'all', [{ id: 'a', state: 'done' }], null)
    ]
  },
  {
    name: 'reserved_and_odd_ids',
    steps: [
      // A display name may be `__proto__`; only ids are reserved.
      op({ op: 'addGroup', id: 'g', name: '__proto__', after: null, before: null }),
      op({ op: 'updateGroup', id: 'g', name: '__proto__', color: '__proto__' }),
      // Inherited names are no entries: these change nothing.
      op({ op: 'updateGroup', id: 'toString', name: 'X' }),
      op({ op: 'moveGroup', id: 'constructor', after: null, before: null }),
      op({ op: 'setCollapsed', target: 'group', id: 'constructor', collapsed: true }),
      op({ op: 'setCollapsed', target: 'folder', id: 'toString', collapsed: true }),
      op({ op: 'updateFolder', id: 'hasOwnProperty', name: 'X' }),
      op({ op: 'moveFolder', id: 'valueOf', after: null, before: null }),
      // ...but own entries with those ids work.
      op({ op: 'addGroup', id: 'toString', name: 'T', after: 'g', before: null }),
      op({ op: 'updateGroup', id: 'toString', name: 'Tools' }),
      op({ op: 'setCollapsed', target: 'group', id: 'toString', collapsed: true }),
      op({ op: 'placeProjects', ids: ['p'] }),
      q('layoutProjects', ['p']),
      // Ids tie-break by UTF-16 code unit (U+10000 is D800 DC00, before U+E000).
      ev(
        'parse',
        JSON.parse(
          '{"version":1,"groups":{"\\uE000":{"name":"A","key":"V"},"\\uD800\\uDC00":{"name":"B","key":"V"}},"projects":{}}'
        )
      ),
      q('layoutProjects', []),
      // The import drops a `__proto__` group and project too.
      ev(
        'fromProjectPrefs',
        [
          { id: '__proto__', name: 'Bad', projectIds: ['a'] },
          { id: 'g', name: 'Good', projectIds: ['b', '__proto__'] }
        ],
        ['__proto__', 'a', 'b']
      ),
      q('layoutProjects', ['a', 'b'])
    ]
  }
]

const layout: { current: SidebarLayoutRecord } = { current: emptySidebarLayout() }

export const sidebarLayoutRecorder: StoreRecorder = {
  store: 'sidebar-layout',
  sources: [
    'src/renderer/lib/sidebar-layout/filter.ts',
    'src/renderer/lib/sidebar-layout/ops.ts',
    'src/renderer/lib/sidebar-layout/order-key.ts',
    'src/renderer/lib/sidebar-layout/parse.ts',
    'src/renderer/lib/sidebar-layout/view.ts',
    'src/renderer/lib/sidebar-layout/view-options.ts'
  ],
  reset() {
    layout.current = emptySidebarLayout()
  },
  seed(initial) {
    layout.current = parseSidebarLayout(initial)
  },
  snapshot() {
    return layout.current
  },
  dispatch({ action, args }) {
    switch (action) {
      case 'apply':
        layout.current = applySidebarOp(layout.current, args[0] as SidebarOp)
        return undefined
      case 'parse':
        layout.current = parseSidebarLayout(args[0])
        return undefined
      case 'prune':
        layout.current = pruneSidebarLayout(
          layout.current,
          args[0] as { projectIds: string[]; chatIds: string[] }
        )
        return undefined
      case 'fromProjectPrefs':
        layout.current = sidebarLayoutFromProjectPrefs(
          args[0] as Parameters<typeof sidebarLayoutFromProjectPrefs>[0],
          args[1] as string[]
        )
        return undefined
      case 'applyPlan': {
        const [kind, projectId, list, id, arg] = args as [
          string,
          string,
          SidebarChat[],
          string,
          unknown
        ]
        const plan =
          kind === 'pin'
            ? planChatPin(layout.current, projectId, list, id, arg as boolean)
            : kind === 'place'
              ? planChatPlace(
                  layout.current,
                  projectId,
                  list,
                  id,
                  ...(arg as ['pinned' | 'recent', number, (string | null)?])
                )
              : planChatMove(layout.current, projectId, list, id, arg as -1 | 1)
        for (const op of [plan ?? []].flat()) layout.current = applySidebarOp(layout.current, op)
        return undefined
      }
      case 'planChatPlace':
        return planChatPlace(
          layout.current,
          args[0] as string,
          args[1] as SidebarChat[],
          args[2] as string,
          args[3] as 'pinned' | 'recent',
          args[4] as number,
          (args[5] as string | undefined) ?? null
        )
      case 'planChatPin':
        return planChatPin(
          layout.current,
          args[0] as string,
          args[1] as SidebarChat[],
          args[2] as string,
          args[3] as boolean
        )
      case 'planChatMove':
        return planChatMove(
          layout.current,
          args[0] as string,
          args[1] as SidebarChat[],
          args[2] as string,
          args[3] as -1 | 1
        )
      case 'orderedChatIds':
        return orderedChatIds(layout.current, args[0] as string, args[1] as SidebarChat[])
      case 'keyBetween':
        try {
          return keyBetween(args[0] as string | null, args[1] as string | null)
        } catch {
          return { error: 'invalid bounds' }
        }
      case 'spreadKeys':
        return spreadKeys(args[0] as number)
      case 'impliedKey':
        return impliedKey(args[0] as number)
      case 'layoutProjects':
        return layoutSidebarProjects(layout.current, args[0] as string[])
      case 'isExpanded':
        return isProjectExpanded(layout.current, args[0] as string, args[1] as string | null)
      case 'filter':
        return matchRailFilter(
          normalizeRailFilter(args[0] as string),
          args[1] as Parameters<typeof matchRailFilter>[1]
        )
      case 'layoutChats':
        return layoutSidebarChats(layout.current, args[0] as string, args[1] as SidebarChat[])
      case 'chatMoveBlocks':
        return chatMoveBlocks(
          layoutSidebarChats(layout.current, args[0] as string, args[1] as SidebarChat[])
        )
      case 'projectArrangement':
        return projectArrangement(layout.current, args[0] as string[])
      case 'arrangementFromGroups':
        return arrangementFromGroups(
          args[0] as Parameters<typeof arrangementFromGroups>[0],
          args[1] as string[]
        )
      case 'railView':
        return railView(layout.current)
      case 'compareNames':
        return compareNames(args[0] as string, args[1] as string)
      case 'sortProjectIds':
        return sortProjectIds(args[0] as SortableProject[], args[1] as SidebarProjectSort)
      case 'sortChatLayout': {
        const list = args[1] as (SidebarChat & SortableChat)[]
        return sortChatLayout(
          layoutSidebarChats(layout.current, args[0] as string, list),
          args[2] as SidebarChatSort,
          list
        )
      }
      case 'holdOrder':
        return holdOrder(args[0] as string[], args[1] as string[])
      case 'matchShow':
        return matchRailShow(
          args[0] as SidebarShow,
          args[1] as Parameters<typeof matchRailShow>[1],
          args[2] as string | null
        )
      case 'dropBounds':
        return chatDropBounds(layout.current, args[0] as SidebarChat[], args[1] as number)
      default:
        throw new Error(`unknown sidebar-layout action ${action}`)
    }
  }
}
