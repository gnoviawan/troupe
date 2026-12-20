import type {
  SidebarChatSort,
  SidebarLayoutRecord,
  SidebarOp
} from '@shared/types/sidebar-layout.types'
import { useMemo } from 'react'
import {
  chatMoveBlocks,
  inHeldFolder,
  layoutSidebarChats,
  orderedChatIds,
  ownEntry,
  planChatMove,
  planChatPin,
  planChatPlace,
  railView,
  type SidebarChat,
  type SidebarChatLayout,
  sortChatLayout
} from '@/lib/sidebar-layout'
import { dispatchSidebarOp, useSidebarLayout } from '@/stores/sidebar-layout-store'
import type { ChatCardData } from '../chat-cards'
import { logRailEvent } from '../shell-log'
import { createChatFolder } from './rail-chat-folders'

/**
 * Pins and manual order of a project's chats (issue #2957), on the shared
 * sidebar layout: the Pinned block first, then the rest by their manual place
 * or their activity. Before the record is read, chats keep activity order and
 * offer no pin or move.
 */

/**
 * The id a chat's shared layout entry is under. An agent switch folds the old
 * session into a row keyed by the new one (`chainIds`, oldest first), while the
 * entry stays under the id it was written for: the newest member that has an
 * entry carries the chat's place, and a chat with none uses its row id.
 */
export function layoutChatId(layout: SidebarLayoutRecord, card: ChatCardData): string {
  const chain = card.entry.chainIds ?? []
  for (let at = chain.length - 1; at >= 0; at--) {
    if (ownEntry(layout.chats, chain[at]!) !== undefined) return chain[at]!
  }
  return card.entry.id
}

const chatsOf = (layout: SidebarLayoutRecord, cards: readonly ChatCardData[]): SidebarChat[] =>
  cards.map((card) => ({
    id: layoutChatId(layout, card),
    lastActivityAt: card.entry.lastActivityAt
  }))

/**
 * The project's chat layout in the chat sort's order: Recent activity is the
 * layout's own (manual places over activity); Created and Name sort the
 * unpinned lists, Pinned stays on top as it is.
 */
function sortedChatLayout(
  layout: SidebarLayoutRecord,
  projectId: string,
  cards: readonly ChatCardData[],
  sort: SidebarChatSort
): SidebarChatLayout {
  const arranged = layoutSidebarChats(layout, projectId, chatsOf(layout, cards))
  if (sort === 'activity') return arranged
  const sortables = cards.map((card) => ({
    id: layoutChatId(layout, card),
    title: card.entry.title,
    createdAt: card.entry.createdAt ?? 0
  }))
  return sortChatLayout(arranged, sort, sortables)
}

/**
 * `cards` in the order the layout gives them (activity order without one),
 * the unpinned in the chat sort's order.
 */
export function orderChatCards(
  cards: ChatCardData[],
  layout: SidebarLayoutRecord | null,
  projectId: string,
  sort: SidebarChatSort = 'activity'
): ChatCardData[] {
  if (!layout) return cards
  const byId = new Map(cards.map((card) => [layoutChatId(layout, card), card]))
  const ids =
    sort === 'activity'
      ? orderedChatIds(layout, projectId, chatsOf(layout, cards))
      : (({ pinned, folders, recent }) => [
          ...pinned,
          ...folders.flatMap((f) => f.chatIds),
          ...recent
        ])(sortedChatLayout(layout, projectId, cards, sort))
  return ids.flatMap((id) => {
    const card = byId.get(id)
    return card ? [card] : []
  })
}

/** Which half of a chat row a dragged chat is over: it lands above or below the row. */
export type ChatDropEdge = 'before' | 'after'

/** The half of a row (its client rect) that `clientY` is in. */
export function chatDropEdge(clientY: number, rect: { top: number; height: number }): ChatDropEdge {
  return clientY < rect.top + rect.height / 2 ? 'before' : 'after'
}

/**
 * The ops that drop `draggedId` above or below `targetId`, in the target's
 * block: a drop on a pinned row pins the chat there, a drop on a row in a
 * folder files it there, a drop on another row puts it among the unpinned
 * there. `null` when the drop changes nothing or either chat is not one of
 * the project's.
 */
export function planChatDrop(
  layout: SidebarLayoutRecord,
  projectId: string,
  chats: readonly SidebarChat[],
  draggedId: string,
  targetId: string,
  edge: ChatDropEdge
): SidebarOp[] | null {
  if (draggedId === targetId) return null
  const { pinned, folders, recent } = layoutSidebarChats(layout, projectId, chats)
  const folder = folders.find((f) => f.chatIds.includes(targetId))
  const to = pinned.includes(targetId)
    ? 'pinned'
    : folder || recent.includes(targetId)
      ? 'recent'
      : null
  if (!to) return null
  const block = to === 'pinned' ? pinned : (folder?.chatIds ?? recent)
  const rest = block.filter((id) => id !== draggedId)
  const index = rest.indexOf(targetId) + (edge === 'after' ? 1 : 0)
  // Dropped back where it is: nothing to write.
  if (block.includes(draggedId) && block.indexOf(draggedId) === index) return null
  return planChatPlace(layout, projectId, chats, draggedId, to, index, folder?.id ?? null)
}

