import {
  createContext,
  forwardRef,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useSyncExternalStore
} from 'react'
import { MoreHorizontal, PopOut } from '@/components/icons'
import {
  CHAT_LIVE_STATE_WORD,
  type ProjectChatLiveState,
  RAIL_STATUS_DOT_CLASS
} from '@/components/sidebar/project-chat-row'
import { FOCUS_RING_CLASS } from '@/components/ui/panel-styles'
import { Spinner } from '@/components/ui/spinner'
import { Tooltip, TooltipContent, TooltipPortal, TooltipTrigger } from '@/components/ui/tooltip'
import { isThreadWindowSupported, popOutThread } from '@/lib/thread-window'
import { cn } from '@/lib/utils'
import { useRailCollapsed } from './rail-density'
import { projectChatsSection, useShowAllChats } from './rail-folds'
import {
  RAIL_BLOCK_FADE_CLASS,
  RAIL_COLLAPSED_ROW_CLASS,
  RAIL_LABEL_FADE_CLASS,
  RAIL_NESTED_ICON_TRAVEL_CLASS,
  RAIL_NESTED_ROW_TRAVEL_CLASS
} from './rail-motion'

/**
 * Collapses or expands a chat list. The grid row goes 0fr ↔ 1fr (the rows
 * below follow it), and the chats fade with a 4px lift: 200ms open, 150ms
 * close, on the strong ease-out. Transitions, so a quick second toggle
 * reverses from where it is. Nothing moves on first paint, and nothing moves
 * with reduced motion. A closed list is `inert`.
 */
export function RailChatCollapse({
  hidden,
  children
}: {
  hidden: boolean
  children: React.ReactNode
}): React.JSX.Element {
  return (
    <div
      data-rail-chats-collapse={hidden ? 'closed' : 'open'}
      // React 18 has no boolean `inert`; an empty string sets the attribute.
      {...(hidden ? { inert: '' } : {})}
      className={cn(
        'grid transition-[grid-template-rows] ease-[cubic-bezier(0.23,1,0.32,1)] motion-reduce:transition-none',
        hidden ? 'grid-rows-[0fr] duration-150' : 'grid-rows-[1fr] duration-200'
      )}
    >
      <div className="min-h-0 overflow-hidden">
        <div
          className={cn(
            'transition-[opacity,translate] ease-[cubic-bezier(0.23,1,0.32,1)] motion-reduce:transition-none',
            hidden
              ? '-translate-y-1 opacity-0 duration-150'
              : 'translate-y-0 opacity-100 duration-200'
          )}
        >
          {children}
        </div>
      </div>
    </div>
  )
}

/**
 * Set by a nested {@link RailChatRow} for its content: its
 * {@link RailChatIcon} travels to the collapsed icon column with the row.
 */
const RailNestedRowContext = createContext(false)

/** Chats a Rail project shows before "Show N more". */
export const RAIL_CHAT_LIMIT = 5

/**
 * A row is on screen when the group is expanded, it is one of the first
 * {@link RAIL_CHAT_LIMIT} chats, or it is the pinned open chat.
 */
export function isRailChatRowShown(
  index: number,
  pinnedIndex: number | undefined,
  listExpanded: boolean
): boolean {
  return listExpanded || index < RAIL_CHAT_LIMIT || index === pinnedIndex
}

/** A chat list row as {@link railOpenRowIndex} and {@link railShownChatIds} read it. */
type RailListRowLike =
  | { kind: 'chat'; card: { entry: { id: string; chainIds?: readonly string[] } } }
  | { kind: 'folder' }

/**
 * Index of the open chat's row in a project's list rows (it stays drawn past
 * the limit): its own session, or any session of its folded chain.
 */
export function railOpenRowIndex(
  rows: readonly RailListRowLike[],
  openChatId: string | null
): number | undefined {
  if (openChatId === null) return undefined
  const index = rows.findIndex(
    (row) =>
      row.kind === 'chat' &&
      (row.card.entry.id === openChatId || (row.card.entry.chainIds?.includes(openChatId) ?? false))
  )
  return index === -1 ? undefined : index
}

