import { useVirtualizer } from '@tanstack/react-virtual'
import {
  type MutableRefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState
} from 'react'
import {
  BOTTOM_THRESHOLD_PX,
  MessageScroller,
  MessageScrollerButton,
  MessageScrollerContent,
  MessageScrollerItem,
  MessageScrollerProvider,
  MessageScrollerViewport,
  useMessageScroller
} from '@/components/ui/message-scroller'
import { useMobileWebShell } from '@/hooks/use-mobile-web-shell'
import type { SessionId } from '@/lib/acp-api'
import type { SelectionContext } from '@/lib/composer/selection-context'
import type { FilePathResolutionContext } from '@/lib/file-path-links'
import type { NoteSourceState, ThreadNote } from '@/lib/thread-notes/note-model'
import { cn } from '@/lib/utils'
import { useAcpStore } from '@/stores/acp-store'
import { hasUnloadedHistory, isHistoryHeadLoaded } from '@/stores/acp-store/history-head'
import { useThreadNotes } from '@/stores/thread-notes-store'
import { useToolCallRevealStore } from '@/stores/tool-call-reveal-store'
import { useNoteSources } from '../notes/note-sources'
import { AgentSwitchSeparator } from './AgentSwitchSeparator'
import { ChatEmptyState } from './ChatEmptyState'
import { ChatMessage } from './ChatMessage'
import { CHAT_GUTTER_X, NOTE_RAIL_GUTTER_L } from './chat-layout'
import {
  groupTurnActivity,
  stabilizedTimeline,
  type TimelineItem,
  type TurnTimelineItem
} from './chat-timeline'
import { OlderHistoryBanner, type OlderHistoryPhase } from './OlderHistoryBanner'
import { useOlderHistoryPhase } from './older-history-phase'
import { useOpencodeStatusLine } from './opencode-status'
import { RowReveal } from './RowReveal'
import { SelectionContextLayer } from './SelectionContextLayer'
import { ThoughtGroup } from './ThoughtGroup'
import { ToolCallCard } from './ToolCallCard'
import { TurnActivity } from './TurnActivity'
import { NoteMinimapRail, type NoteRailBridge, noteRailDots } from './thread-notes/NoteMinimapRail'
import { NotePulseOverlay } from './thread-notes/NotePulseOverlay'
import {
  NoteSaveContext,
  useExcerptAuthor,
  useNoteJump,
  useSaveExcerptNote,
  useThreadNoteHighlights
} from './thread-notes/use-chat-notes'
import { isSubagentCall } from './tool-call-summary'
import { type EnterTracker, useEnterTracker } from './use-enter-tracker'
import { WorktreeCreationCard } from './WorktreeCreationCard'

/**
 * Space above the first row and below the last. It lives in the virtualizer
 * (`paddingStart`/`paddingEnd`), not as CSS padding on the viewport: the
 * virtualizer must see the same end as the DOM, or its pinned bottom and
 * `scrollHeight` differ by this amount and the two pull the scroll apart.
 */
const LIST_PADDING_Y_PX = 24

/** Distance from the end is never negative, so the virtualizer never sees the reader at the end. */
const NEVER_AT_END_PX = -1

/** Rows mounted before the virtualizer has measured its viewport (first paint of a chat). */
export const FIRST_PAINT_TAIL_ROWS = 20

/**
 * Pre-measurement height guess per row kind. Rows are measured once mounted;
 * closer guesses keep the total height (and so `scrollToEnd` on open and the
 * scrollbar) from jumping as rows get measured.
 */
function estimateRowSize(item: TurnTimelineItem | undefined): number {
  switch (item?.kind) {
    case 'message':
      return item.message.role === 'user' ? 72 : 160
    case 'activity':
    case 'tool':
    case 'thought-group':
      return 44
    case 'switch':
    case 'reload':
      return 32
    default:
      return 120
  }
}

/** Reports the live item count to the scroller so the jump button can badge unread. */
function ItemCountReporter({ count }: { count: number }): null {
  const { setItemCount } = useMessageScroller()
  useEffect(() => {
    setItemCount(count)
  }, [count, setItemCount])
  return null
}

