import type {
  SidebarChatSort,
  SidebarLayoutRecord,
  SidebarProjectSort,
  SidebarShow,
  SidebarView
} from '@shared/types/sidebar-layout.types'
import type { SidebarChatLayout } from './view'

/**
 * The Rail's view options (sort and status filter) on the shared layout's
 * `view` field, and the pure orders they give. The Rune model ports them one
 * to one (`sidebar_layout::view_options`), pinned by the `sidebar-layout`
 * store vectors.
 */

/** Every view option with its value: the layout's, else the default. */
export interface RailView {
  projectSort: SidebarProjectSort
  chatSort: SidebarChatSort
  show: SidebarShow
}

export const DEFAULT_RAIL_VIEW: Readonly<RailView> = Object.freeze({
  projectSort: 'manual',
  chatSort: 'activity',
  show: 'all'
})

const VALUES: { readonly [K in keyof RailView]: readonly RailView[K][] } = {
  projectSort: ['manual', 'activity', 'name'],
  chatSort: ['activity', 'created', 'name'],
  show: ['all', 'needs-you', 'running', 'unread']
}

/** The fields in the order the record writes them. */
export const VIEW_FIELDS = ['projectSort', 'chatSort', 'show'] as const

/** Whether `value` is one this build knows for `field` (a later build may write others). */
export function isViewValue<K extends keyof RailView>(
  field: K,
  value: unknown
): value is RailView[K] {
  return (VALUES[field] as readonly unknown[]).includes(value)
}

/** The layout's view options, each at its default where the layout keeps none. */
export function railView(layout: SidebarLayoutRecord | null): RailView {
  const view = layout?.view
  return {
    projectSort: view?.projectSort ?? DEFAULT_RAIL_VIEW.projectSort,
    chatSort: view?.chatSort ?? DEFAULT_RAIL_VIEW.chatSort,
    show: view?.show ?? DEFAULT_RAIL_VIEW.show
  }
}

/** Every option is at its default (Reset to defaults has nothing to do). */
export function isDefaultRailView(view: RailView): boolean {
  return VIEW_FIELDS.every((field) => view[field] === DEFAULT_RAIL_VIEW[field])
}

/**
 * `view` with `changes` applied: a known value at its default drops the field,
 * an unknown one is ignored. `undefined` when nothing is left.
 */
export function nextSidebarView(
  view: SidebarView | undefined,
  changes: Partial<Record<keyof RailView, unknown>>
): SidebarView | undefined {
  const merged: Record<string, string> = {}
  for (const field of VIEW_FIELDS) {
    const change = changes[field]
    const value = change !== undefined && isViewValue(field, change) ? change : view?.[field]
    if (value !== undefined && value !== DEFAULT_RAIL_VIEW[field]) merged[field] = value
  }
  return Object.keys(merged).length > 0 ? (merged as SidebarView) : undefined
}

const NAME_COLLATOR = new Intl.Collator('en', { numeric: true, sensitivity: 'base' })

/**
 * Names in the order the Rail sorts them: case-insensitive, digit runs by
 * their number (`chat 2` before `chat 10`). Rune's `compare_names` gives the
 * same order for ASCII names (whitespace, then punctuation, digits, letters);
 * past ASCII, ICU here folds accents (`é` with `e`) where Rune compares
 * lower-cased code points.
 */
export function compareNames(left: string, right: string): number {
  return Math.sign(NAME_COLLATOR.compare(left, right))
}

/** One project as the project sort reads it. */
export interface SortableProject {
  id: string
  name: string
  /** Epoch ms of the newest activity of its chats (0: none). */
  lastActivityAt: number
}

/**
 * `projects`' ids in `sort` order. Manual keeps the given order (the layout's);
 * Recent activity lists the newest first; Name by {@link compareNames}. Ties
 * keep the given order.
 */
export function sortProjectIds(
  projects: readonly SortableProject[],
  sort: SidebarProjectSort
): string[] {
  const indexed = projects.map((project, at) => ({ project, at }))
  if (sort === 'activity') {
    indexed.sort((a, b) => b.project.lastActivityAt - a.project.lastActivityAt || a.at - b.at)
  } else if (sort === 'name') {
    indexed.sort((a, b) => compareNames(a.project.name, b.project.name) || a.at - b.at)
  }
  return indexed.map(({ project }) => project.id)
}

/** One chat as the chat sort reads it. */
export interface SortableChat {
  id: string
  title: string
  /** Epoch ms the chat was created. */
  createdAt: number
}

const byId = (left: string, right: string): number => (left < right ? -1 : left > right ? 1 : 0)

/**
 * The chat layout with its unpinned lists (each folder's and the rest) in
 * `sort` order: Recent activity leaves it as the layout gives it (manual places
 * over activity); Created lists the newest first; Name by {@link compareNames}.
 * Ties go by id. Pinned and Archived keep their order. A chat `chats` does not
 * describe sorts as created at 0 with an empty title.
 */
export function sortChatLayout(
  chatLayout: SidebarChatLayout,
  sort: SidebarChatSort,
  chats: readonly SortableChat[]
): SidebarChatLayout {
  if (sort === 'activity') return chatLayout
  const info = new Map(chats.map((chat) => [chat.id, chat]))
  const compare =
    sort === 'created'
      ? (left: string, right: string) =>
          (info.get(right)?.createdAt ?? 0) - (info.get(left)?.createdAt ?? 0) || byId(left, right)
      : (left: string, right: string) =>
          compareNames(info.get(left)?.title ?? '', info.get(right)?.title ?? '') ||
          byId(left, right)
  return {
    ...chatLayout,
    folders: chatLayout.folders.map((folder) => ({
      ...folder,
      chatIds: [...folder.chatIds].sort(compare)
    })),
    recent: [...chatLayout.recent].sort(compare)
  }
}

/**
 * The order to draw while the Rail holds its order (the pointer is on it):
 * the rows of `previous` that are still listed stay where they were, and a new
 * row goes in at its place in `next` (after the rows `next` lists above it).
 */
export function holdOrder(previous: readonly string[], next: readonly string[]): string[] {
  const listed = new Set(next)
  const out = previous.filter((id) => listed.has(id))
  const kept = new Set(out)
  next.forEach((id, at) => {
    if (kept.has(id)) return
    // Lands under the nearest row above it in `next` that is already drawn.
    let anchor = -1
    for (let back = at - 1; back >= 0; back--) {
      const index = out.indexOf(next[back]!)
      if (index !== -1) {
        anchor = index
        break
      }
    }
    out.splice(anchor + 1, 0, id)
    kept.add(id)
  })
  return out
}

/** A chat's live state as the Rail's row shows it (`liveStateOf`). */
export type RailChatState = 'needs-you' | 'running' | 'done' | 'idle'

const SHOWN_STATE: Record<Exclude<SidebarShow, 'all'>, RailChatState> = {
  'needs-you': 'needs-you',
  running: 'running',
  unread: 'done'
}

/**
 * The ids of `chats` that Show only `show` keeps, in the given order, with the
 * open chat always kept: `null` while it shows all, empty when nothing matches.
 */
export function matchRailShow(
  show: SidebarShow,
  chats: readonly { id: string; state: RailChatState }[],
  openChatId: string | null
): string[] | null {
  if (show === 'all') return null
  const state = SHOWN_STATE[show]
  return chats.filter((chat) => chat.state === state || chat.id === openChatId).map((c) => c.id)
}
