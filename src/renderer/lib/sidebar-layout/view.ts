import type { PersistedProjectGroup } from '@shared/types/persistence.types'
import type {
  SidebarArrangedGroup,
  SidebarArrangement,
  SidebarFolderEntry,
  SidebarGroupEntry,
  SidebarLayoutRecord,
  SidebarOp
} from '@shared/types/sidebar-layout.types'
import { emptySidebarLayout, ownEntry, RESERVED_ID, sortByKey } from './ops'
import { impliedKey, spreadKeys } from './order-key'

export interface SidebarProjectLayout {
  /** Groups in key order with their projects (those `projectIds` lists), in key order. */
  groups: { id: string; group: SidebarGroupEntry; projectIds: string[] }[]
  /** Projects in no group: placed ones in key order, then unplaced ones in input order. */
  ungrouped: string[]
}

/** How the Rail lists `projectIds` (the host registry's open projects). */
export function layoutSidebarProjects(
  layout: SidebarLayoutRecord,
  projectIds: readonly string[]
): SidebarProjectLayout {
  const listed = new Set(projectIds)
  const placed = sortByKey(layout.projects).filter(([id]) => listed.has(id))
  const groups = sortByKey(layout.groups).map(([id, group]) => ({
    id,
    group,
    projectIds: placed.filter(([, entry]) => entry.groupId === id).map(([projectId]) => projectId)
  }))
  const ungrouped = placed
    .filter(([, entry]) => entry.groupId === null || !Object.hasOwn(layout.groups, entry.groupId))
    .map(([id]) => id)
  for (const id of projectIds)
    if (ownEntry(layout.projects, id)?.key === undefined) ungrouped.push(id)
  return { groups, ungrouped }
}

/**
 * Whether a project's chats show. A fold the user set wins; otherwise focus
 * mode shows only the open project's, and without it every project's.
 */
export function isProjectExpanded(
  layout: SidebarLayoutRecord,
  projectId: string,
  activeProjectId: string | null
): boolean {
  const collapsed = ownEntry(layout.projects, projectId)?.collapsed
  if (collapsed !== undefined) return !collapsed
  return layout.focusMode ? projectId === activeProjectId : true
}

export interface SidebarChat {
  id: string
  /** Epoch ms of the chat's last activity. */
  lastActivityAt: number
}

/**
 * The key a chat sorts by among its project's unpinned chats in no folder:
 * its manual place there (`orderKey`), else its activity. A chat that lists
 * there with a `folderId` (a folder of another project) sorts by this too.
 */
export function chatSortKey(layout: SidebarLayoutRecord, chat: SidebarChat): string {
  return ownEntry(layout.chats, chat.id)?.orderKey ?? impliedKey(chat.lastActivityAt)
}

/** The key a chat sorts by inside its folder: its place there (`folderKey`), else its activity. */
function folderSortKey(layout: SidebarLayoutRecord, chat: SidebarChat): string {
  return ownEntry(layout.chats, chat.id)?.folderKey ?? impliedKey(chat.lastActivityAt)
}

/**
 * The `lower`/`upper` keys of a chat dropped at `index` among `rows`, the
 * unpinned chats of one list as the Rail shows them (the dragged chat left
 * out). Dropped at the top, the chat lands just above the newest activity in
 * the list, not above all future activity: a chat that gets newer activity
 * still rises above it.
 */
export function chatDropBounds(
  layout: SidebarLayoutRecord,
  rows: readonly SidebarChat[],
  index: number
): { lower: string | null; upper: string | null } {
  const at = Math.min(Math.max(index, 0), rows.length)
  const upper = at < rows.length ? chatSortKey(layout, rows[at]!) : null
  if (at > 0) return { lower: chatSortKey(layout, rows[at - 1]!), upper }
  if (rows.length === 0) return { lower: null, upper: null }
  const newest = Math.max(...rows.map((row) => row.lastActivityAt))
  const lower = impliedKey(newest + 1)
  return { lower: upper === null || lower < upper ? lower : null, upper }
}

export interface SidebarChatLayout {
  pinned: string[]
  folders: { id: string; folder: SidebarFolderEntry; chatIds: string[] }[]
  recent: string[]
  /** Archived chats, newest archive first. */
  archived: string[]
}

const byKeyThenId = (left: [string, string], right: [string, string]): number =>
  left[1] < right[1]
    ? -1
    : left[1] > right[1]
      ? 1
      : left[0] < right[0]
        ? -1
        : left[0] > right[0]
          ? 1
          : 0

/**
 * How the Rail lists one project's chats: the Pinned block, the project's
 * folders, the unpinned chats, and the Archived shelf. A chat in a folder of
 * another project, or of no folder the layout holds, lists with the unpinned.
 */
