/**
 * Steer a queued prompt into the running turn (`_session/steering`) instead
 * of cancelling the turn and sending it as a new one.
 *
 * Only for agents that advertise steering (OpenCode 2.5+). The host records
 * the input as a `user_steer` event, which renders the bubble; nothing here
 * adds one optimistically.
 */

import { WS_ERROR_CODES } from '@shared/types/web-protocol.types'
import { acpApi, agentSupportsSteering, type ContentBlock, type SessionId } from '@/lib/acp-api'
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

/**
 * Steers the host recorded (`user_steer`), by session and steer id. A steer
 * whose reply was lost may still have landed; `sendQueuedPromptNow` reads this
 * so it never puts a landed steer back in the queue. Bounded: the oldest
 * entries go first.
 */
const landedSteers = new Set<string>()
const MAX_LANDED_STEERS = 256

/**
 * Steers whose reply was outcome-uncertain, by session: they may have landed.
 * Kept out of the queue (no false failure, no second Steer press) until their
 * `user_steer` drops them or the turn ends without one, when
 * `flushNextQueuedPrompt` puts them back at the head of the queue.
 */
const parkedSteers = new Map<SessionId, QueuedPrompt[]>()

/** Hold a steer whose reply was outcome-uncertain until its turn ends. */
export function parkSteer(sessionId: SessionId, item: QueuedPrompt): void {
  parkedSteers.set(sessionId, [...(parkedSteers.get(sessionId) ?? []), item])
}

/** Drop a session's held steers (it closed or went away, like its queue). */
export function forgetParkedSteers(sessionId: SessionId): void {
  parkedSteers.delete(sessionId)
}

/** The parked steers that never landed, in Steer order, to send now their turn ended. */
export function takeParkedSteers(sessionId: SessionId): QueuedPrompt[] {
  const items = parkedSteers.get(sessionId) ?? []
  parkedSteers.delete(sessionId)
  return items
}

/** The files that the prompts still waiting in a session link to: held steers, then its queue. */
export function queuedFileUris(state: AcpState, sessionId: SessionId): string[] {
  const waiting = [...(parkedSteers.get(sessionId) ?? []), ...(state.promptQueues[sessionId] ?? [])]
  return waiting.flatMap((item) =>
    item.blocks.flatMap((block) =>
      block.type === 'resource_link' && typeof block.uri === 'string' ? [block.uri] : []
    )
  )
}

/** `_onUserSteer`: the host recorded this steer. */
export function noteLandedSteer(sessionId: SessionId, steerId: string): void {
  const parked = parkedSteers.get(sessionId)
  if (parked) {
    const rest = parked.filter((item) => item.id !== steerId)
    if (rest.length > 0) parkedSteers.set(sessionId, rest)
    else parkedSteers.delete(sessionId)
  }
  landedSteers.add(`${sessionId}|${steerId}`)
  if (landedSteers.size > MAX_LANDED_STEERS) {
    const oldest = landedSteers.values().next().value
    if (oldest !== undefined) landedSteers.delete(oldest)
  }
}

/** Whether the host recorded this steer (and forget it: one answer per steer). */
export function takeLandedSteer(sessionId: SessionId, steerId: string): boolean {
  return landedSteers.delete(`${sessionId}|${steerId}`)
}

/** Test-only: forget every landed steer. */
export function _resetLandedSteersForTesting(): void {
  landedSteers.clear()
  parkedSteers.clear()
}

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
  item: QueuedPrompt,
  /** A read-only GitHub chat's guard: every dispatch leads with it, steers too. */
  readOnlyGuard: string | null = null
): Promise<SteerAttempt> {
  const state = get()
  const session = state.sessions[sessionId]
  if (!session || !sessionCanSteer(state, sessionId)) return 'unavailable'
  let outcome: SteerAttempt
  try {
    const blocks: ContentBlock[] = readOnlyGuard
      ? [{ type: 'text', text: readOnlyGuard }, ...item.blocks]
      : item.blocks
    const reply = await acpApi.steerPrompt(session.agentId, sessionId, blocks, item.id)
    outcome = reply.outcome === 'injected' ? 'injected' : 'promptRequired'
    // Answered: the landed mark has done its job.
    takeLandedSteer(sessionId, item.id)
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
