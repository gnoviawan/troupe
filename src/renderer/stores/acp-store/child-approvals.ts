/**
 * An orchestrated subagent runs as its own host agent and raises its
 * approvals, questions and elicitations under its chat's session, as itself
 * (`agentId` is the child's, matching its record's `agent.agentId`). Those
 * prompts belong to the subagent's run, not to the chat's turn: a turn end
 * drops only the prompts of the agent whose turn it was, and the run's settle
 * card dismisses the run's own. The host releases its relay tickets by the
 * same key.
 */

import type { AgentId, ElicitationCancelledEvent, SessionId } from '@/lib/acp-api'
import { logFrontendError } from '@/lib/log-api'
import { noteRequestClosed } from './pending-permission-sync'
import { parseSubagent } from './subagent-lifecycle'
import type { AcpState } from './types'

type PromptKeys = 'pendingPermissions' | 'pendingQuestions' | 'pendingElicitations'

/** Remove the pending prompts `agentId` raised in `sessionId`, except those `keep` names. */
export function dropAgentPromptsInSession<T extends { sessionId: SessionId; agentId: AgentId }>(
  pending: Record<string, T>,
  sessionId: SessionId,
  agentId: AgentId,
  keep?: (id: string) => boolean
): Record<string, T> {
  const next = { ...pending }
  for (const id of Object.keys(next)) {
    if (next[id].sessionId === sessionId && next[id].agentId === agentId && !keep?.(id)) {
      delete next[id]
    }
  }
  return next
}

/**
 * Prompts of native subagents (`subagentId`), oldest first. The host announces
 * the end of each, so a turn end leaves them. A mark outlives its prompt while
 * an answer is on its way.
 */
const nativeChildPrompts = new Set<string>()
const MAX_NATIVE_CHILD_PROMPTS = 256

export function noteNativeChildPrompt(id: string, subagentId: string | undefined): void {
  if (!subagentId) return
  nativeChildPrompts.add(id)
  if (nativeChildPrompts.size > MAX_NATIVE_CHILD_PROMPTS) {
    for (const oldest of nativeChildPrompts) {
      nativeChildPrompts.delete(oldest)
      break
    }
  }
}

/** Remove the prompts that end with `agentId`'s turn in `sessionId`. */
export function dropTurnPrompts<T extends { sessionId: SessionId; agentId: AgentId }>(
  pending: Record<string, T>,
  sessionId: SessionId,
  agentId: AgentId
): Record<string, T> {
  return dropAgentPromptsInSession(pending, sessionId, agentId, (id) => nativeChildPrompts.has(id))
}

/** `acp:elicitation_cancelled`: drop that elicitation. */
export function dismissCancelledElicitation(
  set: (fn: (state: AcpState) => Partial<AcpState>) => void,
  { requestId }: ElicitationCancelledEvent
): void {
  noteRequestClosed('elicitations', requestId)
  set((s) => {
    if (!s.pendingElicitations?.[requestId]) return {}
    const pendingElicitations = { ...s.pendingElicitations }
    delete pendingElicitations[requestId]
    return { pendingElicitations }
  })
}

/**
 * The card of an orchestrated run that settled dismisses the approvals,
 * questions and elicitations its agent still had up in `sessionId`: nothing
 * else on the chat ends them, as the subagent's own turn end and disconnect
 * never reach the chat. A call that settles no run, or a run with none up,
 * writes nothing.
 */
export function dismissSettledChildApprovals(
  get: () => Pick<AcpState, PromptKeys>,
  set: (partial: Pick<AcpState, PromptKeys>) => void,
  sessionId: SessionId,
  call: { toolCallId: string; _meta?: unknown }
): void {
  const record = parseSubagent(call.toolCallId, call._meta)
  if (record?.source !== 'orchestrated' || record.activity !== 'idle' || !record.agent) return
  const agentId = record.agent.agentId
  const state = get()
  const pendingPermissions = dropAgentPromptsInSession(state.pendingPermissions, sessionId, agentId)
  const pendingQuestions = dropAgentPromptsInSession(state.pendingQuestions, sessionId, agentId)
  const pendingElicitations = dropAgentPromptsInSession(
    state.pendingElicitations ?? {},
    sessionId,
    agentId
  )
  const count = (map: Record<string, unknown> | undefined) => Object.keys(map ?? {}).length
  const permissions = count(state.pendingPermissions) - count(pendingPermissions)
  const questions = count(state.pendingQuestions) - count(pendingQuestions)
  const elicitations = count(state.pendingElicitations) - count(pendingElicitations)
  if (permissions + questions + elicitations === 0) return
  set({ pendingPermissions, pendingQuestions, pendingElicitations })
  void logFrontendError({
    level: 'info',
    source: 'acp.childApprovals',
    message: `Dismissed ${permissions} approval(s), ${questions} question(s) and ${elicitations} elicitation(s) of a settled orchestrated subagent`
  })
}
