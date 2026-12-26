/**
 * The prompts this client sent that a recovery snapshot can't have: the one
 * that still waits for the host, and those the host refused. The snapshot
 * replaces the transcript with the host's log, so without this their messages
 * would leave the chat. Rune does the same (`keep_unheard_prompts` in
 * `apps/rune/crates/model/src/acp/reconcile.rs`).
 */

import type { SessionId } from '@/lib/acp-api'
import { activeWirePromptTurns, nextSeq, refusedPromptTurns } from './shared-state'
import type { ChatMessage } from './types'

const TURN = 'turn:'

/**
 * `installed` with those of `shown` that belong to such a prompt, each before
 * the first message that came after it, else at the end.
 */
export function withUnheardPrompts(
  sessionId: SessionId,
  shown: readonly ChatMessage[],
  installed: readonly ChatMessage[],
  logged: ReadonlySet<string>
): ChatMessage[] {
  const waiting = activeWirePromptTurns.get(sessionId)
  const out = [...installed]
  for (let at = shown.length - 1; at >= 0; at--) {
    const message = shown[at]
    if (!message.id.startsWith(TURN)) continue
    const turnId = message.id.slice(TURN.length)
    if (logged.has(turnId) || (turnId !== waiting && !refusedPromptTurns.has(turnId))) continue
    const after = new Set(shown.slice(at + 1).map((other) => other.id))
    const before = out.findIndex((other) => after.has(other.id))
    if (before === -1) {
      out.push({ ...message, seq: nextSeq() })
      continue
    }
    // Between its neighbors: the timeline sorts by `seq`.
    const next = out[before].seq
    const previous = before > 0 ? out[before - 1].seq : undefined
    const seq =
      next === undefined ? undefined : next - Math.min(next - (previous ?? next - 1), 1) / 2
    out.splice(before, 0, { ...message, seq })
  }
  return out
}

/** Whether the chat's last message is a refused one: its error and Retry still apply. */
export function endsWithRefusedPrompt(messages: readonly ChatMessage[]): boolean {
  const id = messages.at(-1)?.id
  return !!id?.startsWith(TURN) && refusedPromptTurns.has(id.slice(TURN.length))
}
