import type {
  SidebarChatEntry,
  SidebarLayoutRecord,
  SidebarOp
} from '@shared/types/sidebar-layout.types'
import { isOrderKey, keyBetween, spreadKeys } from './order-key'
import { nextSidebarView } from './view-options'

/** The one id no table holds: in JavaScript it would set a table's prototype. */
export const RESERVED_ID = '__proto__'

/** A layout with nothing placed yet. Focus mode is on by default. */
export function emptySidebarLayout(): SidebarLayoutRecord {
  return {
    version: 1,
    groups: {},
    projects: {},
    folders: {},
    chats: {},
    sections: {},
    focusMode: true
  }
}

/** `table[id]` when `id` is the table's own entry: an inherited `toString` or `constructor` is none. */
export function ownEntry<T>(table: Record<string, T>, id: string): T | undefined {
  return Object.hasOwn(table, id) ? table[id] : undefined
}

interface Keyed {
  key: string
}

/**
 * Sibling entries sorted by key, then id. A project entry with no key (only
 * a fold) has no place among them.
 */
export function sortByKey<T extends { key?: string }>(
  entries: Record<string, T>,
  keep?: (entry: T) => boolean
): [string, T & Keyed][] {
  return Object.entries(entries)
    .filter((pair): pair is [string, T & Keyed] => pair[1].key !== undefined)
    .filter(([, entry]) => keep?.(entry) ?? true)
    .sort(([leftId, left], [rightId, right]) =>
      left.key < right.key
        ? -1
        : left.key > right.key
          ? 1
          : leftId < rightId
            ? -1
            : leftId > rightId
              ? 1
              : 0
    )
}

/**
 * The key for `id` placed under `after` and above `before` among `siblings`
 * (sorted, `id` itself excluded). A neighbour that is not a sibling counts as
 * the open end. When the bounds crossed (another device moved a neighbour),
 * the row lands right under `after`.
 */
function place(siblings: [string, Keyed][], after: string | null, before: string | null): string {
  const keyOf = (id: string | null) =>
    id === null ? null : (siblings.find(([sibling]) => sibling === id)?.[1].key ?? null)
  const lower = keyOf(after)
  const upper = keyOf(before)
  if (lower === null || upper === null || lower < upper) return keyBetween(lower, upper)
  const next = siblings.find(([, entry]) => entry.key > lower)?.[1].key ?? null
  return keyBetween(lower, next)
}

/** The key after every sibling. */
function placeLast(siblings: [string, Keyed][]): string {
  return keyBetween(siblings.at(-1)?.[1].key ?? null, null)
}

/** A chat key between `lower` and `upper`; crossed bounds land right under `lower`. */
function chatKey(lower: string | null, upper: string | null): string {
  // A bound from another build that is not a key counts as the open end.
  const low = isOrderKey(lower) ? lower : null
  const high = isOrderKey(upper) ? upper : null
  if (low !== null && high !== null && low >= high) return keyBetween(low, null)
  return keyBetween(low, high)
}

function ungroupedSiblings(layout: SidebarLayoutRecord, except?: string): [string, Keyed][] {
  return sortByKey(layout.projects).filter(
    ([id, entry]) =>
      id !== except && (entry.groupId === null || !Object.hasOwn(layout.groups, entry.groupId))
  )
}

/** Drop a chat entry that no longer holds anything. */
function settleChat(layout: SidebarLayoutRecord, id: string, entry: SidebarChatEntry): void {
  const kept = Object.fromEntries(Object.entries(entry).filter(([, value]) => value !== undefined))
  if (Object.keys(kept).length === 0) delete layout.chats[id]
  else layout.chats[id] = kept as SidebarChatEntry
}

/**
 * The layout after `op`, as a new record (the input is not changed). An op on
 * an id the layout does not hold, where it needs one, returns the layout as it
 * was: after a rebase the target may be gone.
 */
