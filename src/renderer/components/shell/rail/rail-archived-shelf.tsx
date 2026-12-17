import type { ReactNode } from 'react'
import { ChevronRight } from '@/components/icons'
import { FOCUS_RING_CLASS } from '@/components/ui/panel-styles'
import { cn } from '@/lib/utils'
import { useArchivedShelfOpen } from './rail-folds'

/**
 * A project's Archived shelf under its chat list (issue #2957): a row that
 * says how many chats are archived and opens the shelf, then the archived
 * rows, dimmed, newest archive first. Shut by default; the expanded Rail only.
 */
export function RailArchivedShelf({
  projectId,
  count,
  children
}: {
  projectId: string
  count: number
  children: ReactNode
}): React.JSX.Element | null {
  const [open, toggle] = useArchivedShelfOpen(projectId)
  if (count === 0) return null
  const listId = `rail-archived-${projectId}`
  return (
    <div className="flex flex-col gap-px" data-testid="rail-archived-shelf">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        onClick={toggle}
        className={cn(
          'ml-[22px] flex h-7.5 w-[calc(100%-22px)] items-center gap-1.5 rounded-lg pl-3 text-left text-xs whitespace-nowrap text-muted-foreground',
          'transition-colors duration-150 ease-out hover:bg-row-hover hover:text-foreground focus-visible:ring-inset',
          FOCUS_RING_CLASS
        )}
      >
        <ChevronRight
          aria-hidden="true"
          className={cn(
            'size-3 transition-transform duration-150 ease-out motion-reduce:transition-none',
            open && 'rotate-90'
          )}
        />
        Archived ({count})
      </button>
      {open && (
        <ul id={listId} aria-label="Archived chats" className="flex flex-col gap-px opacity-70">
          {children}
        </ul>
      )}
    </div>
  )
}
