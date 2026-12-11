import { UNASSIGNED_PROJECT_ID } from '@shared/types/web-projects.types'
import { motion, useReducedMotion } from 'framer-motion'
import { useEffect, useRef, useState } from 'react'
import { AgentChatPanel } from '@/components/chat/AgentChatPanel'
import { DevicePendingScreen } from '@/components/DevicePendingScreen'
import { ProjectIcon } from '@/components/ProjectIcon'
import { RemotePolicyOffScreen } from '@/components/RemotePolicyOffScreen'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { WebTokenGateScreen } from '@/components/WebTokenGateScreen'
import { logFrontendError } from '@/lib/log-api'
import { EASE_OUT } from '@/lib/motion'
import { useWebAuthGate } from '@/lib/web-auth-gate'
import { useAcpStore } from '@/stores/acp-store'
import { useProjectStore } from '@/stores/project-store'

/**
 * Reveal the window by this long after mount even when the chat is not
 * ready, so it never stays blank: the panel then shows its own loading state.
 */
export const THREAD_WINDOW_REVEAL_TIMEOUT_MS = 400

/** The content's entrance: 200ms fade with a 4px rise, on `--ease-out`. */
const REVEAL_SECONDS = 0.2
const REVEAL_RISE_PX = 4

const UNTITLED = 'Untitled chat'
const NO_PROJECT = 'No project'

type ThreadWindowPhase = 'pending' | 'loading' | 'ready' | 'missing' | 'error'

/** The first history-index read: still running, succeeded, or failed. */
export type ThreadWindowHistoryIndex = 'pending' | 'ok' | 'error'

/**
 * Where the chat of a thread window stands: `ready` once its session record
 * is in the store (its transcript is then on the page), `missing` once a
 * successful index read omitted it and nothing is opening it, `error` when
 * that read failed and the chat is not in the index, else `loading`.
 */
export function useThreadWindowPhase(
  sessionId: string,
  historyIndex: ThreadWindowHistoryIndex
): ThreadWindowPhase {
  const hasSession = useAcpStore((s) => sessionId in s.sessions)
  const listed = useAcpStore((s) => s.sessionIndex.some((entry) => entry.id === sessionId))
  const opening = useAcpStore(
    (s) =>
      Boolean(s.openingHistoryIds[sessionId]) ||
      Boolean(s.restoringChatIds[sessionId]) ||
      Boolean(s.launchingSessionIds[sessionId])
  )
  if (hasSession) return 'ready'
  if (historyIndex === 'error' && !listed && !opening) return 'error'
  if (historyIndex === 'ok' && !listed && !opening) return 'missing'
  // Nothing knows the chat yet: the panel would say it is unavailable.
  if (historyIndex === 'pending' && !listed && !opening) return 'pending'
  return 'loading'
}

/** The chat's title and project, for the breadcrumb and the window title. */
function useThreadWindowLabels(sessionId: string): {
  title: string
  projectId: string | null
} {
  const indexTitle = useAcpStore((s) => s.sessionIndex.find((e) => e.id === sessionId)?.title)
  const projectId = useAcpStore(
    (s) =>
      s.sessions[sessionId]?.projectId ||
      s.sessionIndex.find((e) => e.id === sessionId)?.projectId ||
      null
  )
  return {
    title: indexTitle?.trim() || UNTITLED,
    projectId: projectId && projectId !== UNASSIGNED_PROJECT_ID ? projectId : null
  }
}

/**
 * The only chrome of a thread window: `Project / Thread title`. No actions
 * (#2476 Q4): closing the window is the way back to the main window.
 */
export function ThreadWindowTitleBar({
  title,
  projectId
}: {
  title: string
  projectId: string | null
}): React.JSX.Element {
  const project = useProjectStore((s) =>
    projectId ? (s.projects.find((p) => p.id === projectId) ?? null) : null
  )
  return (
    // Notch-safe on a phone; a little tighter below 640px. On a narrow window
    // the project name gives way first, so the chat's title stays readable.
    <header
      data-testid="thread-window-title-bar"
      className="flex h-[calc(2.5rem+env(safe-area-inset-top,0px))] shrink-0 items-center pt-[env(safe-area-inset-top,0px)] pr-[max(0.75rem,env(safe-area-inset-right,0px))] pl-[max(0.75rem,env(safe-area-inset-left,0px))] text-xs sm:pr-[max(1rem,env(safe-area-inset-right,0px))] sm:pl-[max(1rem,env(safe-area-inset-left,0px))]"
    >
      <nav aria-label="Breadcrumb" className="min-w-0 flex-1">
        <ol className="flex min-w-0 items-center gap-1.5 whitespace-nowrap">
          <li
            data-testid="thread-window-project-crumb"
            className="flex min-w-0 max-w-[40%] shrink items-center gap-1.5 text-muted-foreground"
          >
            {project && <ProjectIcon project={project} size={14} />}
            <span className="truncate">{project?.name ?? NO_PROJECT}</span>
          </li>
          <li aria-hidden="true" className="shrink-0 text-muted-foreground">
            /
          </li>
          <li aria-current="page" className="min-w-0 flex-1 truncate font-medium text-foreground">
            {title}
          </li>
        </ol>
      </nav>
    </header>
  )
}

