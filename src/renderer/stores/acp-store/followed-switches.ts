import type { SessionId } from '@/lib/acp-api'
import { sessionTurnBusy } from '../prompt-queue-orchestration'
import type { AcpState } from './types'

/**
 * Story 3: sessions with an in-flight `switchAgent` execution. The staged
 * switch-on-send reads `switching` synchronously, so two rapid sends could
 * both observe the armed state before the first clears it (double spawn,
 * double marker, double remap). The guard rejects the second send while the
 * first execution runs.
 */
export const inFlightAgentSwitches = new Set<SessionId>()

/** New sessions of switches made in another window that could not be opened here. */
export const notFollowed = new Set<SessionId>()

/**
 * Whether the live chat `id` goes on in another session: its agent was
 * switched in another window, and this one has not followed yet. A running
 * turn ends first.
 */
export function switchedElsewhere(state: AcpState, id: SessionId): boolean {
  const target = state.agentSwitches[id]?.at(-1)?.newSessionId
  const session = state.sessions[id]
  return (
    !!target &&
    target !== id &&
    session !== undefined &&
    session.status !== 'closed' &&
    session.status !== 'error' &&
    !sessionTurnBusy(session) &&
    !inFlightAgentSwitches.has(id) &&
    !notFollowed.has(target) &&
    !state.openingHistoryIds[id]
  )
}