/** One row of a project's chat list: a chat, or a folder row above its chats. */
export type RailChatListRow =
  | { kind: 'chat'; card: ChatCardData }
  | { kind: 'folder'; id: string; name: string; count: number; collapsed: boolean }

/**
 * A project's chat list as the Rail draws it: the Pinned block, each folder's
 * row with its chats under it (none while it is folded), then the rest. With
 * no layout, or `flat` (the collapsed Rail, which has no folder rows), the
 * chats in `cards`' order. `cards` holds the project's listed chats.
 * `keptFolders` (the Rail filter keeps only some chats; `null` while it is
 * off): a folder shows only when it holds one of them or is listed there (its
 * own name matched, or it is being named), and unfolded.
 * `keepChatId` stays under its folder's row while the folder is folded: the
 * chat being renamed, whose field must show (F2 on the collapsed Rail's flat
 * icons can start it on any chat). `sort`: the chat sort the unpinned follow.
 */
export function railChatListRows(
  cards: readonly ChatCardData[],
  layout: SidebarLayoutRecord | null,
  projectId: string,
  flat = false,
  keptFolders: readonly string[] | null = null,
  keepChatId: string | null = null,
  sort: SidebarChatSort = 'activity'
): RailChatListRow[] {
  const filtered = keptFolders !== null
  const chat = (card: ChatCardData): RailChatListRow => ({ kind: 'chat', card })
  if (!layout || flat) return cards.map(chat)
  const byId = new Map(cards.map((card) => [layoutChatId(layout, card), card]))
  const chatRows = (ids: readonly string[]): RailChatListRow[] =>
    ids.flatMap((id) => {
      const card = byId.get(id)
      return card ? [chat(card)] : []
    })
  const keepCard =
    keepChatId === null ? undefined : cards.find((card) => card.entry.id === keepChatId)
  const keepId = keepCard ? layoutChatId(layout, keepCard) : null
  const { pinned, folders, recent } = sortedChatLayout(layout, projectId, cards, sort)
  return [
    ...chatRows(pinned),
    ...folders.flatMap((f): RailChatListRow[] => {
      if (filtered && f.chatIds.length === 0 && !keptFolders.includes(f.id)) return []
      const collapsed = !filtered && f.folder.collapsed === true
      const row: RailChatListRow = {
        kind: 'folder',
        id: f.id,
        name: f.folder.name,
        count: f.chatIds.length,
        collapsed
      }
      const shown = collapsed ? f.chatIds.filter((id) => id === keepId) : f.chatIds
      return [row, ...chatRows(shown)]
    }),
    ...chatRows(recent)
  ]
}

/**
 * The archived of `cards`, newest archive first: the project's Archived
 * shelf. None without a layout.
 */
export function archivedChatCards(
  cards: ChatCardData[],
  layout: SidebarLayoutRecord | null,
  projectId: string
): ChatCardData[] {
  if (!layout) return []
  const byId = new Map(cards.map((card) => [layoutChatId(layout, card), card]))
  return layoutSidebarChats(layout, projectId, chatsOf(layout, cards)).archived.flatMap((id) => {
    const card = byId.get(id)
    return card ? [card] : []
  })
}

/** What a chat row's menu and keys can do to its place. */
export interface ChatArrange {
  pinned: boolean
  /** In the Archived shelf, out of the lists (Unarchive brings it back where it was). */
  archived: boolean
  /** The chat has a manual place in its list, its folder or the unpinned (Reset position applies). */
  placed: boolean
  /** The folder holding the chat, or `null`. */
  folderId: string | null
  /** The project's folders, in order: "Move to folder" offers them. */
  folders: { id: string; name: string }[]
  /** File the chat into a folder, or take it out of its folder (`null`). */
  file: (folderId: string | null) => void
  /** File the chat into a new folder, whose name field opens. */
  fileNew: () => void
  canMoveUp: boolean
  canMoveDown: boolean
  /**
   * The chat sort is Created or Name, so the unpinned rows have no manual
   * order: Move up, Move down, Reset position and drops between rows are off.
   */
  sortLocked: boolean
  pin: (pinned: boolean) => void
  move: (step: -1 | 1) => void
  reset: () => void
  /** Archive (`true`) or unarchive (`false`) the chat. */
  archive: (archived: boolean) => void
  /** Whether `draggedId` can drop on this row: another chat of this project. */
  takes: (draggedId: string) => boolean
  /** Drop `draggedId` above or below this row; `false` when nothing changed. */
  drop: (draggedId: string, edge: ChatDropEdge) => boolean
}

