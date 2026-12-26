/**
 * The tool calls of an older transcript page. A page of the host carries the
 * calls between its messages; scroll-up lands them with those messages.
 */
import type { SessionId, ToolCall } from '@/lib/acp-api'
import { restoredToolCalls, type SessionPayload } from '@/lib/acp-history-persistence'
import {
  dropHiddenToolCalls,
  fileChangeSummary,
  MAX_LIVE_TOOL_CALLS,
  partitionTranscriptTurns,
  trimLiveToolCalls
} from './helpers'
import { withSubagentIngest } from './subagent-transcript'
import type { ChatMessage } from './types'

/**
 * Per session, how many tool calls scroll-up holds above the live bound. The
 * tool-call twin of the message backfill allowance, reset with it.
 */
const backfilledCalls = new Map<SessionId, number>()

export function forgetBackfilledCalls(sessionId: SessionId): void {
  backfilledCalls.delete(sessionId)
}

export function _resetBackfilledCallsForTesting(): void {
  backfilledCalls.clear()
}

const liveCount = (calls: ToolCall[]): number =>
  calls.reduce((count, call) => (call.restoredSummary ? count : count + 1), 0)

/** {@link trimLiveToolCalls} at the session's bound: the live one plus what scroll-up holds. */
export function trimSessionToolCalls(sessionId: SessionId, calls: ToolCall[]): ToolCall[] {
  return trimLiveToolCalls(calls, MAX_LIVE_TOOL_CALLS + (backfilledCalls.get(sessionId) ?? 0))
}

/** The page's calls from `first`, its oldest shown message, up to `before`, where the window starts. */
export function pageToolCalls(
  payload: SessionPayload,
  first: ChatMessage | undefined,
  before: number
): ToolCall[] {
  const from = first?.seq
  if (typeof from !== 'number') return []
  const { visible, hidden } = partitionTranscriptTurns(payload.messages)
  return dropHiddenToolCalls(restoredToolCalls(payload), visible, hidden)
    .filter((call) => typeof call.seq === 'number' && call.seq >= from && call.seq < before)
    .map(withSubagentIngest)
}

/**
 * `calls` with a page's calls in front. A call the window already shows stays
 * as it is; one it kept only as a file-change summary becomes its card.
 */
export function prependToolCalls(
  sessionId: SessionId,
  calls: ToolCall[],
  page: ToolCall[]
): ToolCall[] {
  const shown = new Set(calls.filter((call) => !call.restoredSummary).map((c) => c.toolCallId))
  const added = page.filter((call) => !shown.has(call.toolCallId))
  if (added.length === 0) return calls
  const addedIds = new Set(added.map((call) => call.toolCallId))
  const merged = [...added, ...calls.filter((call) => !addedIds.has(call.toolCallId))]
  backfilledCalls.set(sessionId, Math.max(0, liveCount(merged) - MAX_LIVE_TOOL_CALLS))
  return merged
}

/**
 * The calls that stay once the window dropped its messages before `head`: a
 * dropped turn takes its calls along, except a subagent and its calls, and a
 * file change, which stays as its summary.
 */
export function dropCallsBefore(
  sessionId: SessionId,
  calls: ToolCall[],
  head: ChatMessage | undefined
): ToolCall[] {
  const from = head?.seq
  const kept =
    typeof from !== 'number'
      ? calls
      : calls.flatMap((call) => {
          const outside = typeof call.seq === 'number' && call.seq < from
          const settled = call.status === 'completed' || call.status === 'failed'
          if (!outside || !settled || call.restoredSummary) return [call]
          if (call.subagent || call.parentToolCallId) return [call]
          return fileChangeSummary(call) ?? []
        })
  backfilledCalls.set(sessionId, Math.max(0, liveCount(kept) - MAX_LIVE_TOOL_CALLS))
  return kept
}