export function layoutSidebarChats(
  layout: SidebarLayoutRecord,
  projectId: string,
  chats: readonly SidebarChat[]
): SidebarChatLayout {
  const folders = sortByKey(layout.folders, (folder) => folder.projectId === projectId)
  const inFolder = new Map<string, [string, string][]>(folders.map(([id]) => [id, []]))
  const pinned: [string, string][] = []
  const recent: [string, string][] = []
  const archived: [string, number][] = []
  for (const chat of chats) {
    const entry = ownEntry(layout.chats, chat.id)
    if (entry?.archivedAt !== undefined) {
      archived.push([chat.id, entry.archivedAt])
      continue
    }
    if (entry?.pinKey !== undefined) {
      pinned.push([chat.id, entry.pinKey])
      continue
    }
    // The list the chat shows in picks its key: a folder of this project, or the unpinned.
    const folder = entry?.folderId === undefined ? undefined : inFolder.get(entry.folderId)
    if (folder) folder.push([chat.id, folderSortKey(layout, chat)])
    else recent.push([chat.id, chatSortKey(layout, chat)])
  }
  const ids = (rows: [string, string][]) => rows.sort(byKeyThenId).map(([id]) => id)
  return {
    pinned: ids(pinned),
    folders: folders.map(([id, folder]) => ({ id, folder, chatIds: ids(inFolder.get(id)!) })),
    recent: ids(recent),
    archived: archived
      .sort(
        (left, right) =>
          right[1] - left[1] || (left[0] < right[0] ? -1 : left[0] > right[0] ? 1 : 0)
      )
      .map(([id]) => id)
  }
}

/**
 * The layout without entries for projects and chats the host no longer has.
 * Folders of a gone project go too, and their chats leave them.
 */
export function pruneSidebarLayout(
  layout: SidebarLayoutRecord,
  live: { projectIds: readonly string[]; chatIds: readonly string[] }
): SidebarLayoutRecord {
  const projects = new Set(live.projectIds)
  const chats = new Set(live.chatIds)
  const next: SidebarLayoutRecord = structuredClone(layout)
  for (const id of Object.keys(next.projects)) if (!projects.has(id)) delete next.projects[id]
  for (const [id, folder] of Object.entries(next.folders)) {
    if (!projects.has(folder.projectId)) delete next.folders[id]
  }
  for (const [id, chat] of Object.entries(next.chats)) {
    if (!chats.has(id)) {
      delete next.chats[id]
      continue
    }
    if (chat.folderId !== undefined && !Object.hasOwn(next.folders, chat.folderId)) {
      delete chat.folderId
      delete chat.folderKey
      if (Object.keys(chat).length === 0) delete next.chats[id]
    }
  }
  return next
}

/**
 * The first shared layout of a host, from the device's `project-prefs` groups
 * and order: groups keep their order, colour and fold; projects keep the
 * order `order` gives them (then group order for ones it misses).
 */
export function sidebarLayoutFromProjectPrefs(
  groups: readonly PersistedProjectGroup[],
  order: readonly string[]
): SidebarLayoutRecord {
  const layout = emptySidebarLayout()
  // No table holds `__proto__` (`parseSidebarLayout`): assigning it would set the prototype.
  const kept = groups.filter((group) => group.id !== RESERVED_ID)
  const groupKeys = spreadKeys(kept.length)
  const groupOf = new Map<string, string>()
  kept.forEach((group, index) => {
    layout.groups[group.id] = {
      name: group.name,
      ...(group.color !== undefined ? { color: group.color } : {}),
      key: groupKeys[index]!,
      ...(group.isCollapsed ? { collapsed: true } : {})
    }
    for (const projectId of group.projectIds)
      if (!groupOf.has(projectId)) groupOf.set(projectId, group.id)
  })
  const ordered = [...new Set([...order, ...groups.flatMap((group) => group.projectIds)])].filter(
    (projectId) => projectId !== RESERVED_ID
  )
  const keys = spreadKeys(ordered.length)
  ordered.forEach((projectId, index) => {
    layout.projects[projectId] = { groupId: groupOf.get(projectId) ?? null, key: keys[index]! }
  })
  return layout
}

/** One arranged group, its fields in a fixed order so two arrangements compare as JSON. */
function arrangedGroup(
  id: string,
  name: string,
  color: string | undefined,
  collapsed: boolean,
  projectIds: string[]
): SidebarArrangedGroup {
  return { id, name, ...(color !== undefined ? { color } : {}), collapsed, projectIds }
}