/**
 * The arrange actions of each chat of a project, or `undefined` for every
 * chat while there is no shared layout.
 */
export function useChatArrange(
  projectId: string,
  cards: readonly ChatCardData[]
): (chatId: string) => ChatArrange | undefined {
  const layout = useSidebarLayout()
  return useMemo(() => {
    if (!layout) return () => undefined
    const chats = chatsOf(layout, cards)
    const layoutIds = new Map(cards.map((card, at) => [card.entry.id, chats[at]!.id]))
    const arrangement = layoutSidebarChats(layout, projectId, chats)
    // Under Created or Name the unpinned rows follow the sort; Pinned keeps its manual order.
    const sorted = railView(layout).chatSort !== 'activity'
    const folders = arrangement.folders
    const folderList = folders.map((f) => ({ id: f.id, name: f.folder.name }))
    // Whether a row can move comes from its place in its block, so listing
    // the rows builds no move plan; the plan is built when the row moves.
    const room = new Map<string, { up: boolean; down: boolean }>()
    for (const block of chatMoveBlocks(arrangement)) {
      block.forEach((id, at) => {
        room.set(id, { up: at > 0, down: at < block.length - 1 })
      })
    }
    return (chatId: string): ChatArrange => {
      // Ops go under the id the entry is kept under, so a switched chat keeps its place.
      const id = layoutIds.get(chatId) ?? chatId
      const entry = ownEntry(layout.chats, id)
      const inFolder = inHeldFolder(layout, entry)
      const sortLocked = sorted && entry?.pinKey === undefined
      return {
        pinned: entry?.pinKey !== undefined,
        archived: entry?.archivedAt !== undefined,
        placed: (inFolder ? entry?.folderKey : entry?.orderKey) !== undefined,
        folderId: folders.find((f) => f.chatIds.includes(id))?.id ?? null,
        folders: folderList,
        file: (folderId) => {
          logRailEvent(folderId === null ? 'unfile chat' : 'file chat into a folder')
          dispatchSidebarOp({ op: 'fileChat', id, folderId })
        },
        fileNew: () => {
          createChatFolder(layout, projectId, id)
        },
        canMoveUp: !sortLocked && (room.get(id)?.up ?? false),
        canMoveDown: !sortLocked && (room.get(id)?.down ?? false),
        sortLocked,
        pin: (pinned) => {
          const op = planChatPin(layout, projectId, chats, id, pinned)
          if (!op) return
          logRailEvent(`${pinned ? 'pin' : 'unpin'} chat ${chatId}`)
          dispatchSidebarOp(op)
        },
        move: (step) => {
          if (sortLocked) {
            logRailEvent(`move chat ${chatId} ignored: chats sort by ${railView(layout).chatSort}`)
            return
          }
          const ops = planChatMove(layout, projectId, chats, id, step)
          if (!ops) return
          logRailEvent(`move chat ${chatId} ${step < 0 ? 'up' : 'down'}`)
          for (const op of ops) dispatchSidebarOp(op)
        },
        reset: () => {
          if (sortLocked) return
          logRailEvent(`reset chat position ${chatId}`)
          dispatchSidebarOp({ op: 'resetChatPosition', id })
        },
        takes: (draggedId) => {
          const dragged = layoutIds.get(draggedId) ?? draggedId
          return (
            !sortLocked &&
            entry?.archivedAt === undefined &&
            dragged !== id &&
            chats.some((chat) => chat.id === dragged)
          )
        },
        archive: (archived) => {
          logRailEvent(`${archived ? 'archive' : 'unarchive'} chat ${chatId}`)
          dispatchSidebarOp({ op: 'setArchived', id, archived, at: Date.now() })
        },
        drop: (draggedId, edge) => {
          if (sortLocked) return false
          const dragged = layoutIds.get(draggedId) ?? draggedId
          const ops = planChatDrop(layout, projectId, chats, dragged, id, edge)
          if (!ops) return false
          logRailEvent(`drop chat ${draggedId} ${edge} ${chatId}`)
          for (const op of ops) dispatchSidebarOp(op)
          return true
        }
      }
    }
  }, [layout, projectId, cards])
}

/** Alt+↑ / Alt+↓ on a chat row moves it one row (`null`: not a move key). */
export function chatMoveKey(event: {
  altKey: boolean
  key: string
  shiftKey?: boolean
  ctrlKey?: boolean
  metaKey?: boolean
}): -1 | 1 | null {
  // Rune accepts Alt alone. Shift, Ctrl or Meta with Alt is not a move.
  if (!event.altKey || event.shiftKey || event.ctrlKey || event.metaKey) return null
  if (event.key === 'ArrowUp') return -1
  if (event.key === 'ArrowDown') return 1
  return null
}
