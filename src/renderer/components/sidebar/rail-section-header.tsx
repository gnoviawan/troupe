import { ChevronRight } from '@/components/icons'
import { useRailCollapsed } from '@/components/shell/rail/rail-density'
import { type RailSectionId, useRailSectionFold } from '@/components/shell/rail/rail-folds'
import { railRowKey } from '@/components/shell/rail/rail-keys'
import {
  RAIL_BLOCK_FADE_CLASS,
  RAIL_COLLAPSED_ROW_CLASS
} from '@/components/shell/rail/rail-motion'
import { FOCUS_RING_CLASS, QUIET_ICON_BUTTON_CLASS } from '@/components/ui/panel-styles'
import { cn } from '@/lib/utils'
import { NeedsYouButton, type ProjectRowStatus, RunningMark } from './indicators'

/**
 * Look of a section header's trailing icon button: the 20px box and 12px
 * glyph of a row's own `+` and `…`, so a heading's button and the row
 * actions under it share one right edge (x = 228 on the expanded Rail).
 */
export const RAIL_SECTION_BUTTON_CLASS = cn(
  QUIET_ICON_BUTTON_CLASS,
  'size-5 cursor-pointer [&_svg]:size-3'
)

/** A header that folds its section's list (`useRailSectionFold`). */
export interface RailSectionHeaderFold {
  /** The list shows. */
  open: boolean
  /** Fold or unfold the list. */
  onToggle: (open: boolean) => void
  /** Id of the element holding the section's list (`aria-controls`). */
  controls: string
  /** How many rows the folded list holds, shown after the label while folded. */
  count?: number
  /**
   * What a folded list must still say: its live work and the chats waiting
   * on the user ({@link RailSectionMarks}). Shown only while folded.
   */
  marks?: React.ReactNode
}

interface RailSectionHeaderProps {
  /** Section name, e.g. `Groups` or `Projects`. */
  label: string
  /** Trailing control, usually one {@link RAIL_SECTION_BUTTON_CLASS} icon button. */
  children?: React.ReactNode
  className?: string
  /** The label folds and unfolds the section's list; absent: a plain label. */
  fold?: RailSectionHeaderFold
}

/**
 * Small muted section label of the shell Rail project list ("Groups",
 * "Projects", "Quick chats"): 40px with 12px on top, the label 20px from the
 * Rail edge (Paper S2.0: in line with the row icons' left edge), an icon
 * button at the end on the row actions' right edge.
 * The row is not focusable; only its buttons are.
 *
 * With `fold`, the label is a disclosure button: a chevron after it shows on
 * hover or focus (and stays while folded), turning down when open. A folded
 * section shows its row count and `marks` after the label, so folding never
 * hides an agent waiting on the user. Enter or Space toggles; Left folds and
 * Right unfolds, as on a Rail row. The header is not one of the rows Up and
 * Down move through: like a row's own controls, it is a Tab stop.
 *
 * Collapsed Rail: the same 40px row holds a 20×1 `border` divider (see
 * {@link RailSectionDivider}); every section's icons show there.
 */
export function RailSectionHeader({
  label,
  children,
  className,
  fold
}: RailSectionHeaderProps): React.JSX.Element {
  if (useRailCollapsed()) {
    return (
      <RailSectionDivider
        data-testid={`rail-section-${label.toLowerCase()}`}
        className={className}
      />
    )
  }
  return (
    <div
      data-testid={`rail-section-${label.toLowerCase()}`}
      className={cn(
        // 12px end padding: the button ends where a row's actions and times
        // end (the row fill's 12px padding), right-aligned to that edge.
        // 12px start padding: the label starts on x 20, the left edge of the
        // 16px icons on the icon column (x = 28) in the rows under it.
        'group/section flex h-10 w-full select-none items-center justify-between gap-2 pt-3 pr-3 pl-3 whitespace-nowrap',
        RAIL_BLOCK_FADE_CLASS,
        className
      )}
    >
      {fold ? (
        <FoldLabel label={label} fold={fold} />
      ) : (
        <h3 className="label-panel min-w-0 truncate">{label}</h3>
      )}
      {/* The trailing buttons sit together on the right edge, 2px apart as on
        Rune, so the label and a folded section's marks keep the rest. */}
      {children && (
        <div data-rail-section-actions className="flex shrink-0 items-center gap-0.5">
          {children}
        </div>
      )}
    </div>
  )
}