/**
 * Ids of the chats a project's list draws, by the same rule as
 * {@link RailChatItem}: folder rows take places under the limit, and a chat
 * in a folded folder has no row at all, so the needs-you count keeps both.
 */
export function railShownChatIds(
  rows: readonly RailListRowLike[],
  openChatId: string | null,
  listExpanded: boolean
): Set<string> {
  const pinnedIndex = railOpenRowIndex(rows, openChatId)
  const shown = new Set<string>()
  rows.forEach((row, index) => {
    if (row.kind === 'chat' && isRailChatRowShown(index, pinnedIndex, listExpanded)) {
      shown.add(row.card.entry.id)
    }
  })
  return shown
}

/**
 * Whether a project's Rail chat group has Show more open. The project row
 * reads it so a needs-you count drops a chat once its row is on screen.
 * The peek does not publish: it is a second copy of the list.
 */
const railChatListExpanded = new Map<string, boolean>()
const railChatListExpandedListeners = new Set<() => void>()

function publishRailChatListExpanded(key: string, expanded: boolean): void {
  if ((railChatListExpanded.get(key) === true) === expanded) return
  if (expanded) railChatListExpanded.set(key, true)
  else railChatListExpanded.delete(key)
  for (const listener of railChatListExpandedListeners) listener()
}

export function useRailChatListExpanded(key: string): boolean {
  return useSyncExternalStore(
    (listener) => {
      railChatListExpandedListeners.add(listener)
      return () => railChatListExpandedListeners.delete(listener)
    },
    () => railChatListExpanded.get(key) === true,
    () => false
  )
}

/**
 * A project's chat row starts its fill 22px in, so the fill runs x 30–240
 * on the Rail and the row reads as the project's child.
 */
const RAIL_NESTED_ROW_CLASS = 'ml-[22px] w-[calc(100%-22px)]'

interface RailChatGroupContextValue {
  /** Every chat of the group, shown or not. */
  total: number
  /** A row that stays visible past the limit (the open chat). */
  pinnedIndex: number | undefined
  expanded: boolean
  setExpanded: (expanded: boolean) => void
  /** Every row shows and there is no Show more (the Rail filter is on). */
  forced: boolean
}

const RailChatGroupContext = createContext<RailChatGroupContextValue | null>(null)

function useRailChatGroup(part: string): RailChatGroupContextValue {
  const context = useContext(RailChatGroupContext)
  if (!context) throw new Error(`${part} must be used inside <RailChatGroup>`)
  return context
}

export interface RailChatGroupProps extends React.ComponentPropsWithoutRef<'div'> {
  /** Number of chats in the group. */
  total: number
  /**
   * Index of a row that stays visible while the group is collapsed, even past
   * the limit: the open chat must never hide behind "Show N more".
   */
  pinnedIndex?: number
  /**
   * Project id whose needs-you count should follow this group's Show more
   * state. Omit it on the peek.
   */
  expandedKey?: string
  /** Every row shows, with no Show more: the Rail filter lists every match. */
  showAll?: boolean
}

/**
 * Chats under a Rail project: 1px between rows, 4px below the
 * group. Owns the "Show N more" state that {@link RailChatItem} and
 * {@link RailShowMore} read. Compose it as
 * `RailChatGroup > RailChatList > RailChatItem > RailChatRow`, then `RailShowMore`.
 */
