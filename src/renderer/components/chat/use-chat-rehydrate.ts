import { useCallback, useEffect, useRef, useState } from 'react'
import type { SessionId } from '@/lib/acp-api'
import { logFrontendError } from '@/lib/log-api'
import { type AcpSession, useAcpStore } from '@/stores/acp-store'

/**
 * A restore that shows the preload this long with no session record is
 * treated as stuck: the panel swaps the preload for the Retry notice instead
 * of spinning forever.
 */
export const REHYDRATE_WATCHDOG_MS = 30_000

interface ChatRehydrateInput {
  sessionId: SessionId
  session: AcpSession | null | undefined
  isVisible: boolean
  hasHistoryEntry: boolean
  openHistorySession: (id: SessionId) => Promise<void>
}

interface ChatRehydrate {
  rehydrateError: string | null
  /** The sanctioned re-attempt (the Retry button). */
  retryRehydrate: () => void
}

/**
 * Restored-tab rehydration: a persisted `agent-chat` tab can outlive its
 * in-memory session (app restart) or bind a stale crashed record. When the
 * panel is visible and history exists for the id, reopen it from history
 * (deduped store-side against a concurrent sidebar open) when the session
 * record is missing OR errored — an 'error' record still points at the dead
 * agent, so leaving it bound lets sends dispatch to `unknown agent`.
 *
 * `attemptedReopenRef` guards the loop: an open that resolves back to 'error'
 * (degraded read-only) must not immediately re-fire. Two outcomes used to
 * leave the panel on "Restoring chat" for good, and now surface the Retry
 * notice instead: an open that resolves without installing a session (a newer
 * reopen superseded it and nothing else is opening it), and a restore that
 * produces no session within {@link REHYDRATE_WATCHDOG_MS}.
 */
export function useChatRehydrate({
  sessionId,
  session,
  isVisible,
  hasHistoryEntry,
  openHistorySession
}: ChatRehydrateInput): ChatRehydrate {
  const [rehydrateError, setRehydrateError] = useState<string | null>(null)
  const attemptedReopenRef = useRef<string | null>(null)

  useEffect(() => {
    if (!isVisible || !hasHistoryEntry || rehydrateError) return
    if (session && session.status !== 'error') {
      // Only a landed 'active' record resets the attempt: a mid-open 'closed'
      // must NOT reset (an open resolving back to 'error' would otherwise
      // re-fire forever). A future crash after a healthy open may reopen.
      if (session.status === 'active') attemptedReopenRef.current = null
      return
    }
    // A resolved-but-still-errored reopen must not re-fire (loop); only a
    // rejected open retries via rehydrateError + user action.
    if (attemptedReopenRef.current === sessionId) return
    attemptedReopenRef.current = sessionId
    let cancelled = false
    openHistorySession(sessionId).then(
      () => {
        if (cancelled) return
        const state = useAcpStore.getState()
        if (state.sessions[sessionId] || state.openingHistoryIds[sessionId]) return
        void logFrontendError({
          level: 'warn',
          source: 'AgentChatPanel.rehydrate',
          message: `Restore of chat ${sessionId} settled without a session; showing Retry`
        })
        setRehydrateError('The chat did not finish opening.')
      },
      (err: unknown) => {
        if (!cancelled) setRehydrateError(String(err))
      }
    )
    return () => {
      cancelled = true
    }
  }, [isVisible, session, hasHistoryEntry, rehydrateError, openHistorySession, sessionId])

  const waitingForSession = isVisible && hasHistoryEntry && !session && !rehydrateError
  useEffect(() => {
    if (!waitingForSession) return
    const timer = setTimeout(() => {
      void logFrontendError({
        level: 'warn',
        source: 'AgentChatPanel.rehydrate',
        message: `Restore of chat ${sessionId} produced no session in ${REHYDRATE_WATCHDOG_MS} ms; showing Retry`
      })
      setRehydrateError('Restoring this chat is taking longer than expected.')
    }, REHYDRATE_WATCHDOG_MS)
    return () => clearTimeout(timer)
  }, [waitingForSession, sessionId])

  const retryRehydrate = useCallback(() => {
    // Clear the attempt marker too, else the loop guard swallows this open.
    attemptedReopenRef.current = null
    setRehydrateError(null)
  }, [])

  return { rehydrateError, retryRehydrate }
}
