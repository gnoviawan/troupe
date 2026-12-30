import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'

export type OlderHistoryPhase = 'idle' | 'loading' | 'error'

/**
 * The scroll-up page states, pinned to the top of the transcript:
 * a spinner while the older page loads, the start of the chat when nothing
 * older remains, and a retry when the read fails.
 */
export function OlderHistoryBanner({
  phase,
  atHead,
  atLiveEdge,
  onRetry
}: {
  phase: OlderHistoryPhase
  atHead: boolean
  /** The reader is following the latest row. The start line stays off that view. */
  atLiveEdge: boolean
  onRetry: () => void
}): React.JSX.Element | null {
  const showStart = atHead && !atLiveEdge
  if (phase === 'idle' && !showStart) return null
  return (
    <div className="pointer-events-none absolute inset-x-0 top-7 z-20 flex justify-center">
      <div
        role="status"
        className="pointer-events-auto flex items-center gap-2 rounded-md bg-terminal-bg px-3 py-1 text-xs text-muted-foreground"
      >
        {phase === 'loading' ? (
          <>
            <Spinner size={12} decorative />
            Loading earlier messages
          </>
        ) : phase === 'error' ? (
          <>
            <span>Earlier messages did not load.</span>
            <Button type="button" variant="outline" size="xs" onClick={onRetry}>
              Try again
            </Button>
          </>
        ) : showStart ? (
          <span>Start of this chat</span>
        ) : null}
      </div>
    </div>
  )
}