function FoldLabel({
  label,
  fold
}: {
  label: string
  fold: RailSectionHeaderFold
}): React.JSX.Element {
  const { open, onToggle, controls, count, marks } = fold
  return (
    // No gap: each mark brings its own 6px lead, so a mark that gave way
    // leaves no space behind.
    <div className="flex min-w-0 items-center">
      {/* Shrinks (truncating the label) only once the count and the spinner
        are gone; the needs-you pill never gives way (`RailSectionMarks`). */}
      <h3 className="flex min-w-0">
        <button
          type="button"
          aria-expanded={open}
          aria-controls={controls}
          data-testid={`rail-section-toggle-${label.toLowerCase()}`}
          onClick={() => onToggle(!open)}
          onKeyDown={(event) => {
            const key = railRowKey(event)
            if (key !== 'fold' && key !== 'unfold') return
            event.preventDefault()
            if (open !== (key === 'unfold')) onToggle(key === 'unfold')
          }}
          className={cn(
            'group/toggle -mx-1 flex min-w-0 cursor-pointer items-center gap-1 rounded-sm px-1',
            FOCUS_RING_CLASS
          )}
        >
          <span className="label-panel min-w-0 truncate transition-colors duration-150 ease-out group-hover/toggle:text-foreground motion-reduce:transition-none">
            {label}
          </span>
          <ChevronRight
            size={12}
            aria-hidden="true"
            data-rail-section-chevron
            className={cn(
              'shrink-0 text-muted-foreground/70 transition-[transform,opacity] duration-150 ease-out motion-reduce:transition-none',
              open
                ? 'rotate-90 opacity-0 group-focus-within/section:opacity-100 group-hover/section:opacity-100'
                : 'opacity-100'
            )}
          />
        </button>
      </h3>
      {!open &&
        (marks ?? (
          <RailSectionMarks
            section={label.toLowerCase()}
            count={count ?? 0}
            activity={false}
            attention={0}
            onOpenNeedsYou={() => {}}
          />
        ))}
    </div>
  )
}

/**
 * `flex-shrink` of the box holding a folded header's count and of the one
 * holding its spinner. Overflow splits by shrink × width, so against the
 * label's 1 these give way in turn: the count's box empties before the
 * spinner's loses a thousandth of a pixel, and the spinner's before the label
 * loses one (shares a browser snaps to 0 at its 1/64px layout unit). Rune's
 * `rail_sections.rs` uses the same factors.
 */
const COUNT_SHRINK_CLASS = 'shrink-[10000000000]'
const ACTIVITY_SHRINK_CLASS = 'shrink-[1000000]'

/**
 * One soft mark of a folded header in a one-line box that wraps and clips its
 * second line, after a 0px spacer, so the mark drops out whole instead of
 * showing cut once the box is narrower than it. The 6px lead is inside the
 * box, so a mark that gave way leaves no gap.
 */
function SoftMark({
  shrinkClass,
  children,
  ...props
}: {
  shrinkClass: string
  children: React.ReactNode
} & Omit<React.ComponentPropsWithoutRef<'span'>, 'children' | 'className'>): React.JSX.Element {
  return (
    <span
      className={cn(
        'flex h-5 min-w-0 flex-wrap content-start items-center overflow-hidden',
        shrinkClass
      )}
      {...props}
    >
      <span aria-hidden="true" className="h-5 w-0" />
      <span className="flex h-5 items-center pl-1.5">{children}</span>
    </span>
  )
}

