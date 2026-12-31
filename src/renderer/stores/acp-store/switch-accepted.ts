import type { SessionId } from '@/lib/acp-api'

/** Who waits for the new chat of an agent switch, by the old chat's session. */
const waiters = new Map<SessionId, Set<() => void>>()

/** Resolves once the switch that `sessionId` starts next has its new chat, so the message that
 * went into it has arrived. Never settles when the switch fails: the send rejects then. */
export function switchAccepted(sessionId: SessionId): Promise<undefined> {
  return new Promise((resolve) => {
    const waiting = waiters.get(sessionId) ?? new Set()
    waiting.add(() => resolve(undefined))
    waiters.set(sessionId, waiting)
  })
}

/** The switch of `sessionId` has its new chat. */
export function acceptSwitch(sessionId: SessionId): void {
  for (const accept of waiters.get(sessionId) ?? []) accept()
}

/** The switch of `sessionId` is over, either way. */
export function forgetSwitchWaiters(sessionId: SessionId): void {
  waiters.delete(sessionId)
}