export const RailChatGroup = forwardRef<HTMLDivElement, RailChatGroupProps>(function RailChatGroup(
  { total, pinnedIndex, expandedKey, showAll = false, className, children, ...props },
  ref
) {
  // A project's Show more is kept in the shared layout; the peek's lives on this mount.
  const [expanded, setShowAll] = useShowAllChats(
    expandedKey ? projectChatsSection(expandedKey) : undefined
  )
  const setExpanded = useCallback((next: boolean) => setShowAll(next), [setShowAll])
  useEffect(() => {
    if (!expandedKey) return
    publishRailChatListExpanded(expandedKey, expanded)
  }, [expandedKey, expanded])
  useEffect(() => {
    if (!expandedKey) return
    return () => publishRailChatListExpanded(expandedKey, false)
  }, [expandedKey])
  const value = useMemo(
    () => ({ total, pinnedIndex, expanded: expanded || showAll, setExpanded, forced: showAll }),
    [total, pinnedIndex, expanded, setExpanded, showAll]
  )
  return (
    <RailChatGroupContext.Provider value={value}>
      <div ref={ref} className={cn('flex flex-col gap-px pb-1', className)} {...props}>
        {children}
      </div>
    </RailChatGroupContext.Provider>
  )
})

/** The list element of a chat group. Give it an `aria-label`. */
export const RailChatList = forwardRef<HTMLUListElement, React.ComponentPropsWithoutRef<'ul'>>(
  function RailChatList({ className, ...props }, ref) {
    return <ul ref={ref} className={cn('flex flex-col gap-px', className)} {...props} />
  }
)

export interface RailChatItemProps extends React.ComponentPropsWithoutRef<'li'> {
  /** Position in the group; rows past the limit render only when expanded. */
  index: number
  /** Shown past the limit too: the row holds an open rename field. */
  keepShown?: boolean
}

/** One list item. Renders nothing past the limit while the group is collapsed. */
export const RailChatItem = forwardRef<HTMLLIElement, RailChatItemProps>(function RailChatItem(
  { index, keepShown = false, ...props },
  ref
) {
  const { expanded, pinnedIndex } = useRailChatGroup('RailChatItem')
  if (!keepShown && !isRailChatRowShown(index, pinnedIndex, expanded)) return null
  return <li ref={ref} {...props} />
})

export interface RailChatRowProps extends React.ComponentPropsWithoutRef<'button'> {
  /** The chat is open in the active pane: keycap surface and `aria-current`. */
  open?: boolean
  /**
   * The row is a chat under a project: its fill starts 22px in (x 30 on the
   * Rail), so a hovered or open chat reads as the project's child and its
   * inner space matches a project row (12px left, 16px right). Quick chats
   * are top-level rows and keep the full width.
   */
  nested?: boolean
  /**
   * The row is the source of a drag in flight: 50% opacity and 98% scale, the
   * same feedback as a dragged workspace tab (no scale with reduced motion).
   */
  dragging?: boolean
}

/**
 * One chat row: 30px, 12px left, 16px right, 8px gaps. The right padding
 * puts a text trail's end on x 224 and an icon trail's centre on x 218, the
 * lane of the project rows' `+`. A `nested` row (a project's chat) starts its
 * fill 22px in; its 14px agent box sits at x 42 and the title at x 64.
 * Compose {@link RailChatIcon},
 * {@link RailChatTitle} and a trail (for example `ChatRowTrail`) inside.
 *
 * Collapsed Rail: the same 30px row with only the agent icon, in a 30px square
 * fill on the icon column (radius 8, hover 6% foreground). The open chat keeps
 * its keycap.
 *
 * Inside a {@link RailChatRowFrame}, the row keeps its hover fill while the
 * pointer is on the frame's More button and while its menu is open.
 *
 * To drag the row into a pane, pass `draggable` and the drag handlers, and
 * set `dragging` while the drag is in flight.
 */
