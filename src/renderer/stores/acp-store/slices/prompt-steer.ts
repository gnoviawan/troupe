/**
 * Steer a queued prompt into the running turn (`_session/steering`) instead
 * of cancelling the turn and sending it as a new one.
 *
 * Only for agents that advertise steering (OpenCode 2.5+). The host records
 * the input as a `user_steer` event, which renders the bubble; nothing here
 * adds one optimistically.
 */

import { WS_ERROR_CODES } from '@shared/types/web-protocol.types'
import { acpApi, agentSupportsSteering, type SessionId } from '@/lib/acp-api'
import { AcpTransportError } from '@/lib/acp-transport'
import { logFrontendError } from '@/lib/log-api'
import type { QueuedPrompt } from '../../prompt-queue-orchestration'
import type { AcpState } from '../types'

/**
 * What became of the steer:
 * - `injected`: the agent took it into the running turn. Done.
 * - `promptRequired`: no turn was running on the host. Send it as a prompt.
 * - `unavailable`: the agent does not steer. Use cancel-and-send.
 */
export type SteerAttempt = 'injected' | 'promptRequired' | 'unavailable'

/** Whether the session's agent takes input into its running turn. */
export function sessionCanSteer(state: AcpState, sessionId: SessionId): boolean {
  const session = state.sessions[sessionId]
  if (!session) return false
  return agentSupportsSteering(state.agents[session.agentId]?.capabilities)
}

/**
 * Send `item` into the running turn of `sessionId`. Rejects on a transport
 * or agent failure (the caller puts the item back in the queue).
 */
export async function steerQueuedPrompt(
  get: () => AcpState,
  sessionId: SessionId,
  item: QueuedPrompt
): Promise<SteerAttempt> {
  const state = get()
  const session = state.sessions[sessionId]
  if (!session || !sessionCanSteer(state, sessionId)) return 'unavailable'
  let outcome: SteerAttempt
  try {
    const reply = await acpApi.steerPrompt(session.agentId, sessionId, item.blocks, item.id)
    outcome = reply.outcome === 'injected' ? 'injected' : 'promptRequired'
  } catch (err) {
    // The roster said yes but the host disagrees (a restarted agent without
    // steering): fall back to cancel-and-send.
    if (err instanceof AcpTransportError && err.code === WS_ERROR_CODES.UNSUPPORTED) {
      outcome = 'unavailable'
    } else {
      void logFrontendError({
        level: 'warn',
        source: 'acp-store:prompt-steer',
        message: `Steer into chat ${sessionId} failed: ${String(err)}`
      })
      throw err
    }
  }
  void logFrontendError({
    level: 'info',
    source: 'acp-store:prompt-steer',
    message: `Steer into chat ${sessionId}: ${outcome}`
  })
  return outcome
}
