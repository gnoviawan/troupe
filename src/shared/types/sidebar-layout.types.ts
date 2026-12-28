/**
 * The Rail's shared layout (`PersistenceKeys.sidebarLayout`, a `shared/cas`
 * store key, issue #2957): project and group order, chat pins, manual chat
 * positions, chat folders, archived chats and collapse state. Every device of
 * a host reads and writes the same record with compare-and-set, so the Rail
 * lists the same order on desktop, web and phone.
 *
 * Orders are fractional keys (`order-key.ts`): strings over the base-62 digits
 * `0-9A-Za-z`, compared by code unit, never ending in `0`. A move writes one
 * key between its neighbours' keys instead of renumbering a list.
 */
export interface SidebarLayoutRecord {
  version: 1
  /** Groups by id; listed by `key`. */
  groups: Record<string, SidebarGroupEntry>
  /** Projects the user placed, by project id; listed by `key` inside their group. */
  projects: Record<string, SidebarProjectEntry>
  /** Chat folders by id; listed by `key` inside their project. */
  folders: Record<string, SidebarFolderEntry>
  /** Chats with a pin, a manual position, a folder or an archive mark, by session id. */
  chats: Record<string, SidebarChatEntry>
  /** Rail sections' state, by section id (`quick-chats`, `archived:<projectId>`, …). */
  sections: Record<string, SidebarSectionEntry>
  /** Only the open project keeps its chats expanded. */
  focusMode: boolean
  /**
   * The Rail's view options (sort and status filter), shared like `focusMode`.
   * Absent, or a field absent: that option's default. Only values that differ
   * from the default are kept, so a record at the defaults has no `view`.
   */
  view?: SidebarView
}

/** How the Rail lists projects: their manual order, newest activity first, or by name. */
export type SidebarProjectSort = 'manual' | 'activity' | 'name'
/** How the Rail lists unpinned chats: manual places over activity, newest created first, or by title. */
export type SidebarChatSort = 'activity' | 'created' | 'name'
/** Which chats the Rail lists, by their live state. */
export type SidebarShow = 'all' | 'needs-you' | 'running' | 'unread'

export interface SidebarView {
  projectSort?: SidebarProjectSort
  chatSort?: SidebarChatSort
  show?: SidebarShow
}

export interface SidebarGroupEntry {
  name: string
  color?: string
  key: string
  collapsed?: boolean
}

export interface SidebarProjectEntry {
  /** The group holding the project; `null` lists it with the ungrouped projects. */
  groupId: string | null
  /**
   * The project's place among its group's (or the ungrouped) projects.
   * Absent: the entry holds only a fold, and the project lists with the
   * unplaced ones, in the host's order.
   */
  key?: string
  /** The project's chat list is folded. Absent: focus mode decides. */
  collapsed?: boolean
}

export interface SidebarFolderEntry {
  projectId: string
  name: string
  color?: string
  key: string
  collapsed?: boolean
}

export interface SidebarChatEntry {
  /** Pinned: the chat lists in its project's Pinned block, by this key. */
  pinKey?: string
  /**
   * The chat's manual place among the unpinned chats. Absent: the chat sorts
   * by its implied key, from its last activity (newest first).
   */
  orderKey?: string
  /** The folder holding the chat. */
  folderId?: string
  /**
   * The chat's manual place inside its folder, kept apart from `orderKey` so
   * leaving the folder puts the chat back where it was among the unpinned.
   * Absent: the chat sorts in the folder by its implied key.
   */
  folderKey?: string
  /** Archived (epoch ms): hidden from the lists, shown in the Archived shelf. */
  archivedAt?: number
}

export interface SidebarSectionEntry {
  collapsed?: boolean
  /** The list shows every row instead of the first few ("Show N more"). */
  showAll?: boolean
}

/**
 * One change to the layout. The client applies it optimistically and writes
 * the result with compare-and-set; when another device wrote first, it applies
 * the same op to the newer record and writes again. Group, project and folder
 * moves name their neighbours by id (`after`: the row it lands under, `before`:
 * the row it lands above; `null` at an end), so a rebase keeps the intent. Chat
 * moves carry their neighbours' sort keys (`lower` above, `upper` below),
 * since an unplaced chat's key is implied by activity the record does not hold.
 */
export type SidebarOp =
  | {
      op: 'addGroup'
      id: string
      name: string
      color?: string
      before: string | null
      after: string | null
    }
  | { op: 'updateGroup'; id: string; name?: string; color?: string }
  | { op: 'removeGroup'; id: string }
  | { op: 'moveGroup'; id: string; before: string | null; after: string | null }
  | {
      op: 'moveProject'
      id: string
      groupId: string | null
      before: string | null
      after: string | null
    }
  /**
   * Replace the groups and place every listed project as `arrangement` lists
   * it: the project list's group and order edits, made as a whole. Projects
   * the arrangement does not list keep their entries.
   */
  | { op: 'arrangeProjects'; arrangement: SidebarArrangement }
  /** Give the projects without an entry one, after the ungrouped projects, in this order. */
  | { op: 'placeProjects'; ids: string[] }
  | { op: 'forgetProject'; id: string }
  | { op: 'setPinned'; id: string; pinned: boolean; lower: string | null; upper: string | null }
  | {
      op: 'moveChat'
      id: string
      /** The block the chat lands in. */
      to: 'pinned' | 'recent'
      folderId: string | null
      lower: string | null
      upper: string | null
    }
  | { op: 'resetChatPosition'; id: string }
  /**
   * File a chat into a folder of the layout (it sorts there by its activity,
   * and leaves Pinned), or take it out of its folder (`null`): it goes back to
   * its place among the unpinned.
   */
  | { op: 'fileChat'; id: string; folderId: string | null }
  | { op: 'setArchived'; id: string; archived: boolean; at: number }
  | { op: 'forgetChat'; id: string }
  | {
      op: 'addFolder'
      id: string
      projectId: string
      name: string
      color?: string
      before: string | null
      after: string | null
    }
  | { op: 'updateFolder'; id: string; name?: string; color?: string }
  | { op: 'removeFolder'; id: string }
  | { op: 'moveFolder'; id: string; before: string | null; after: string | null }
  | {
      op: 'setCollapsed'
      target: 'group' | 'project' | 'folder' | 'section'
      id: string
      collapsed: boolean
    }
  | { op: 'setShowAll'; section: string; showAll: boolean }
  /**
   * Fold (`true`) or unfold (`false`) the chats of these projects, or drop
   * their fold (`null`) so focus mode decides: a row's chevron, Collapse all
   * and Expand all. A project with no entry gets one with no place, so its
   * fold holds and the project lists where it did.
   */
  | { op: 'foldProjects'; ids: string[]; collapsed: boolean | null }
  /** Turning focus mode on drops every project fold, so only the open project shows its chats. */
  | { op: 'setFocusMode'; on: boolean }
  /**
   * Set the view options it names; the ones it leaves out keep their value.
   * A value at its default drops the field (and an empty `view`).
   */
  | {
      op: 'setView'
      projectSort?: SidebarProjectSort
      chatSort?: SidebarChatSort
      show?: SidebarShow
    }

/**
 * The project list as the store holds it: groups in order with their
 * projects, then the projects in no group. Both clients compare the store's
 * arrangement with the layout's and write `arrangeProjects` when they differ.
 */
export interface SidebarArrangement {
  groups: SidebarArrangedGroup[]
  ungrouped: string[]
}

export interface SidebarArrangedGroup {
  id: string
  name: string
  color?: string
  collapsed: boolean
  projectIds: string[]
}