/**
 * What a folded section's header still shows of its rows: the row count, the
 * live-work spinner when any of them is working, then the needs-you pill with
 * every request in the section (a press opens the first). Nothing when empty
 * and quiet.
 *
 * The needs-you pill never gives way: folding must not hide an agent waiting
 * on the user. On a narrow header the count drops out first, then the
 * spinner (each whole, see {@link SoftMark}), and only then does the label
 * truncate. The default 248px Rail shows the label and all three; the 180px
 * minimum keeps the pill and the three header buttons, the label cut with
 * "…".
 */
export function RailSectionMarks({
  section,
  count,
  activity,
  attention,
  onOpenNeedsYou
}: {
  /** Lower-case section label, for the count's test id. */
  section: string
  /** Rows the folded list holds; shown when above 0. */
  count: number
  activity: boolean
  attention: number
  onOpenNeedsYou: () => void
}): React.JSX.Element | null {
  const counted = count > 0
  if (!counted && !activity && attention <= 0) return null
  return (
    <>
      {counted && (
        <SoftMark shrinkClass={COUNT_SHRINK_CLASS} data-rail-section-count-box>
          <span
            data-testid={`rail-section-count-${section}`}
            className="text-xs tabular-nums text-muted-foreground"
          >
            {count}
          </span>
        </SoftMark>
      )}
      {activity && (
        <SoftMark shrinkClass={ACTIVITY_SHRINK_CLASS} data-rail-section-activity-box>
          <RunningMark label="Section activity" title="Activity" />
        </SoftMark>
      )}
      {attention > 0 && (
        <span data-rail-section-marks className="flex h-5 shrink-0 items-center pl-1.5">
          <NeedsYouButton count={attention} onOpen={onOpenNeedsYou} />
        </span>
      )}
    </>
  )
}

/** Id of the element holding a Rail section's list (the header's `aria-controls`). */
export const railSectionListId = (section: RailSectionId): string => `rail-section-${section}-list`

/**
 * The fold of a projects section (Groups or Projects) for its header: open
 * state, toggle, the folded row count and, folded, the marks of the projects
 * it hides.
 */
export function useProjectsSectionFold(
  section: 'groups' | 'projects',
  projectIds: readonly string[],
  count: number,
  status: (projectId: string) => ProjectRowStatus,
  openNeedsYou: (projectId: string) => void
): RailSectionHeaderFold {
  const { open, setOpen } = useRailSectionFold(section)
  const summary = open ? null : projectsSectionMarks(projectIds, status)
  return {
    open,
    onToggle: setOpen,
    controls: railSectionListId(section),
    count,
    marks: summary && (
      <RailSectionMarks
        section={section}
        count={count}
        activity={summary.activity}
        attention={summary.attention}
        onOpenNeedsYou={() => {
          if (summary.first) openNeedsYou(summary.first)
        }}
      />
    )
  }
}

/** A folded projects section's marks, summed over its projects' row status. */
export function projectsSectionMarks(
  projectIds: readonly string[],
  status: (projectId: string) => ProjectRowStatus
): { activity: boolean; attention: number; first: string | null } {
  let activity = false
  let attention = 0
  let first: string | null = null
  for (const id of projectIds) {
    const row = status(id)
    if (row.live === 'activity') activity = true
    if (row.attentionCount > 0) {
      attention += row.attentionCount
      first ??= id
    }
  }
  return { activity, attention, first }
}

/**
 * A section header on the collapsed Rail: the 40px header row (12px on top)
 * with a 20×1 divider in `border`, centred on the icon column. It fades in
 * when the Rail settles collapsed; the header it replaces fades out first.
 */
export function RailSectionDivider({
  className,
  ...props
}: Omit<React.ComponentPropsWithoutRef<'div'>, 'children'>): React.JSX.Element {
  return (
    <div
      aria-hidden="true"
      className={cn(
        'flex h-10 shrink-0 items-center pt-3',
        RAIL_COLLAPSED_ROW_CLASS,
        RAIL_BLOCK_FADE_CLASS,
        className
      )}
      {...props}
    >
      <div data-rail-section-divider className="h-px w-5 bg-border" />
    </div>
  )
}