export function applySidebarOp(input: SidebarLayoutRecord, op: SidebarOp): SidebarLayoutRecord {
  // An op naming `__proto__` would write a table's prototype: no table holds that id.
  if (namesReservedId(op)) return input
  const layout: SidebarLayoutRecord = structuredClone(input)
  switch (op.op) {
    case 'addGroup': {
      if (Object.hasOwn(layout.groups, op.id)) return input
      const siblings = sortByKey(layout.groups)
      layout.groups[op.id] = {
        name: op.name,
        ...(op.color !== undefined ? { color: op.color } : {}),
        key: place(siblings, op.after, op.before)
      }
      return layout
    }
    case 'updateGroup': {
      const group = ownEntry(layout.groups, op.id)
      if (!group) return input
      if (op.name !== undefined) group.name = op.name
      if (op.color !== undefined) group.color = op.color
      return layout
    }
    case 'removeGroup': {
      if (!Object.hasOwn(layout.groups, op.id)) return input
      // Its projects join the ungrouped list after the ungrouped projects, in their order.
      let last = ungroupedSiblings(layout).at(-1)?.[1].key ?? null
      const members = sortByKey(layout.projects, (entry) => entry.groupId === op.id)
      delete layout.groups[op.id]
      for (const [, entry] of members) {
        entry.groupId = null
        entry.key = keyBetween(last, null)
        last = entry.key
      }
      return layout
    }
    case 'moveGroup': {
      const group = ownEntry(layout.groups, op.id)
      if (!group) return input
      group.key = place(
        sortByKey(layout.groups).filter(([id]) => id !== op.id),
        op.after,
        op.before
      )
      return layout
    }
    case 'moveProject': {
      const groupId =
        op.groupId !== null && Object.hasOwn(layout.groups, op.groupId) ? op.groupId : null
      const siblings =
        groupId === null
          ? ungroupedSiblings(layout, op.id)
          : sortByKey(layout.projects, (entry) => entry.groupId === groupId).filter(
              ([id]) => id !== op.id
            )
      layout.projects[op.id] = {
        ...ownEntry(layout.projects, op.id),
        groupId,
        key: place(siblings, op.after, op.before)
      }
      return layout
    }
    case 'arrangeProjects': {
      const { groups, ungrouped } = op.arrangement
      const placed = new Set<string>()
      const arrange = (ids: readonly string[], groupId: string | null): void => {
        const members: string[] = []
        for (const id of ids) {
          if (placed.has(id)) continue
          placed.add(id)
          members.push(id)
        }
        const keys = spreadKeys(members.length)
        members.forEach((id, index) => {
          const collapsed = ownEntry(layout.projects, id)?.collapsed
          layout.projects[id] = {
            groupId,
            key: keys[index]!,
            ...(collapsed !== undefined ? { collapsed } : {})
          }
        })
      }
      const listed = groups.filter(
        (group, index) => groups.findIndex((other) => other.id === group.id) === index
      )
      const groupKeys = spreadKeys(listed.length)
      layout.groups = {}
      listed.forEach((group, index) => {
        layout.groups[group.id] = {
          name: group.name,
          ...(group.color !== undefined ? { color: group.color } : {}),
          key: groupKeys[index]!,
          ...(group.collapsed ? { collapsed: true } : {})
        }
      })
      for (const group of listed) arrange(group.projectIds, group.id)
      arrange(ungrouped, null)
      return layout
    }
    case 'placeProjects': {
      let changed = false
      for (const id of op.ids) {
        const entry = ownEntry(layout.projects, id)
        if (entry?.key !== undefined) continue
        // An entry with only a fold keeps it.
        layout.projects[id] = {
          ...entry,
          groupId: null,
          key: placeLast(ungroupedSiblings(layout))
        }
        changed = true
      }
      return changed ? layout : input
    }
    case 'forgetProject': {
      if (
        !Object.hasOwn(layout.projects, op.id) &&
        !Object.values(layout.folders).some((f) => f.projectId === op.id)
      ) {
        return input
      }
      delete layout.projects[op.id]
      for (const [folderId, folder] of Object.entries(layout.folders)) {
        if (folder.projectId !== op.id) continue
        delete layout.folders[folderId]
        clearFolder(layout, folderId)
      }
      return layout
    }
    case 'setPinned': {
      const entry: SidebarChatEntry = { ...ownEntry(layout.chats, op.id) }
      if (op.pinned) entry.pinKey = chatKey(op.lower, op.upper)
      else if (entry.pinKey === undefined) return input
      else delete entry.pinKey
      settleChat(layout, op.id, entry)
      return layout
    }
    case 'moveChat': {
      // A folder that is gone by now (another device removed it before this write landed) is
      // no Recent destination: moving the chat out of where it is was never asked for.
      if (
        op.to === 'recent' &&
        op.folderId !== null &&
        !Object.hasOwn(layout.folders, op.folderId)
      ) {
        return input
      }
      const entry: SidebarChatEntry = { ...ownEntry(layout.chats, op.id) }
      if (op.to === 'pinned') {
        entry.pinKey = chatKey(op.lower, op.upper)
      } else if (op.folderId !== null) {
        // Into a folder: its place there is `folderKey`; `orderKey` keeps its place outside.
        delete entry.pinKey
        entry.folderId = op.folderId
        entry.folderKey = chatKey(op.lower, op.upper)
      } else {
        delete entry.pinKey
        delete entry.folderId
        delete entry.folderKey
        entry.orderKey = chatKey(op.lower, op.upper)
      }
      settleChat(layout, op.id, entry)
      return layout
    }
    case 'resetChatPosition': {
      // The place the chat lists by: inside its folder, or among the unpinned.
      const current = ownEntry(layout.chats, op.id)
      const field = inHeldFolder(layout, current) ? 'folderKey' : 'orderKey'
      if (current?.[field] === undefined) return input
      const entry: SidebarChatEntry = { ...current }
      delete entry[field]
      settleChat(layout, op.id, entry)
      return layout
    }
    case 'fileChat': {
      const current = ownEntry(layout.chats, op.id)
      const entry: SidebarChatEntry = { ...current }
      if (op.folderId === null) {
        if (current?.folderId === undefined) return input
        delete entry.folderId
        delete entry.folderKey
      } else {
        if (!Object.hasOwn(layout.folders, op.folderId)) return input
        if (
          current?.folderId === op.folderId &&
          current.folderKey === undefined &&
          current.pinKey === undefined
        ) {
          return input
        }
        delete entry.pinKey
        delete entry.folderKey
        entry.folderId = op.folderId
      }
      settleChat(layout, op.id, entry)
      return layout
    }
    case 'setArchived': {
      const entry: SidebarChatEntry = { ...ownEntry(layout.chats, op.id) }
      if (op.archived) entry.archivedAt = op.at
      else if (entry.archivedAt === undefined) return input
      else delete entry.archivedAt
      settleChat(layout, op.id, entry)
      return layout
    }
    case 'forgetChat': {
      if (!Object.hasOwn(layout.chats, op.id)) return input
      delete layout.chats[op.id]
      return layout
    }
    case 'addFolder': {
      if (Object.hasOwn(layout.folders, op.id)) return input
      const siblings = sortByKey(layout.folders, (folder) => folder.projectId === op.projectId)
      layout.folders[op.id] = {
        projectId: op.projectId,
        name: op.name,
        ...(op.color !== undefined ? { color: op.color } : {}),
        key: place(siblings, op.after, op.before)
      }
      return layout
    }
    case 'updateFolder': {
      const folder = ownEntry(layout.folders, op.id)
      if (!folder) return input
      if (op.name !== undefined) folder.name = op.name
      if (op.color !== undefined) folder.color = op.color
      return layout
    }
    case 'removeFolder': {
      if (!Object.hasOwn(layout.folders, op.id)) return input
      delete layout.folders[op.id]
      clearFolder(layout, op.id)
      return layout
    }
    case 'moveFolder': {
      const folder = ownEntry(layout.folders, op.id)
      if (!folder) return input
      folder.key = place(
        sortByKey(layout.folders, (other) => other.projectId === folder.projectId).filter(
          ([id]) => id !== op.id
        ),
        op.after,
        op.before
      )
      return layout
    }
    case 'setCollapsed': {
      if (op.target === 'section') {
        layout.sections[op.id] = { ...ownEntry(layout.sections, op.id), collapsed: op.collapsed }
        return layout
      }
      const table =
        op.target === 'group'
          ? layout.groups
          : op.target === 'project'
            ? layout.projects
            : layout.folders
      const entry = ownEntry<{ collapsed?: boolean }>(table, op.id)
      if (!entry) return input
      entry.collapsed = op.collapsed
      return layout
    }
    case 'setShowAll': {
      layout.sections[op.section] = {
        ...ownEntry(layout.sections, op.section),
        showAll: op.showAll
      }
      return layout
    }
    case 'foldProjects': {
      let changed = false
      for (const id of op.ids) {
        let entry = ownEntry(layout.projects, id)
        if (!entry) {
          // A fold needs an entry to hold. An unplaced project's has no key: a place after the
          // ungrouped projects would list it above unplaced ones that came before it.
          if (op.collapsed === null) continue
          entry = { groupId: null }
          layout.projects[id] = entry
        }
        if (op.collapsed === null) {
          if (entry.collapsed === undefined) continue
          delete entry.collapsed
          if (entry.key === undefined) delete layout.projects[id]
        } else {
          if (entry.collapsed === op.collapsed) continue
          entry.collapsed = op.collapsed
        }
        changed = true
      }
      return changed ? layout : input
    }
    case 'setFocusMode': {
      const folded = Object.values(layout.projects).some((entry) => entry.collapsed !== undefined)
      if (layout.focusMode === op.on && !(op.on && folded)) return input
      layout.focusMode = op.on
      if (!op.on) return layout
      for (const [id, entry] of Object.entries(layout.projects)) {
        delete entry.collapsed
        // An entry that held only a fold holds nothing now.
        if (entry.key === undefined) delete layout.projects[id]
      }
      return layout
    }
    case 'setView': {
      const view = nextSidebarView(layout.view, op)
      if (JSON.stringify(view) === JSON.stringify(layout.view)) return input
      if (view === undefined) delete layout.view
      else layout.view = view
      return layout
    }
  }
}

