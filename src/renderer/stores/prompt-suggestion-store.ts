import { create } from 'zustand'
import type { AgentId, PromptSuggestionsEvent, SessionId } from '../lib/acp-api'
import { logFrontendError } from '../lib/log-api'
import { sessionTurnBusy, type TurnBusySession } from './prompt-queue-orchestration'

/**
 * The prompt an agent predicts the user will send next (ACP
 * `prompt_suggestions_update`), held for one chat. `turnId` is the chat's
 * `latestPromptTurnId` when it arrived: once the user sends another prompt
 * the chat moved past the point the agent predicted from.
 */
export interface HeldPromptSuggestion {
  agentId: AgentId
  text: string
  turnId: string | null
}

/** What the store reads of a chat. */
export interface PromptSuggestionSession extends TurnBusySession {
  agentId: AgentId
  latestPromptTurnId?: string
}

/**
 * The holds after `event`: its first suggestion replaces the chat's, and an
 * empty list withdraws it. A list from an agent the chat no longer runs on, or
 * for a chat this renderer does not hold, changes nothing.
 */
export function applyPromptSuggestions(
  held: Readonly<Record<SessionId, HeldPromptSuggestion>>,
  event: PromptSuggestionsEvent,
  session: PromptSuggestionSession | undefined
): Readonly<Record<SessionId, HeldPromptSuggestion>> {
  if (!session || session.agentId !== event.agentId) return held
  const text = event.suggestions.find((s) => s.text.trim())?.text.trim()
  if (!text) {
    if (!(event.sessionId in held)) return held
    const next = { ...held }
    delete next[event.sessionId]
    return next
  }
  return {
    ...held,
    [event.sessionId]: { agentId: event.agentId, text, turnId: session.latestPromptTurnId ?? null }
  }
}

/**
 * The suggestion the composer offers: the held one while the chat is idle,
 * still runs on the agent that predicted it, and has sent no prompt since.
 */
export function offeredPromptSuggestion(
  hold: HeldPromptSuggestion | undefined,
  session: PromptSuggestionSession | undefined
): string | null {
  if (!hold || !session) return null
  if (session.agentId !== hold.agentId) return null
  if ((session.latestPromptTurnId ?? null) !== hold.turnId) return null
  if (sessionTurnBusy(session)) return null
  return hold.text
}

interface PromptSuggestionState {
  held: Readonly<Record<SessionId, HeldPromptSuggestion>>
  receive: (event: PromptSuggestionsEvent, session: PromptSuggestionSession | undefined) => void
  /** The user dismissed or used the chat's suggestion. */
  dismiss: (sessionId: SessionId) => void
}

/**
 * Predicted next prompts by chat. Live only: never persisted, and a reload
 * starts empty (the host does not replay them from disk).
 */
export const usePromptSuggestionStore = create<PromptSuggestionState>((set) => ({
  held: {},
  receive: (event, session) => {
    let changed = false
    set((state) => {
      const held = applyPromptSuggestions(state.held, event, session)
      changed = held !== state.held
      return changed ? { held } : {}
    })
    if (!changed) return
    // Counts only: the text is model output drawn from the conversation.
    void logFrontendError({
      level: 'info',
      source: 'prompt-suggestions',
      message: `Session ${event.sessionId}: ${event.suggestions.length} prompt suggestion(s) received`
    })
  },
  dismiss: (sessionId) =>
    set((state) => {
      if (!(sessionId in state.held)) return {}
      const held = { ...state.held }
      delete held[sessionId]
      return { held }
    })
}))
