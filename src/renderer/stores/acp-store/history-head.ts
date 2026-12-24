/**
 * Which message starts each chat's history, once the renderer has proven it:
 * a reopen that installed the whole conversation, or a scroll-back that found
 * nothing older. A chat's loaded window holds its whole history exactly when
 * its first message is that head. A trim or a page of older messages moves
 * the first message, so the proof lapses on its own.
 */
import type { SessionId } from '@/lib/acp-api'
import type { ChatMessage } from './types'

const heads = new Map<SessionId, string>()
/** Chats whose window came out of the host's history, so messages may exist before it. */
const durable = new Set<SessionId>()

export function noteDurableHistory(sessionId: SessionId): void {
  durable.add(sessionId)
}

/** Record that `messageId` is the first message of `sessionId`'s history. */
export function noteHistoryHead(sessionId: SessionId, messageId: string | undefined): void {
  if (messageId) heads.set(sessionId, messageId)
}

/** True when `messages` (the chat's loaded window) starts at its history's head. */
export function isHistoryHeadLoaded(
  sessionId: SessionId,
  messages: readonly Pick<ChatMessage, 'id'>[] | undefined
): boolean {
  const first = messages?.[0]
  return first !== undefined && heads.get(sessionId) === first.id
}

/**
 * True when older messages may be left to page in: the window came out of the
 * host's history and nothing proves it starts at the first message. A chat that
 * only ran live has nothing older.
 */
export function hasUnloadedHistory(
  sessionId: SessionId,
  messages: readonly Pick<ChatMessage, 'id'>[] | undefined
): boolean {
  return durable.has(sessionId) && !isHistoryHeadLoaded(sessionId, messages)
}

export function forgetHistoryHead(sessionId: SessionId): void {
  heads.delete(sessionId)
  durable.delete(sessionId)
}

/** Test-only: forget every recorded head. */
export function _resetHistoryHeadsForTesting(): void {
  heads.clear()
  durable.clear()
}