export const RailChatRow = forwardRef<HTMLButtonElement, RailChatRowProps>(function RailChatRow(
  { open = false, nested = false, dragging = false, className, children, ...props },
  ref
) {
  const collapsed = useRailCollapsed()
  const travels = nested && !collapsed
  return (
    <button
      ref={ref}
      type="button"
      aria-current={open ? 'true' : undefined}
      data-open={open || undefined}
      data-dragging={dragging || undefined}
      className={cn(
        'flex h-7.5 min-w-0 items-center text-left text-xs whitespace-nowrap',
        collapsed
          ? cn(RAIL_COLLAPSED_ROW_CLASS, 'rounded-lg')
          : cn('gap-2 rounded-lg pr-4 pl-3', nested ? RAIL_NESTED_ROW_CLASS : 'w-full'),
        'transition-[color,background-color,opacity,scale] duration-150 ease-out focus-visible:ring-inset motion-reduce:transition-none',
        FOCUS_RING_CLASS,
        open
          ? 'keycap'
          : collapsed
            ? 'hover:bg-foreground/[0.06] group-data-[state=open]/rail-chat:bg-foreground/[0.06]'
            : 'hover:bg-row-hover group-hover/rail-chat:bg-row-hover group-data-[state=open]/rail-chat:bg-row-hover',
        dragging && 'scale-[0.98] opacity-50 motion-reduce:scale-100',
        // Expand/collapse: the fill and icon travel between x 30 and the
        // collapsed square at x 13, with the width (no jump at the switch).
        travels && RAIL_NESTED_ROW_TRAVEL_CLASS,
        className
      )}
      {...props}
    >
      <RailNestedRowContext.Provider value={travels}>{children}</RailNestedRowContext.Provider>
    </button>
  )
})

/**
 * Frame of one chat row with a menu: the row button and its More button are
 * siblings (no button inside a button). Use it as the context menu trigger,
 * so its `data-state` keeps the row filled while the menu is open.
 */
export const RailChatRowFrame = forwardRef<HTMLDivElement, React.ComponentPropsWithoutRef<'div'>>(
  function RailChatRowFrame({ className, ...props }, ref) {
    return <div ref={ref} className={cn('group/rail-chat relative', className)} {...props} />
  }
)

/**
 * The trail of a row with a More button: it gives way to the button while the
 * row is hovered, focused or has its menu open. The status stays in the row's
 * accessible name.
 */
export function RailChatTrailSlot({
  className,
  ...props
}: React.ComponentPropsWithoutRef<'span'>): React.JSX.Element {
  return (
    <span
      className={cn(
        'flex shrink-0 items-center',
        RAIL_LABEL_FADE_CLASS,
        'group-hover/rail-chat:invisible group-focus-within/rail-chat:invisible group-data-[state=open]/rail-chat:invisible',
        className
      )}
      {...props}
    />
  )
}

/** A chat row hover action: shown on hover, focus or while the menu is open. */
const RAIL_CHAT_ACTION_CLASS = cn(
  'absolute top-1/2 inline-flex size-5 -translate-y-1/2 items-center justify-center rounded text-muted-foreground',
  'opacity-0 group-hover/rail-chat:opacity-100 group-focus-within/rail-chat:opacity-100 group-data-[state=open]/rail-chat:opacity-100 focus-visible:opacity-100',
  'transition-[color,background-color,opacity] duration-150 ease-out hover:bg-foreground/[0.06] hover:text-foreground motion-reduce:transition-none',
  FOCUS_RING_CLASS
)

/**
 * "…" at the end of a chat row (20px, 12px from the right, so its centre sits
 * on x 218 with the project rows' `+`). Shown on hover, focus or while the menu is open;
 * hidden on the collapsed Rail. A click opens the row's context menu at the
 * button.
 */
export const RailChatRowMore = forwardRef<
  HTMLButtonElement,
  Omit<React.ComponentPropsWithoutRef<'button'>, 'children'>
>(function RailChatRowMore({ className, ...props }, ref) {
  const collapsed = useRailCollapsed()
  if (collapsed) return null
  return (
    <button
      ref={ref}
      type="button"
      aria-haspopup="menu"
      className={cn(RAIL_CHAT_ACTION_CLASS, 'right-3', className)}
      {...props}
    >
      <MoreHorizontal size={12} aria-hidden="true" />
    </button>
  )
})

/**
 * "Open in new window" (#2476) beside a chat row's "…": 20px, 36px from the
 * right with a 4px gap to "…", shown and hidden with it. A click pops the chat
 * out into a window of its own (no Rail, no toolbars). Not drawn on the
 * collapsed Rail, nor in a shell that cannot open one (the Tauri app).
 *
 * The hover must not move the row: both buttons sit over the row, and while
 * they show, the title fades out before them (`fade-before-chat-row-actions`
 * on {@link RailChatTitle}) instead of being shortened.
 */