/** The arrangement the layout gives `projectIds` (the store's projects, archived ones included). */
export function projectArrangement(
  layout: SidebarLayoutRecord,
  projectIds: readonly string[]
): SidebarArrangement {
  const { groups, ungrouped } = layoutSidebarProjects(layout, projectIds)
  return {
    groups: groups.map(({ id, group, projectIds: members }) =>
      arrangedGroup(id, group.name, group.color, group.collapsed === true, members)
    ),
    ungrouped
  }
}

/**
 * The arrangement of the project store: its groups in order, each with the
 * listed projects it holds (a project in two groups counts for the first),
 * then the projects of `order` in no group.
 */
export function arrangementFromGroups(
  groups: readonly {
    id: string
    name: string
    color?: string
    isCollapsed?: boolean
    projectIds: readonly string[]
  }[],
  order: readonly string[]
): SidebarArrangement {
  const listed = new Set(order)
  const grouped = new Set<string>()
  const seenGroups = new Set<string>()
  const arranged: SidebarArrangedGroup[] = []
  for (const group of groups) {
    if (seenGroups.has(group.id)) continue
    seenGroups.add(group.id)
    const members: string[] = []
    for (const id of group.projectIds) {
      if (!listed.has(id) || grouped.has(id)) continue
      grouped.add(id)
      members.push(id)
    }
    arranged.push(
      arrangedGroup(group.id, group.name, group.color, group.isCollapsed === true, members)
    )
  }
  return { groups: arranged, ungrouped: order.filter((id) => !grouped.has(id)) }
}

/** The two arrangements list the same groups and projects in the same order. */
export function sameArrangement(left: SidebarArrangement, right: SidebarArrangement): boolean {
  return JSON.stringify(left) === JSON.stringify(right)
}

/** The chats of one project in the order the Rail lists them: Pinned, folders, the rest. */
export function orderedChatIds(
  layout: SidebarLayoutRecord,
  projectId: string,
  chats: readonly SidebarChat[]
): string[] {
  const { pinned, folders, recent } = layoutSidebarChats(layout, projectId, chats)
  return [...pinned, ...folders.flatMap((folder) => folder.chatIds), ...recent]
}

/**
 * The op that pins a chat at the end of its project's Pinned block, or
 * unpins it (back to its place among the rest). `null` when it already is.
 */
export function planChatPin(
  layout: SidebarLayoutRecord,
  projectId: string,
  chats: readonly SidebarChat[],
  id: string,
  pinned: boolean
): SidebarOp | null {
  const isPinned = ownEntry(layout.chats, id)?.pinKey !== undefined
  if (isPinned === pinned) return null
  if (!pinned) return { op: 'setPinned', id, pinned: false, lower: null, upper: null }
  const block = layoutSidebarChats(layout, projectId, chats).pinned
  const last = block.at(-1)
  return {
    op: 'setPinned',
    id,
    pinned: true,
    lower: last === undefined ? null : (ownEntry(layout.chats, last)?.pinKey ?? null),
    upper: null
  }
}

/**
 * The blocks a chat moves one row at a time within: Pinned, and the chats in
 * no folder. A row can move up unless it is first in its block, and down
 * unless it is last, so a list can tell that from these without a plan.
 */
export function chatMoveBlocks(arrangement: SidebarChatLayout): string[][] {
  return [arrangement.pinned, arrangement.recent]
}

/**
 * The op that moves a chat one row up (`-1`) or down (`1`) inside its block
 * (Pinned, or the chats in no folder). `null` at the block's edge, or for a
 * chat the project does not list.
 */
export function planChatMove(
  layout: SidebarLayoutRecord,
  projectId: string,
  chats: readonly SidebarChat[],
  id: string,
  step: -1 | 1
): SidebarOp | null {
  const arrangement = layoutSidebarChats(layout, projectId, chats)
  const block = chatMoveBlocks(arrangement).find((rows) => rows.includes(id))
  if (!block) return null
  const inPinned = block === arrangement.pinned
  const at = block.indexOf(id)
  const target = at + step
  if (target < 0 || target >= block.length) return null
  const rest = block.filter((other) => other !== id)
  if (inPinned) {
    const keyOf = (other: string | undefined) =>
      other === undefined ? null : (ownEntry(layout.chats, other)?.pinKey ?? null)
    return {
      op: 'moveChat',
      id,
      to: 'pinned',
      folderId: null,
      lower: keyOf(rest[target - 1]),
      upper: keyOf(rest[target])
    }
  }
  const byId = new Map(chats.map((chat) => [chat.id, chat]))
  const rows = rest.flatMap((other) => {
    const chat = byId.get(other)
    return chat ? [chat] : []
  })
  return {
    op: 'moveChat',
    id,
    to: 'recent',
    folderId: null,
    ...chatDropBounds(layout, rows, target)
  }
}