interface ChatMessageListProps {
  items: TimelineItem[]
  /** Active session — resets enter-animation baseline on switch. */
  sessionId: SessionId
  /** True for the complete duration of an in-flight agent turn. */
  showRunningIndicator: boolean
  /** Seed the composer with a user message's text (edit affordance). */
  onEditMessage?: (text: string) => void
  /** Add selected message text to the composer as a selection context. */
  onAddSelectionContext?: (context: SelectionContext) => void
  /** Re-run the latest user turn (regenerate affordance on agent replies). */
  onRetry?: () => void
  /** Filesystem roots used for safe file-path links in agent prose. */
  filePathContext?: FilePathResolutionContext
}

/** Index of the last visible message item in the turn-grouped timeline. */
function lastMessageIndex(items: TurnTimelineItem[]): number {
  for (let i = items.length - 1; i >= 0; i--) {
    if (items[i].kind === 'message') return i
  }
  return -1
}

/** Stable id for animate-enter tracking across message, tool, thought, and activity rows. */
function timelineItemId(it: TimelineItem): string {
  if (it.kind === 'message') return it.message.id
  if (it.kind === 'tool') return it.tool.toolCallId
  return it.key
}

/** Props shared between the list and its virtualized inner timeline. */
interface TimelineRenderProps {
  sessionId: SessionId
  groupedItems: TurnTimelineItem[]
  lastMsgIndex: number
  enter: EnterTracker
  onEditMessage?: (text: string) => void
  onRetry?: () => void
  filePathContext?: FilePathResolutionContext
  statusLine: string | null
  /** Whether the scroller log announces additions (off on the mobile shell). */
  live: boolean
  /** The chat's notes and where their sources are (highlights, rail, jumps). */
  notes: readonly ThreadNote[]
  noteSources: ReadonlyMap<string, NoteSourceState>
  railBridge: MutableRefObject<NoteRailBridge | null>
  onOlderPhase: (phase: OlderHistoryPhase) => void
  onLiveEdge: (atLiveEdge: boolean) => void
  onTop: (atTop: boolean) => void
}

/**
 * Virtualized timeline body. Lives inside <MessageScrollerProvider> so it can
 * read `viewportEl` (the virtualizer's scroll element) and `pinned` (follow
 * state) from the scroller context. Only near-viewport rows are mounted.
 */