export function RailChatRowPopout({
  sessionId,
  title,
  source
}: {
  sessionId: string
  title: string
  /** Who asked, for the log. */
  source: string
}): React.JSX.Element | null {
  const collapsed = useRailCollapsed()
  if (collapsed || !isThreadWindowSupported()) return null
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          data-rail-chat-popout=""
          aria-label={`Open ${title} in new window`}
          className={cn(RAIL_CHAT_ACTION_CLASS, 'right-9')}
          onClick={(event) => {
            // The row's click opens the chat here; this one must not.
            event.stopPropagation()
            popOutThread(sessionId, source)
          }}
        >
          <PopOut size={12} aria-hidden="true" />
        </button>
      </TooltipTrigger>
      {/* At the body, so the Rail's scroll area cannot clip it; above the
          button, so it never covers the "…" button beside it. */}
      <TooltipPortal>
        <TooltipContent side="top" className="px-2.5 py-1.5 text-xs">
          Open in new window
        </TooltipContent>
      </TooltipPortal>
    </Tooltip>
  )
}

/**
 * 14px agent icon box at the start of a chat row: one 12px glyph in the
 * centre, or the stack of a multi-agent chat filling the box. Holds a
 * {@link RailChatStatusDot}.
 */
export function RailChatIcon({
  className,
  ...props
}: React.ComponentPropsWithoutRef<'span'>): React.JSX.Element {
  const travels = useContext(RailNestedRowContext)
  return (
    <span
      aria-hidden="true"
      // 14px tall and at least 14px wide: a chat with 6+ agents adds "+N".
      className={cn(
        'relative inline-flex h-3.5 min-w-3.5 shrink-0 items-center justify-center',
        travels && RAIL_NESTED_ICON_TRAVEL_CLASS,
        className
      )}
      {...props}
    />
  )
}

/**
 * Status on the agent icon's bottom-right corner (collapsed Rail, where the
 * trail is hidden): a 6px dot — needs-you warning, finished-not-opened
 * primary — or an 8px spinner while a turn runs (a blue dot would read as
 * "finished"). Nothing when idle. A 1.5px ring in the Rail colour keeps it
 * apart from the glyph. Decorative: put the status in the row's accessible
 * name.
 */
export function RailChatStatusDot({
  state,
  className,
  ...props
}: Omit<React.ComponentPropsWithoutRef<'span'>, 'children'> & {
  state: ProjectChatLiveState
}): React.JSX.Element | null {
  if (state === 'running') {
    return (
      <span
        aria-hidden="true"
        data-rail-chat-status={state}
        className={cn(
          'absolute -right-1 -bottom-1 flex size-2.5 items-center justify-center rounded-full bg-rail-ground text-primary',
          className
        )}
        {...props}
      >
        <Spinner size={8} decorative />
      </span>
    )
  }
  const fill = RAIL_STATUS_DOT_CLASS[state]
  if (!fill) return null
  return (
    <span
      aria-hidden="true"
      data-rail-chat-status={state}
      className={cn(
        'absolute -right-0.5 -bottom-0.5 size-1.5 rounded-full ring-[1.5px] ring-rail-ground',
        fill,
        className
      )}
      {...props}
    />
  )
}

/**
 * Tooltip of a chat row on the expanded Rail (the collapsed Rail has the
 * peek). Hover swaps the row's status for "…", so the status can't carry its
 * own tooltip: this one names it — the title, then a dot and the status word,
 * or, for an idle chat, `detail` (who started it and when).
 */