/** The index read failed. The chat may still exist, so offer another read. */
function ThreadWindowLoadError({ onRetry }: { onRetry?: () => void }): React.JSX.Element {
  return (
    <div
      data-testid="thread-window-load-error"
      className="flex h-full flex-col items-center justify-center gap-3 px-6 text-center text-sm"
    >
      <div role="status" aria-live="polite" className="space-y-1">
        <div className="text-foreground">The chat list did not load.</div>
        <div className="text-xs text-muted-foreground">Try again. The chat may still be there.</div>
      </div>
      {onRetry && (
        <Button type="button" variant="outline" size="sm" onClick={onRetry}>
          Try again
        </Button>
      )}
    </div>
  )
}

/** The first chat-list read has not answered and nothing knows this chat yet. */
function ThreadWindowPending(): React.JSX.Element {
  return (
    <div
      data-testid="thread-window-pending"
      role="status"
      aria-live="polite"
      className="flex h-full items-center justify-center gap-2 text-sm text-muted-foreground"
    >
      <Spinner decorative />
      <span>Loading chat…</span>
    </div>
  )
}

/** The chat is gone (deleted, or a stale link): say so and offer to close. */
function ThreadWindowMissing(): React.JSX.Element {
  return (
    <div
      data-testid="thread-window-missing"
      className="flex h-full flex-col items-center justify-center gap-3 px-6 text-center text-sm"
    >
      <div role="status" aria-live="polite" className="space-y-1">
        <div className="text-foreground">This chat no longer exists.</div>
        <div className="text-xs text-muted-foreground">
          It was deleted, or the link is out of date.
        </div>
      </div>
      <Button type="button" variant="outline" size="sm" onClick={() => window.close()}>
        Close window
      </Button>
    </div>
  )
}

/**
 * Hold the content back until the chat is ready and painted, then let it in.
 * Two frames after `ready`: the panel has laid the transcript out and scrolled
 * it to the end, so the first visible frame is the final one (no jump). The
 * timeout reveals a slow chat anyway.
 */
function useReveal(ready: boolean, sessionId: string): boolean {
  const [revealed, setRevealed] = useState(false)
  const mountedAt = useRef(performance.now())
  useEffect(() => {
    if (revealed) return
    let frame = 0
    const reveal = (reason: 'ready' | 'timeout'): void => {
      setRevealed(true)
      void logFrontendError({
        level: reason === 'ready' ? 'info' : 'warn',
        source: 'thread-window',
        message: `[thread-window] revealed session ${sessionId} after ${Math.round(performance.now() - mountedAt.current)}ms (${reason})`
      })
    }
    const timer = setTimeout(() => reveal('timeout'), THREAD_WINDOW_REVEAL_TIMEOUT_MS)
    if (ready) {
      frame = requestAnimationFrame(() => {
        frame = requestAnimationFrame(() => {
          clearTimeout(timer)
          reveal('ready')
        })
      })
    }
    return () => {
      clearTimeout(timer)
      cancelAnimationFrame(frame)
    }
  }, [ready, revealed, sessionId])
  return revealed
}

/**
 * A thread window (#2476): the breadcrumb and the chat panel, nothing else.
 * The panel mounts at once, hidden, so it loads and lays out while the window
 * shows only its background; then the content fades in.
 */
export function ThreadWindowView({
  sessionId,
  historyIndex,
  onRetryHistory
}: {
  sessionId: string
  historyIndex: ThreadWindowHistoryIndex
  onRetryHistory?: () => void
}): React.JSX.Element {
  const gate = useWebAuthGate()
  const phase = useThreadWindowPhase(sessionId, historyIndex)
  const { title, projectId } = useThreadWindowLabels(sessionId)
  const revealed = useReveal(phase !== 'loading' && phase !== 'pending', sessionId)
  const reducedMotion = useReducedMotion() ?? false

  useEffect(() => {
    document.title = phase === 'missing' ? 'Chat not found' : title
  }, [phase, title])

  useEffect(() => {
    if (phase !== 'missing' && phase !== 'error') return
    void logFrontendError({
      level: 'warn',
      source: 'thread-window',
      message:
        phase === 'missing'
          ? `[thread-window] session ${sessionId} is not in the history index; showing the missing state`
          : `[thread-window] history index failed for session ${sessionId}; showing retry`
    })
  }, [phase, sessionId])

  if (gate.status === 'policy-off') return <RemotePolicyOffScreen />
  if (gate.status === 'unauthorized') return <WebTokenGateScreen />
  // A device credential the host has not approved, or rejected: offer Pair
  // again here too, as the workspace does.
  if (gate.status === 'waiting' || gate.status === 'rejected') return <DevicePendingScreen />

  return (
    // The background is painted from the first frame; only the content waits.
    <div data-testid="thread-window" className="h-dvh bg-background text-foreground">
      <motion.div
        data-revealed={revealed || undefined}
        className="flex h-full min-h-0 flex-col"
        initial={{ opacity: 0, y: reducedMotion ? 0 : REVEAL_RISE_PX }}
        animate={revealed ? { opacity: 1, y: 0 } : undefined}
        transition={{ duration: reducedMotion ? 0 : REVEAL_SECONDS, ease: EASE_OUT }}
      >
        <ThreadWindowTitleBar title={title} projectId={projectId} />
        <main className="relative flex min-h-0 flex-1 flex-col">
          {phase === 'missing' ? (
            <ThreadWindowMissing />
          ) : phase === 'error' ? (
            <ThreadWindowLoadError onRetry={onRetryHistory} />
          ) : phase === 'pending' ? (
            <ThreadWindowPending />
          ) : (
            <AgentChatPanel sessionId={sessionId} />
          )}
        </main>
      </motion.div>
    </div>
  )
}