function VirtualizedTimeline({
  sessionId,
  groupedItems,
  lastMsgIndex,
  enter,
  onEditMessage,
  onRetry,
  filePathContext,
  statusLine,
  live,
  notes,
  noteSources,
  railBridge,
  onOlderPhase,
  onLiveEdge,
  onTop
}: TimelineRenderProps): React.JSX.Element {
  const { viewportEl, pinned, anchoring, setEndScroller, scrollToEnd, notifyContentResize } =
    useMessageScroller()
  // `anchorTo: 'end'` holds the visible row in place when older history is
  // prepended (keys must stay stable). Following the stream has one writer:
  // the browser's scroll anchoring where supported, else the virtualizer,
  // which keeps a pinned viewport pinned while the last row grows and follows
  // appended rows. It stops the moment the reader lets go of the live edge.
  const virtualizerFollows = pinned && !anchoring
  useEffect(() => {
    onLiveEdge(pinned)
  }, [pinned, onLiveEdge])
  useEffect(() => {
    if (!viewportEl) return
    const report = (): void => onTop(viewportEl.scrollTop < 1)
    report()
    viewportEl.addEventListener('scroll', report, { passive: true })
    return () => viewportEl.removeEventListener('scroll', report)
  }, [viewportEl, onTop])
  const estimateItemsRef = useRef(groupedItems)
  estimateItemsRef.current = groupedItems
  const estimateSize = useCallback(
    (index: number) => estimateRowSize(estimateItemsRef.current[index]),
    []
  )
  const virtualizer = useVirtualizer({
    count: groupedItems.length,
    getScrollElement: () => viewportEl,
    estimateSize,
    overscan: 6,
    getItemKey: (i) => groupedItems[i]?.key ?? i,
    paddingStart: LIST_PADDING_Y_PX,
    paddingEnd: LIST_PADDING_Y_PX,
    anchorTo: 'end',
    // Row positions and the log's height are written straight to the DOM. A
    // row that grows (the streaming reply, a reveal, a card loading its diff)
    // moves the rows below it and resizes the log without re-rendering the
    // list; React renders only when the visible range changes. Without it,
    // each growth re-rendered every visible row, synchronously (flushSync)
    // inside the resize observer while the list follows the stream. 'position'
    // mode writes `top`, so rows do not each become a compositor layer.
    directDomUpdates: true,
    directDomUpdatesMode: 'position',
    followOnAppend: virtualizerFollows,
    scrollEndThreshold: virtualizerFollows ? BOTTOM_THRESHOLD_PX : NEVER_AT_END_PX,
    onChange: (instance) => reportSize(instance.getTotalSize())
  })
  // The log's height is the virtualizer's total, so the list reports its
  // resizes to the scroller (see `contentResize="reported"`): after a row
  // measurement (onChange) and after a render that changed the rows. The
  // first size goes unreported: the scroller reads its own state on mount.
  const reportedSizeRef = useRef<number | null>(null)
  const requestOlderRef = useRef<() => void>(() => {})
  function reportSize(total: number): void {
    const previous = reportedSizeRef.current
    if (previous === total) return
    reportedSizeRef.current = total
    if (previous !== null) notifyContentResize()
    requestOlderRef.current()
  }
  useLayoutEffect(() => {
    reportSize(virtualizer.getTotalSize())
  })

  const notePulse = useNoteJump(sessionId, groupedItems, virtualizer, viewportEl)
  useThreadNoteHighlights(viewportEl, notes, noteSources)
  // The rail places its dots from measured rows when the list is windowed.
  railBridge.current = {
    fractionOf: (index) => {
      const row = virtualizer.measurementsCache[index]
      const total = virtualizer.getTotalSize()
      return row && total > 0
        ? (row.start + row.size / 2) / total
        : (index + 0.5) / Math.max(groupedItems.length, 1)
    }
  }

  // The jump-to-latest button and viewport resizes go through the virtualizer,
  // so they land on the measured end, not on an estimated scrollHeight.
  useEffect(() => {
    setEndScroller((behavior) =>
      virtualizer.scrollToEnd({ behavior: behavior === 'smooth' ? 'smooth' : 'auto' })
    )
    return () => setEndScroller(null)
  }, [virtualizer, setEndScroller])

  // Open a session at its live edge. The list stays mounted across session
  // switches, and new keys give `anchorTo: 'end'` nothing to anchor to.
  // biome-ignore lint/correctness/useExhaustiveDependencies: sessionId retriggers the jump on a session switch
  useEffect(() => {
    if (viewportEl) scrollToEnd('auto')
  }, [sessionId, viewportEl, scrollToEnd])

  // `followOnAppend` follows only when the count grows. A coalesced flush can
  // append rows and trim the same number from the head of the live window
  // (`trimLiveWindow`), so the count stays and the new tail would stay below
  // the fold. Follow that case too, but only for a reader at the live edge;
  // history browsing keeps its place. A session switch is the effect above.
  const lastItemKey = groupedItems[groupedItems.length - 1]?.key
  const tailRef = useRef({ sessionId, count: groupedItems.length, lastKey: lastItemKey })
  useEffect(() => {
    const before = tailRef.current
    tailRef.current = { sessionId, count: groupedItems.length, lastKey: lastItemKey }
    if (before.sessionId !== sessionId || !pinned) return
    if (lastItemKey === before.lastKey || groupedItems.length > before.count) return
    virtualizer.scrollToEnd()
  }, [sessionId, groupedItems.length, lastItemKey, pinned, virtualizer])

  // A Background row in the status pill asks to show its card: bring the row
  // holding it into the virtual window; the card scrolls itself into place.
  const revealTarget = useToolCallRevealStore((s) =>
    s.target?.sessionId === sessionId ? s.target : null
  )
  const itemsRef = useRef(groupedItems)
  itemsRef.current = groupedItems
  useEffect(() => {
    if (!revealTarget) return
    const holds = (item: TimelineItem | TurnTimelineItem): boolean =>
      item.kind === 'activity'
        ? item.items.some(holds)
        : item.kind === 'tool' && item.tool.toolCallId === revealTarget.toolCallId
    const index = itemsRef.current.findIndex(holds)
    if (index >= 0) virtualizer.scrollToIndex(index, { align: 'center' })
  }, [revealTarget, virtualizer])

  // Reverse infinite scroll: page older messages in once the first row shows,
  // for a reader who scrolled up to it, and for a cut history too short to
  // scroll. The newest messages of one long turn fold into a row or two, so
  // waiting for the scroll would leave everything before them out of reach.
  // A first paint that fills the viewport, and a chat that starts at its head,
  // ask for nothing, so opening a chat never pulls the whole transcript back
  // into the live window. The store guards concurrent loads; the local flag
  // avoids spamming on rapid range notifications. `anchorTo: 'end'` keeps the
  // reader's position across the prepend.
  const loadingOlderRef = useRef(false)
  // The first message a page before it failed for: Try again moves it, and filling resumes.
  const failedFillRef = useRef<string | null>(null)
  const startIndex = virtualizer.range?.startIndex
  requestOlderRef.current = () => {
    const first = virtualizer.range?.startIndex
    if (first === undefined || first > 0) return
    if (groupedItems.length === 0 || loadingOlderRef.current) return
    if (viewportEl === null || viewportEl.clientHeight === 0) return
    const loaded = () => useAcpStore.getState().messages[sessionId]
    const head = loaded()?.[0]?.id
    if (virtualizer.getTotalSize() > viewportEl.clientHeight) {
      if (pinned || isHistoryHeadLoaded(sessionId, loaded())) return
    } else if (failedFillRef.current === head || !hasUnloadedHistory(sessionId, loaded())) {
      return
    }
    loadingOlderRef.current = true
    onOlderPhase('loading')
    void useAcpStore
      .getState()
      .loadOlderMessages(sessionId, 50)
      .then((result) => {
        failedFillRef.current = result === 'failed' ? (head ?? null) : null
        onOlderPhase(result === 'failed' ? 'error' : 'idle')
      })
      .finally(() => {
        loadingOlderRef.current = false
        // The page may still leave the viewport unfilled. Look again once it is drawn,
        // unless it moved nothing.
        if (loaded()?.[0]?.id !== head) requestAnimationFrame(() => requestOlderRef.current())
      })
  }
  // A page Try again brought can fold into the rows already there and change only this.
  const headId = useAcpStore((s) => s.messages[sessionId]?.[0]?.id)
  // biome-ignore lint/correctness/useExhaustiveDependencies: each of these can bring the first row on screen or a page before it
  useEffect(() => {
    requestOlderRef.current()
  }, [startIndex, groupedItems.length, headId, sessionId, viewportEl, pinned])
  // A viewport that grows past the rows shows no new row, so none of the above changes.
  useEffect(() => {
    if (!viewportEl) return
    const observer = new ResizeObserver(() => requestOlderRef.current())
    observer.observe(viewportEl)
    return () => observer.disconnect()
  }, [viewportEl])

  // When the reader returns to the live edge, drop the per-session backfill
  // allowance so the next coalesced flush trims the window back to the live
  // bound. Bounded browsing: load-on-scroll-up grows the retained window; coming
  // back to the live edge shrinks it again. Best-effort (optional chaining) so
  // isolated tests that mock the store don't crash on the unconditional call.
  useEffect(() => {
    if (!pinned) return
    useAcpStore.getState?.()?.clearSessionBackfill?.(sessionId)
  }, [pinned, sessionId])

  const renderItemContent = (item: TurnTimelineItem, index: number): React.JSX.Element => {
    if (item.kind === 'activity') {
      return (
        <TurnActivity
          items={item.items}
          active={item.active}
          durationMs={item.durationMs}
          attentionRequired={item.attentionRequired}
          hasFinalResponse={item.hasFinalResponse}
          enter={enter}
          statusLine={item.active ? statusLine : null}
          filePathContext={filePathContext}
        />
      )
    }
    if (item.kind === 'tool') {
      // A subagent lives in the agents tray above the composer, not in the transcript.
      if (isSubagentCall(item.tool)) return <></>
      const id = item.tool.toolCallId
      return (
        <RowReveal animate={enter.animate(id)} staggerIndex={enter.staggerIndex(id)}>
          <ToolCallCard toolCall={item.tool} filePathContext={filePathContext} />
        </RowReveal>
      )
    }
    if (item.kind === 'thought-group') {
      return (
        <RowReveal animate={enter.animate(item.key)} staggerIndex={enter.staggerIndex(item.key)}>
          <ThoughtGroup messages={item.messages} isLiveTail={false} />
        </RowReveal>
      )
    }
    // Worktree-creation progress row — a session-lifetime launch record.
    if (item.kind === 'reload') {
      return (
        <div role="status" className="flex items-center gap-3 py-1 text-2xs text-muted-foreground">
          <span aria-hidden="true" className="h-px flex-1 bg-border" />
          <span>Agent reloaded</span>
          <span aria-hidden="true" className="h-px flex-1 bg-border" />
        </div>
      )
    }
    if (item.kind === 'worktree') {
      return (
        <RowReveal animate={enter.animate(item.key)} staggerIndex={enter.staggerIndex(item.key)}>
          <WorktreeCreationCard progressId={item.progressId} />
        </RowReveal>
      )
    }
    // CAP-2 (spec-in-chat-agent-switch): borderless agent-switch separator.
    if (item.kind === 'switch') {
      return <AgentSwitchSeparator switch={item.switch} />
    }
    return (
      <ChatMessage
        message={item.message}
        showHeader
        isLast={index === groupedItems.length - 1}
        isTurnTail={item.isTurnTail}
        turnText={item.turnText}
        actionsPinned={index === lastMsgIndex}
        animateEnter={item.isTurnTail ? false : enter.animate(item.message.id)}
        onEdit={onEditMessage}
        onRetry={onRetry}
        filePathContext={filePathContext}
      />
    )
  }

  // Fallback: until the viewport has been measured (jsdom in tests, or the
  // first paint), render all items in normal flow so content is present. A
  // viewport that later collapses to zero height (a minimized window) keeps the
  // windowed layout: swapping in the whole transcript moves scrollTop, and the
  // restore clamps it to the end and caches row sizes at mid-restore widths.
  const virtualItems = virtualizer.getVirtualItems()
  const windowedRef = useRef(false)
  if (virtualItems.length > 0) windowedRef.current = true
  if (viewportEl === null || (virtualItems.length === 0 && !windowedRef.current)) {
    // Opening a chat lands here for a commit or two before the virtualizer has
    // a measured viewport. Mount only the tail then: the reader opens at the
    // live edge, and the whole window (up to 300 rows of markdown) was built
    // just to be thrown away. A viewport with no layout height (jsdom) still
    // gets every row in normal flow.
    const firstIndex =
      viewportEl === null || viewportEl.clientHeight > 0
        ? Math.max(0, groupedItems.length - FIRST_PAINT_TAIL_ROWS)
        : 0
    const rendered = firstIndex === 0 ? groupedItems : groupedItems.slice(firstIndex)
    return (
      <MessageScrollerContent live={live} className="relative mx-auto w-full max-w-3xl py-4">
        {rendered.map((item, offset) => (
          <MessageScrollerItem
            key={item.key}
            messageId={item.key}
            scrollAnchor={item.kind === 'message' && item.message.role === 'user'}
          >
            {renderItemContent(item, firstIndex + offset)}
          </MessageScrollerItem>
        ))}
        <NotePulseOverlay pulse={notePulse} />
      </MessageScrollerContent>
    )
  }

  return (
    <MessageScrollerContent
      ref={virtualizer.containerRef}
      live={live}
      className="mx-auto w-full max-w-3xl"
      style={{ position: 'relative' }}
    >
      {virtualItems.map((virtualItem) => {
        const item = groupedItems[virtualItem.index]
        if (!item) return null
        return (
          <MessageScrollerItem
            key={virtualItem.key}
            ref={virtualizer.measureElement}
            messageId={item.key}
            scrollAnchor={item.kind === 'message' && item.message.role === 'user'}
            data-index={virtualItem.index}
            style={{ position: 'absolute', left: 0, width: '100%' }}
          >
            {renderItemContent(item, virtualItem.index)}
          </MessageScrollerItem>
        )
      })}
      <NotePulseOverlay pulse={notePulse} />
    </MessageScrollerContent>
  )
}

