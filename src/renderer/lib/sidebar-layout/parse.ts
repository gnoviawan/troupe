import type {
  SidebarChatEntry,
  SidebarFolderEntry,
  SidebarGroupEntry,
  SidebarLayoutRecord,
  SidebarProjectEntry,
  SidebarSectionEntry,
  SidebarView
} from '@shared/types/sidebar-layout.types'
import { emptySidebarLayout, RESERVED_ID } from './ops'
import { isOrderKey } from './order-key'
import { nextSidebarView } from './view-options'

type Raw = Record<string, unknown>

const isRecord = (value: unknown): value is Raw =>
  typeof value === 'object' && value !== null && !Array.isArray(value)

const text = (value: unknown): string | undefined => (typeof value === 'string' ? value : undefined)

const flag = (value: unknown): boolean | undefined =>
  typeof value === 'boolean' ? value : undefined

/** Copies the defined fields only, so a parsed entry has no `undefined` field. */
function defined<T extends object>(entry: T): T {
  return Object.fromEntries(Object.entries(entry).filter(([, value]) => value !== undefined)) as T
}

function table<T>(value: unknown, read: (raw: Raw) => T | null): Record<string, T> {
  const out: Record<string, T> = {}
  if (!isRecord(value)) return out
  for (const [id, raw] of Object.entries(value)) {
    // `__proto__` would set the table's prototype instead of adding an entry; the Rune model
    // drops it the same way.
    if (id.length === 0 || id === RESERVED_ID || !isRecord(raw)) continue
    const entry = read(raw)
    if (entry !== null) out[id] = entry
  }
  return out
}

function group(raw: Raw): SidebarGroupEntry | null {
  const name = text(raw.name)
  if (name === undefined || !isOrderKey(raw.key)) return null
  return defined({ name, color: text(raw.color), key: raw.key, collapsed: flag(raw.collapsed) })
}

function project(raw: Raw): SidebarProjectEntry | null {
  const collapsed = flag(raw.collapsed)
  // With no key the entry holds only a fold (`foldProjects` on an unplaced project).
  if (!isOrderKey(raw.key)) return collapsed === undefined ? null : { groupId: null, collapsed }
  const groupId = typeof raw.groupId === 'string' && raw.groupId.length > 0 ? raw.groupId : null
  return defined({ groupId, key: raw.key, collapsed })
}

function folder(raw: Raw): SidebarFolderEntry | null {
  const projectId = text(raw.projectId)
  const name = text(raw.name)
  if (!projectId || name === undefined || !isOrderKey(raw.key)) return null
  return defined({
    projectId,
    name,
    color: text(raw.color),
    key: raw.key,
    collapsed: flag(raw.collapsed)
  })
}

function chat(raw: Raw): SidebarChatEntry | null {
  const entry = defined({
    pinKey: isOrderKey(raw.pinKey) ? raw.pinKey : undefined,
    orderKey: isOrderKey(raw.orderKey) ? raw.orderKey : undefined,
    folderId: text(raw.folderId) || undefined,
    folderKey: isOrderKey(raw.folderKey) ? raw.folderKey : undefined,
    archivedAt:
      typeof raw.archivedAt === 'number' && Number.isFinite(raw.archivedAt)
        ? raw.archivedAt
        : undefined
  })
  return Object.keys(entry).length > 0 ? entry : null
}

function section(raw: Raw): SidebarSectionEntry | null {
  const entry = defined({ collapsed: flag(raw.collapsed), showAll: flag(raw.showAll) })
  return Object.keys(entry).length > 0 ? entry : null
}

/**
 * Whether `value` is a record this build can read: a version-1 object.
 * Another value under the key (a later version) is left alone, never
 * written over (the Rune model checks it the same way).
 */
export function isSupportedSidebarLayout(value: unknown): boolean {
  return isRecord(value) && value.version === 1
}

/**
 * The stored `sidebar/layout` value as a layout. Another device or an older
 * build wrote it, so every field is checked: an entry without a valid key or
 * name is dropped, an invalid optional field is left out, and anything that is
 * not a version-1 record reads as an empty layout.
 */
export function parseSidebarLayout(value: unknown): SidebarLayoutRecord {
  if (!isRecord(value) || value.version !== 1) return emptySidebarLayout()
  return {
    version: 1,
    groups: table(value.groups, group),
    projects: table(value.projects, project),
    folders: table(value.folders, folder),
    chats: table(value.chats, chat),
    sections: table(value.sections, section),
    focusMode: flag(value.focusMode) ?? true,
    // A value this build does not know (a later build's) reads as the default.
    ...viewOf(value.view)
  }
}

function viewOf(raw: unknown): { view?: SidebarView } {
  const view = isRecord(raw) ? nextSidebarView(undefined, raw) : undefined
  return view ? { view } : {}
}