export function RailChatTooltip({
  title,
  state,
  detail,
  children
}: {
  title: string
  state: ProjectChatLiveState
  detail?: string
  /** The row: one focusable element that accepts a ref. */
  children: React.ReactElement
}): React.JSX.Element {
  const collapsed = useRailCollapsed()
  if (collapsed) return children
  const word = CHAT_LIVE_STATE_WORD[state]
  const fill = state === 'running' ? 'bg-primary' : RAIL_STATUS_DOT_CLASS[state]
  return (
    <Tooltip>
      <TooltipTrigger asChild>{children}</TooltipTrigger>
      <TooltipContent side="right" className="flex max-w-80 flex-col gap-0.5 px-2.5 py-1.5 text-xs">
        <span className="font-medium text-popover-foreground">{title}</span>
        {word ? (
          <span className="flex items-center gap-1.5 text-muted-foreground">
            {fill && <span aria-hidden="true" className={cn('size-1.5 rounded-full', fill)} />}
            {word}
          </span>
        ) : (
          detail && <span className="text-muted-foreground">{detail}</span>
        )}
      </TooltipContent>
    </Tooltip>
  )
}

/**
 * Chat title: fills the row and fades at its end instead of an ellipsis.
 * Not drawn on the collapsed Rail (the row's accessible name carries it).
 */
export function RailChatTitle({
  className,
  ...props
}: React.ComponentPropsWithoutRef<'span'>): React.JSX.Element | null {
  const collapsed = useRailCollapsed()
  if (collapsed) return null
  return (
    <span
      className={cn(
        'fade-end min-w-0 flex-1 text-xs text-secondary-foreground',
        // Clear of the pop out and "…" buttons while they show.
        isThreadWindowSupported() &&
          'group-hover/rail-chat:fade-before-chat-row-actions group-focus-within/rail-chat:fade-before-chat-row-actions group-data-[state=open]/rail-chat:fade-before-chat-row-actions',
        RAIL_LABEL_FADE_CLASS,
        className
      )}
      {...props}
    />
  )
}

/**
 * "Show N more" / "Show less" under a chat group: 30px, its text on the title
 * column, `muted-foreground` 12px. Nothing when every chat fits. `nested`
 * (a project's chats) insets the fill like {@link RailChatRow}.
 * Collapsed Rail: the same 30px row reads "···" (centred); its accessible
 * name keeps the words.
 */
export const RailShowMore = forwardRef<
  HTMLButtonElement,
  Omit<React.ComponentPropsWithoutRef<'button'>, 'children'> & { nested?: boolean }
>(function RailShowMore({ nested = false, className, onClick, ...props }, ref) {
  const { total, pinnedIndex, expanded, setExpanded, forced } = useRailChatGroup('RailShowMore')
  const collapsed = useRailCollapsed()
  if (forced) return null
  const pinnedPastLimit = pinnedIndex !== undefined && pinnedIndex >= RAIL_CHAT_LIMIT ? 1 : 0
  const hidden = total - RAIL_CHAT_LIMIT - pinnedPastLimit
  if (hidden <= 0 && !expanded) return null
  const words = expanded ? 'Show less' : `Show ${hidden} more`
  return (
    <button
      ref={ref}
      type="button"
      aria-expanded={expanded}
      onClick={(event) => {
        setExpanded(!expanded)
        onClick?.(event)
      }}
      aria-label={
        collapsed ? (expanded ? 'Show fewer chats' : `Show ${hidden} more chats`) : undefined
      }
      className={cn(
        // 30px like every Rail row, so the collapsed fill is the same square.
        'flex h-7.5 items-center text-xs text-muted-foreground',
        collapsed
          ? cn(RAIL_COLLAPSED_ROW_CLASS, 'rounded-lg hover:bg-foreground/[0.06]')
          : cn(
              'rounded-lg text-left whitespace-nowrap hover:bg-row-hover',
              nested ? cn(RAIL_NESTED_ROW_CLASS, 'pl-[34px]') : 'w-full pl-14'
            ),
        'transition-colors duration-150 ease-out hover:text-foreground focus-visible:ring-inset',
        FOCUS_RING_CLASS,
        className
      )}
      {...props}
    >
      {collapsed ? (
        <span aria-hidden="true" className={RAIL_BLOCK_FADE_CLASS}>
          ···
        </span>
      ) : (
        <span className={RAIL_LABEL_FADE_CLASS}>{words}</span>
      )}
    </button>
  )
})
