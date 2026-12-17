import type { SidebarLayoutRecord, SidebarOp } from '@shared/types/sidebar-layout.types'
import { useMemo } from 'react'
import {
  chatMoveBlocks,
  layoutSidebarChats,
  orderedChatIds,
  ownEntry,
  planChatMove,
  planChatPin,
  planChatPlace,
  type SidebarChat
} from '@/lib/sidebar-layout'
import { dispatchSidebarOp, useSidebarLayout } from '@/stores/sidebar-layout-store'
import type { ChatCardData } from '../chat-cards'
import { logRailEvent } from '../shell-log'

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

/** `cards` in the order the layout gives them (activity order without one). */
export function orderChatCards(
  cards: ChatCardData[],
  layout: SidebarLayoutRecord | null,
  projectId: string
): ChatCardData[] {
  if (!layout) return cards
  const byId = new Map(cards.map((card) => [layoutChatId(layout, card), card]))
  return orderedChatIds(layout, projectId, chatsOf(layout, cards)).flatMap((id) => {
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
 * block: a drop on a pinned row pins the chat there, a drop on another row
 * unpins it there. `null` when the drop changes nothing or either chat is
 * not one of the project's (a chat in a folder takes no drop yet).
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
  const { pinned, recent } = layoutSidebarChats(layout, projectId, chats)
  const to = pinned.includes(targetId) ? 'pinned' : recent.includes(targetId) ? 'recent' : null
  if (!to) return null
  const block = to === 'pinned' ? pinned : recent
  const rest = block.filter((id) => id !== draggedId)
  const index = rest.indexOf(targetId) + (edge === 'after' ? 1 : 0)
  // Dropped back where it is: nothing to write.
  if (block.includes(draggedId) && block.indexOf(draggedId) === index) return null
  return planChatPlace(layout, projectId, chats, draggedId, to, index)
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
  /** The chat has a manual place among the unpinned ones (Reset position applies). */
  placed: boolean
  canMoveUp: boolean
  canMoveDown: boolean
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
    // Whether a row can move comes from its place in its block, so listing
    // the rows builds no move plan; the plan is built when the row moves.
    const room = new Map<string, { up: boolean; down: boolean }>()
    for (const block of chatMoveBlocks(layoutSidebarChats(layout, projectId, chats))) {
      block.forEach((id, at) => {
        room.set(id, { up: at > 0, down: at < block.length - 1 })
      })
    }
    return (chatId: string): ChatArrange => {
      // Ops go under the id the entry is kept under, so a switched chat keeps its place.
      const id = layoutIds.get(chatId) ?? chatId
      const entry = ownEntry(layout.chats, id)
      return {
        pinned: entry?.pinKey !== undefined,
        archived: entry?.archivedAt !== undefined,
        placed: entry?.orderKey !== undefined,
        canMoveUp: room.get(id)?.up ?? false,
        canMoveDown: room.get(id)?.down ?? false,
        pin: (pinned) => {
          const op = planChatPin(layout, projectId, chats, id, pinned)
          if (!op) return
          logRailEvent(`${pinned ? 'pin' : 'unpin'} chat ${chatId}`)
          dispatchSidebarOp(op)
        },
        move: (step) => {
          const ops = planChatMove(layout, projectId, chats, id, step)
          if (!ops) return
          logRailEvent(`move chat ${chatId} ${step < 0 ? 'up' : 'down'}`)
          for (const op of ops) dispatchSidebarOp(op)
        },
        reset: () => {
          logRailEvent(`reset chat position ${chatId}`)
          dispatchSidebarOp({ op: 'resetChatPosition', id })
        },
        takes: (draggedId) => {
          const dragged = layoutIds.get(draggedId) ?? draggedId
          return (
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
