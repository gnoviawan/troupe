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

export function forgetHistoryHead(sessionId: SessionId): void {
  heads.delete(sessionId)
}

/** Test-only: forget every recorded head. */
export function _resetHistoryHeadsForTesting(): void {
  heads.clear()
}
