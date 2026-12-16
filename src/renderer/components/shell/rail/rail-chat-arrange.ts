import type { SidebarLayoutRecord, SidebarOp } from '@shared/types/sidebar-layout.types'
import { useMemo } from 'react'
import {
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

const chatsOf = (cards: readonly ChatCardData[]): SidebarChat[] =>
  cards.map((card) => ({ id: card.entry.id, lastActivityAt: card.entry.lastActivityAt }))

/** `cards` in the order the layout gives them (activity order without one). */
export function orderChatCards(
  cards: ChatCardData[],
  layout: SidebarLayoutRecord | null,
  projectId: string
): ChatCardData[] {
  if (!layout) return cards
  const byId = new Map(cards.map((card) => [card.entry.id, card]))
  return orderedChatIds(layout, projectId, chatsOf(cards)).flatMap((id) => {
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
  const byId = new Map(cards.map((card) => [card.entry.id, card]))
  return layoutSidebarChats(layout, projectId, chatsOf(cards)).archived.flatMap((id) => {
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
    const chats = chatsOf(cards)
    return (chatId: string): ChatArrange => {
      const entry = ownEntry(layout.chats, chatId)
      return {
        pinned: entry?.pinKey !== undefined,
        archived: entry?.archivedAt !== undefined,
        placed: entry?.orderKey !== undefined,
        canMoveUp: planChatMove(layout, projectId, chats, chatId, -1) !== null,
        canMoveDown: planChatMove(layout, projectId, chats, chatId, 1) !== null,
        pin: (pinned) => {
          const op = planChatPin(layout, projectId, chats, chatId, pinned)
          if (!op) return
          logRailEvent(`${pinned ? 'pin' : 'unpin'} chat ${chatId}`)
          dispatchSidebarOp(op)
        },
        move: (step) => {
          const ops = planChatMove(layout, projectId, chats, chatId, step)
          if (!ops) return
          logRailEvent(`move chat ${chatId} ${step < 0 ? 'up' : 'down'}`)
          for (const op of ops) dispatchSidebarOp(op)
        },
        reset: () => {
          logRailEvent(`reset chat position ${chatId}`)
          dispatchSidebarOp({ op: 'resetChatPosition', id: chatId })
        },
        archive: (archived) => {
          logRailEvent(`${archived ? 'archive' : 'unarchive'} chat ${chatId}`)
          dispatchSidebarOp({ op: 'setArchived', id: chatId, archived, at: Date.now() })
        },
        takes: (draggedId) =>
          entry?.archivedAt === undefined &&
          draggedId !== chatId &&
          chats.some((chat) => chat.id === draggedId),
        drop: (draggedId, edge) => {
          const ops = planChatDrop(layout, projectId, chats, draggedId, chatId, edge)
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
export function chatMoveKey(event: { altKey: boolean; key: string }): -1 | 1 | null {
  if (!event.altKey) return null
  if (event.key === 'ArrowUp') return -1
  if (event.key === 'ArrowDown') return 1
  return null
}
