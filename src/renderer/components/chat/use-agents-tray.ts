import { useMemo } from 'react'
import { useAcpStoreVisible } from '@/hooks/use-acp-visible-store'
import type { BackgroundCommand, SessionId, ToolCall } from '@/lib/acp-api'
import { sessionBackgroundCommands } from './background-commands'
import {
  countSubagents,
  lastUserBoundary,
  type SubagentCounts,
  type SubagentStatus
} from './subagent-strip'
import { useSessionAgentLive } from './subagent-surface-context'
import {
  type BoundaryMessage,
  useBackgroundWait,
  useCurrentTurnSubagents
} from './use-current-turn-subagents'

const NO_MESSAGES: readonly BoundaryMessage[] = []
const EMPTY_TOOL_CALLS: ToolCall[] = []

/** What the agents tray shows for one chat. */
export interface AgentsTrayData {
  /** The current turn's subagents, then older-turn background ones still running. */
  subagents: ToolCall[]
  /** Status per subagent, in row order. */
  statuses: SubagentStatus[]
  counts: SubagentCounts
  /** The background commands the agent left running (and the ended ones). */
  commands: readonly BackgroundCommand[]
  /** Commands still running. */
  runningCommands: number
  /** The header's count words: "3 working · 1 done · 1 failed". */
  summary: string
  /** A subagent or command is still running. */
  anyRunning: boolean
  /** The tray has rows and none of them runs. */
  allSettled: boolean
  /** What a screen reader hears while the tray shows. */
  liveText: string
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? '' : 's'}`
}

/** Count order and words of the subagent summary. */
const COUNT_PARTS: ReadonlyArray<readonly [SubagentStatus, string]> = [
  ['running', 'working'],
  ['done', 'done'],
  ['failed', 'failed'],
  ['stopped', 'stopped']
]

/**
 * The tray header's count words, dot separated. Subagents alone: "3 working ·
 * 1 done · 1 failed". With commands the first subagent count names its noun
 * ("3 agents working · 2 commands running"), so the two groups read apart.
 * Commands alone: "2 commands running", or "2 commands ended" once none runs;
 * ended ones are not counted while another still runs. Empty when the tray has no rows.
 */
export function agentsTraySummary(
  counts: SubagentCounts,
  commands: { running: number; ended: number }
): string {
  const hasCommands = commands.running + commands.ended > 0
  const parts: string[] = []
  for (const [status, word] of COUNT_PARTS) {
    const count = counts[status]
    if (count === 0) continue
    const lead = hasCommands && parts.length === 0
    parts.push(`${lead ? plural(count, 'agent') : count} ${word}`)
  }
  // Ended commands stay in the list but not in the words while others still run.
  if (commands.running > 0) parts.push(`${plural(commands.running, 'command')} running`)
  else if (commands.ended > 0) parts.push(`${plural(commands.ended, 'command')} ended`)
  return parts.join(' · ')
}

/** "Subagents: 3 working, 1 done" and "1 command running in the background", for the live region. */
function liveStatus(
  subagentCount: number,
  counts: SubagentCounts,
  waiting: number,
  runningCommands: number
): string {
  const parts: string[] = []
  if (subagentCount > 0) {
    const words = COUNT_PARTS.filter(([status]) => counts[status] > 0)
      .map(([status, word]) => `${counts[status]} ${word}`)
      .join(', ')
    parts.push(
      waiting > 0 ? `Waiting on ${plural(waiting, 'background subagent')}` : `Subagents: ${words}`
    )
  }
  if (runningCommands > 0) {
    parts.push(
      `${runningCommands === 1 ? '1 command' : `${runningCommands} commands`} running in the background`
    )
  }
  return parts.join('. ')
}

/**
 * The agents tray's data: the chat's subagents (current turn, plus older-turn
 * ones still running in the background), its background commands, and the
 * summary words that join them. Reads the live transcript itself, gated on
 * `isVisible` like the other chat sections, so a hidden tab costs nothing.
 */
export function useAgentsTray(
  sessionId: SessionId,
  turnActive: boolean,
  isVisible: boolean
): AgentsTrayData {
  // The turn rules read only the latest user message, so the tray follows its
  // seq and time and not the transcript: a streamed chunk costs it no render.
  const boundarySeq = useAcpStoreVisible(
    (s) => lastUserBoundary(s.messages?.[sessionId])?.seq,
    isVisible
  )
  const boundaryTime = useAcpStoreVisible(
    (s) => lastUserBoundary(s.messages?.[sessionId])?.timestamp,
    isVisible
  )
  const hasUser = useAcpStoreVisible(
    (s) => lastUserBoundary(s.messages?.[sessionId]) !== null,
    isVisible
  )
  const messages = useMemo<readonly BoundaryMessage[]>(
    () => (hasUser ? [{ role: 'user', seq: boundarySeq, timestamp: boundaryTime }] : NO_MESSAGES),
    [hasUser, boundarySeq, boundaryTime]
  )
  const toolCalls = useAcpStoreVisible(
    (s) => s.toolCalls?.[sessionId] ?? EMPTY_TOOL_CALLS,
    isVisible
  )
  const commands = useAcpStoreVisible(
    (s) => sessionBackgroundCommands(s.sessions?.[sessionId]),
    isVisible
  )
  // No subagent runs once the chat's agent process is gone (#2249).
  const agentLive = useSessionAgentLive(sessionId)
  const { subagents, statuses, backgroundRunning } = useCurrentTurnSubagents(
    toolCalls,
    messages,
    turnActive,
    agentLive
  )
  const waiting = useBackgroundWait(sessionId, backgroundRunning, turnActive)
  // `statuses` is memoized, so the counts keep their identity until a status changes.
  const counts = useMemo(() => countSubagents(statuses), [statuses])

  return useMemo(() => {
    const runningCommands = commands.filter((command) => command.state === 'running').length
    const anyRunning = counts.running > 0 || runningCommands > 0
    const rows = subagents.length + commands.length
    return {
      subagents,
      statuses,
      counts,
      commands,
      runningCommands,
      summary: agentsTraySummary(counts, {
        running: runningCommands,
        ended: commands.length - runningCommands
      }),
      anyRunning,
      allSettled: rows > 0 && !anyRunning,
      liveText: liveStatus(subagents.length, counts, waiting, runningCommands)
    }
  }, [subagents, statuses, counts, commands, waiting])
}