/** Whether `entry` sits in a folder the layout holds (it then lists, and sorts, there). */
export function inHeldFolder(
  layout: SidebarLayoutRecord,
  entry: SidebarChatEntry | undefined
): boolean {
  return entry?.folderId !== undefined && Object.hasOwn(layout.folders, entry.folderId)
}

/**
 * Chats in a removed folder go back to their project's unpinned list, where
 * they were before the folder: their own `orderKey`, else their activity.
 */
function clearFolder(layout: SidebarLayoutRecord, folderId: string): void {
  for (const [chatId, chat] of Object.entries(layout.chats)) {
    if (chat.folderId !== folderId) continue
    const entry = { ...chat }
    delete entry.folderId
    delete entry.folderKey
    settleChat(layout, chatId, entry)
  }
}

/** Display text an op carries: any string is a valid name or colour. */
const DISPLAY_FIELDS = new Set(['name', 'color'])

/**
 * Whether an id `op` carries, nested ones included, is `__proto__`; names and
 * colours are display text and may be anything (the Rune model walks it the
 * same way).
 */
function namesReservedId(op: SidebarOp): boolean {
  const walk = (value: unknown): boolean => {
    if (typeof value === 'string') return value === RESERVED_ID
    if (Array.isArray(value)) return value.some(walk)
    if (typeof value === 'object' && value !== null)
      return Object.entries(value).some(
        ([field, inner]) => !DISPLAY_FIELDS.has(field) && walk(inner)
      )
    return false
  }
  return walk(op)
}
