import type { SidebarLayoutRecord } from '@shared/types/sidebar-layout.types'
import { useMemo } from 'react'
import {
  orderedChatIds,
  ownEntry,
  planChatMove,
  planChatPin,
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

/** What a chat row's menu and keys can do to its place. */
export interface ChatArrange {
  pinned: boolean
  /** The chat has a manual place among the unpinned ones (Reset position applies). */
  placed: boolean
  canMoveUp: boolean
  canMoveDown: boolean
  pin: (pinned: boolean) => void
  move: (step: -1 | 1) => void
  reset: () => void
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
          const op = planChatMove(layout, projectId, chats, chatId, step)
          if (!op) return
          logRailEvent(`move chat ${chatId} ${step < 0 ? 'up' : 'down'}`)
          dispatchSidebarOp(op)
        },
        reset: () => {
          logRailEvent(`reset chat position ${chatId}`)
          dispatchSidebarOp({ op: 'resetChatPosition', id: chatId })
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
