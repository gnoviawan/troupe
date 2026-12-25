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
/**
 * Chats whose window came out of the host's history, so messages may exist
 * before it, each with the first row the host put there. That row's `seq` is
 * its host-log position even under a `turn:` id, whose live rows carry a
 * renderer counter instead.
 */
const durable = new Map<SessionId, Pick<ChatMessage, 'id' | 'seq'> | undefined>()

export function noteDurableHistory(
  sessionId: SessionId,
  first?: Pick<ChatMessage, 'id' | 'seq'>
): void {
  durable.set(sessionId, first ?? durable.get(sessionId))
}

/** The host-log seq of `messageId`, when it is the first row a host payload gave the window. */
export function hostHeadSeq(sessionId: SessionId, messageId: string): number | undefined {
  const first = durable.get(sessionId)
  return first?.id === messageId ? first.seq : undefined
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
}

/** The window itself is gone, not only the session: a kept transcript still pages. */
export function forgetDurableHistory(sessionId: SessionId): void {
  durable.delete(sessionId)
}

/** Test-only: forget every recorded head. */
export function _resetHistoryHeadsForTesting(): void {
  heads.clear()
  durable.clear()
}
