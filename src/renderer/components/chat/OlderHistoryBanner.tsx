import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { cn } from '@/lib/utils'

export type OlderHistoryPhase = 'idle' | 'loading' | 'error'

/**
 * The scroll-up page states, pinned to the top of the transcript:
 * a spinner while the older page loads, the start of the chat over its first
 * message, and a retry when the read fails.
 */
export function OlderHistoryBanner({
  phase,
  atHead,
  atLiveEdge,
  atTop,
  onRetry
}: {
  phase: OlderHistoryPhase
  atHead: boolean
  /** The reader is following the latest row. The start line stays off that view. */
  atLiveEdge: boolean
  /** The reader scrolled up to the first loaded row. */
  atTop: boolean
  onRetry: () => void
}): React.JSX.Element | null {
  const showStart = atHead && atTop && !atLiveEdge
  if (phase === 'idle' && !showStart) return null
  // The start line stands in the 24px over the first message, so it covers no word of it.
  const place = phase === 'idle' ? 'top-0 h-6 items-center' : 'top-7'
  const box = phase === 'idle' ? '' : 'rounded-md bg-terminal-bg px-3 py-1'
  return (
    <div className={cn('pointer-events-none absolute inset-x-0 z-20 flex justify-center', place)}>
      <div
        role="status"
        className={cn(
          'pointer-events-auto flex items-center gap-2 text-muted-foreground text-xs',
          box
        )}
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