/**
 * Scrollable message thread built on the MessageScroller engine. Agent process
 * output is grouped into one turn-level disclosure; the final reply remains a
 * normal message below it.
 */
export function ChatMessageList({
  items,
  sessionId,
  showRunningIndicator,
  onEditMessage,
  onAddSelectionContext,
  onRetry,
  filePathContext
}: ChatMessageListProps): React.JSX.Element {
  const opencodeNotice = useAcpStore((s) => s.sessions[sessionId]?.opencodeNotice)
  // Ticks once a second only while an OpenCode retry counts down.
  const statusLine = useOpencodeStatusLine(opencodeNotice)
  // The mobile shell announces turn events through its own live region, so the
  // log stops re-announcing rows as the virtualiser mounts them.
  const live = !useMobileWebShell()
  const groupedItems = useMemo(
    () => groupTurnActivity(items, showRunningIndicator),
    [items, showRunningIndicator]
  )
  // Stabilize item identity across commits: the grouping pipeline mints
  // fresh wrapper objects every time, which would force every memoized row
  // to re-render per store flush. Unchanged items reuse their previous
  // object so memo comparison actually bails.
  const stableRef = useRef<TurnTimelineItem[]>([])
  const stableItems = useMemo(() => {
    stableRef.current = stabilizedTimeline(stableRef.current, groupedItems)
    return stableRef.current
  }, [groupedItems])
  const lastMsgIndex = useMemo(() => lastMessageIndex(stableItems), [stableItems])
  const notes = useThreadNotes(sessionId)
  const noteSources = useNoteSources(sessionId, notes)
  const railBridge = useRef<NoteRailBridge | null>(null)
  const saveNote = useSaveExcerptNote(sessionId)
  const authorOf = useExcerptAuthor(sessionId)
  const noteDrag = useMemo(() => ({ chatId: sessionId, authorOf }), [sessionId, authorOf])
  // While the rail shows, the messages start right of its 24px strip, so its
  // dots never sit over an avatar or the edge of a bubble.
  const railShown = useMemo(
    () => noteRailDots(stableItems, notes, noteSources).length > 0,
    [stableItems, notes, noteSources]
  )
  const itemIds = useMemo(() => items.map(timelineItemId), [items])
  const enter = useEnterTracker(sessionId, itemIds)
  const [atLiveEdge, setAtLiveEdge] = useState(true)
  const [atTop, setAtTop] = useState(false)
  const { phase: olderPhase, setPhase: setOlderPhase } = useOlderHistoryPhase(sessionId)
  const atHistoryHead = useAcpStore((s) => isHistoryHeadLoaded(sessionId, s.messages[sessionId]))
  const retryOlder = useCallback(() => {
    setOlderPhase('loading')
    void useAcpStore
      .getState()
      .loadOlderMessages(sessionId, 50)
      .then((result) => {
        setOlderPhase(result === 'failed' ? 'error' : 'idle')
      })
  }, [sessionId, setOlderPhase])

  if (items.length === 0 && !showRunningIndicator) {
    return <ChatEmptyState sessionId={sessionId} />
  }

  return (
    <SelectionContextLayer
      className="relative min-h-0 flex-1"
      onAdd={onAddSelectionContext}
      onSaveNote={saveNote}
      noteDrag={saveNote ? noteDrag : undefined}
    >
      {/* Edge fades: content dissolves into the header and the composer dock.
          Both use `terminal-bg`, the panel fill, so the bottom fade does not
          read as a shadow above the composer. */}
      <OlderHistoryBanner
        phase={olderPhase}
        atHead={atHistoryHead}
        atLiveEdge={atLiveEdge}
        atTop={atTop}
        onRetry={retryOlder}
      />
      <div className="pointer-events-none absolute inset-x-0 top-0 z-10 h-6 bg-gradient-to-b from-terminal-bg to-transparent" />
      <div className="pointer-events-none absolute inset-x-0 bottom-0 z-10 h-6 bg-gradient-to-t from-terminal-bg to-transparent" />
      <NoteSaveContext.Provider value={saveNote}>
        <MessageScrollerProvider autoScroll followContent={false} contentResize="reported">
          <ItemCountReporter count={stableItems.length} />
          <MessageScroller>
            <MessageScrollerViewport className={cn(CHAT_GUTTER_X, railShown && NOTE_RAIL_GUTTER_L)}>
              <VirtualizedTimeline
                sessionId={sessionId}
                groupedItems={stableItems}
                lastMsgIndex={lastMsgIndex}
                enter={enter}
                filePathContext={filePathContext}
                onEditMessage={onEditMessage}
                onRetry={onRetry}
                statusLine={statusLine}
                live={live}
                notes={notes}
                noteSources={noteSources}
                railBridge={railBridge}
                onOlderPhase={setOlderPhase}
                onLiveEdge={setAtLiveEdge}
                onTop={setAtTop}
              />
            </MessageScrollerViewport>
            <MessageScrollerButton />
          </MessageScroller>
          <NoteMinimapRail
            chatId={sessionId}
            items={stableItems}
            notes={notes}
            sources={noteSources}
            bridge={railBridge}
          />
        </MessageScrollerProvider>
      </NoteSaveContext.Provider>
    </SelectionContextLayer>
  )
}
