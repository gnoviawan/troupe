/**
 * The Rail's inline filter (issue #2957): which projects and chats a query
 * keeps. Pure, so the Rune model ports it one to one (`sidebar_layout::filter`),
 * pinned by the `sidebar-layout` store vectors.
 */

/** One project as the filter reads it. */
export interface RailFilterProject {
  name: string
  /** The name of the group holding the project, if any. */
  groupName: string | null
  /** Its listed chats, with the name of the folder holding each (if any). */
  chats: readonly { id: string; title: string; folderName: string | null }[]
  /** Its chat folders, empty ones included: a folder's name matches on its own. */
  folders: readonly { id: string; name: string }[]
}

/** What the filter keeps of a project. */
export interface RailFilterHit {
  /** The project's or its group's name matched: the project lists as it is. */
  all: boolean
  /** The chats whose title, or whose folder's name, matched, in the given order. */
  chatIds: string[]
  /** The folders whose name matched, in the given order, so an empty one still shows. */
  folderIds: string[]
}

/** The query as it is compared: trimmed and lower-cased. Empty: no filter. */
export function normalizeRailFilter(query: string): string {
  return query.trim().toLowerCase()
}

/**
 * What `query` (normalized) keeps of `project`: `null` when nothing of it
 * matches. Matching is a case-insensitive substring of a name or title.
 */
export function matchRailFilter(query: string, project: RailFilterProject): RailFilterHit | null {
  const has = (text: string | null): boolean => text !== null && text.toLowerCase().includes(query)
  const all = has(project.name) || has(project.groupName)
  const chatIds = project.chats
    .filter((chat) => has(chat.title) || has(chat.folderName))
    .map((chat) => chat.id)
  const folderIds = project.folders.filter((folder) => has(folder.name)).map((folder) => folder.id)
  return all || chatIds.length > 0 || folderIds.length > 0 ? { all, chatIds, folderIds } : null
}
