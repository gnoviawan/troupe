import type { SidebarShow } from '@shared/types/sidebar-layout.types'
import { useCallback, useEffect, useRef, useState } from 'react'
import { SHOW_EMPTY, setRailView } from '@/components/shell/rail/rail-view'
import { logRailEvent } from '@/components/shell/shell-log'
import { Button } from '@/components/ui/button'

/**
 * Show only matched no chat anywhere: says so, with Show all to drop the
 * filter. Under the Projects header, in the list's place. Show all is a quiet
 * ghost button that hugs its label (Rune's `empty_state` matches).
 */
export function RailViewEmpty({ show }: { show: Exclude<SidebarShow, 'all'> }): React.JSX.Element {
  return (
    <div
      className="flex flex-col items-start gap-1.5 px-2 pt-1 pb-2"
      role="status"
      data-testid="rail-view-empty"
    >
      <p className="text-xs text-muted-foreground">{SHOW_EMPTY[show]}</p>
      <Button
        variant="ghost"
        size="xs"
        onClick={() => setRailView({ show: 'all' })}
        data-testid="rail-view-show-all"
      >
        Show all
      </Button>
    </div>
  )
}

/** How far the pointer moves on a row before a drag the sort refuses shows its hint. */
const DRAG_SLOP_PX = 4
/** How long the hint stays. */
const HINT_MS = 1600

/**
 * While a project sort other than Manual is on, a row does not drag; a drag
 * started on one shows "Switch to Manual to reorder" on that row instead of
 * doing anything else. `start` goes on the row's pointer down.
 */
export function useReorderHint(enabled: boolean): {
  hintId: string | null
  start: (id: string, event: React.PointerEvent) => void
} {
  const [hintId, setHintId] = useState<string | null>(null)
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null)
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current)
    },
    []
  )
  useEffect(() => {
    if (!enabled) setHintId(null)
  }, [enabled])
  const start = useCallback(
    (id: string, event: React.PointerEvent) => {
      if (!enabled || event.button !== 0) return
      // A project row sits inside its group's row: the innermost row takes the hint.
      event.stopPropagation()
      const { clientX, clientY } = event
      const move = (next: PointerEvent): void => {
        if (Math.hypot(next.clientX - clientX, next.clientY - clientY) < DRAG_SLOP_PX) return
        stop()
        logRailEvent('project drag refused: the project sort is not Manual')
        setHintId(id)
        if (timer.current) clearTimeout(timer.current)
        timer.current = setTimeout(() => setHintId(null), HINT_MS)
      }
      const stop = (): void => {
        window.removeEventListener('pointermove', move)
        window.removeEventListener('pointerup', stop)
        window.removeEventListener('pointercancel', stop)
      }
      window.addEventListener('pointermove', move)
      window.addEventListener('pointerup', stop)
      window.addEventListener('pointercancel', stop)
    },
    [enabled]
  )
  return { hintId, start }
}

/** The refused drag's hint, over the right end of its row. */
export function ReorderHint(): React.JSX.Element {
  return (
    <span
      role="status"
      data-testid="rail-reorder-hint"
      className="pointer-events-none absolute top-1 right-2 z-20 rounded-md border bg-popover px-2 py-1 text-xs text-popover-foreground shadow-md"
    >
      Switch to Manual to reorder
    </span>
  )
}
