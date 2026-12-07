import { useEffect, useRef } from 'react'
import { NOTE_HUE } from '@/components/chat/NoteChip'
import { useMessageScroller } from '@/components/ui/message-scroller'
import { FOCUS_RING_CLASS } from '@/components/ui/panel-styles'
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from '@/components/ui/tooltip'
import { type NoteSourceState, noteTitle, type ThreadNote } from '@/lib/thread-notes/note-model'
import { cn } from '@/lib/utils'
import { useThreadNotesStore } from '@/stores/thread-notes-store'
import type { TurnTimelineItem } from '../chat-timeline'
import { timelineIndexOfMessage } from './use-chat-notes'

/** Reads row positions from the virtualizer, which lives inside the timeline. */
export interface NoteRailBridge {
  /** Centre of row `index` as a fraction of the thread's height. */
  fractionOf: (index: number) => number
}

interface NoteMinimapRailProps {
  chatId: string
  items: readonly TurnTimelineItem[]
  notes: readonly ThreadNote[]
  sources: ReadonlyMap<string, NoteSourceState>
  bridge: { current: NoteRailBridge | null }
}

/** The track's inset from the top and bottom of the chat viewport (clear of the edge fades). */
const RAIL_INSET_PX = 24
/**
 * Dots closer than this (as a fraction of the thread) count as one spot, as
 * do notes on the same message: each later one steps down by
 * `STACK_OFFSET_PX` so every dot stays visible and clickable.
 */
const STACK_FRACTION = 0.01
const STACK_OFFSET_PX = 7

interface RailDot {
  note: ThreadNote
  messageId: string
  fraction: number
  /** How many dots above this one share its spot. */
  stack: number
}

/**
 * The rail's dots: one per live excerpt note whose message is in the loaded
 * timeline, top to bottom, with colliding dots stacked. Empty when the rail
 * should not show.
 */
export function noteRailDots(
  items: readonly TurnTimelineItem[],
  notes: readonly ThreadNote[],
  sources: ReadonlyMap<string, NoteSourceState>,
  fractionOf?: (index: number) => number
): RailDot[] {
  const placed = notes.flatMap((note) => {
    const source = sources.get(note.id)
    if (note.kind !== 'excerpt' || source?.status !== 'live') return []
    const index = timelineIndexOfMessage(items, source.messageId)
    if (index < 0) return []
    const fraction = fractionOf?.(index) ?? (index + 0.5) / Math.max(items.length, 1)
    return [
      { note, messageId: source.messageId, fraction: Math.min(1, Math.max(0, fraction)), stack: 0 }
    ]
  })
  placed.sort((a, b) => a.fraction - b.fraction)
  let anchor: RailDot | null = null
  let stack = 0
  for (const dot of placed) {
    const collides =
      anchor !== null &&
      (dot.messageId === anchor.messageId || dot.fraction - anchor.fraction < STACK_FRACTION)
    if (collides) {
      stack += 1
    } else {
      anchor = dot
      stack = 0
    }
    dot.stack = stack
  }
  return placed
}

/**
 * A thin track on the chat's left edge with one dot per live excerpt note,
 * placed where its message sits in the whole thread, and a brighter segment
 * for the part on screen. A dot jumps to its excerpt. Hidden when the chat
 * has no live excerpt notes.
 */
export function NoteMinimapRail({
  chatId,
  items,
  notes,
  sources,
  bridge
}: NoteMinimapRailProps): React.JSX.Element | null {
  const { viewportEl, onContentResize } = useMessageScroller()
  const viewRef = useRef<HTMLDivElement>(null)
  const dots = noteRailDots(items, notes, sources, bridge.current?.fractionOf)
  const shown = dots.length > 0

  // The on-screen segment follows the scroll by writing its style directly:
  // no React render per scroll frame.
  useEffect(() => {
    if (!viewportEl || !shown) return
    let frame = 0
    const read = (): void => {
      const el = viewRef.current
      if (!el) return
      const { scrollTop, scrollHeight, clientHeight } = viewportEl
      const total = Math.max(scrollHeight, 1)
      el.style.top = `${(scrollTop / total) * 100}%`
      el.style.height = `${Math.min(1, clientHeight / total) * 100}%`
    }
    const schedule = (): void => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(read)
    }
    read()
    viewportEl.addEventListener('scroll', schedule, { passive: true })
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(schedule)
    observer?.observe(viewportEl)
    const offContentResize = onContentResize(schedule)
    return () => {
      cancelAnimationFrame(frame)
      viewportEl.removeEventListener('scroll', schedule)
      observer?.disconnect()
      offContentResize()
    }
  }, [viewportEl, shown, onContentResize])

  if (!shown) return null

  return (
    <TooltipProvider delayDuration={300}>
      <nav
        aria-label="Note positions in this chat"
        data-testid="note-minimap-rail"
        className="pointer-events-none absolute left-0 z-20 w-6"
        style={{ top: RAIL_INSET_PX, bottom: RAIL_INSET_PX }}
      >
        <div aria-hidden="true" className="absolute inset-y-0 left-1/2 w-px bg-border" />
        <div
          ref={viewRef}
          aria-hidden="true"
          className="absolute top-0 left-1/2 h-full w-px -translate-x-1/2 bg-muted-foreground/60"
        />
        {dots.map(({ note, fraction, stack }) => (
          <Tooltip key={note.id}>
            <TooltipTrigger asChild>
              <button
                type="button"
                aria-label={`Jump to note: ${noteTitle(note)}`}
                onClick={() => useThreadNotesStore.getState().requestJump(chatId, note.id)}
                className={cn(
                  'group/dot pointer-events-auto absolute left-1/2 flex size-6 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full',
                  FOCUS_RING_CLASS
                )}
                style={{
                  top:
                    stack > 0
                      ? `calc(${fraction * 100}% + ${stack * STACK_OFFSET_PX}px)`
                      : `${fraction * 100}%`
                }}
              >
                <span
                  aria-hidden="true"
                  className={cn(
                    // 6px at rest, 8px on hover: a scale, never a size change.
                    'size-2 scale-75 rounded-full ring-2 ring-terminal-bg transition-[scale] duration-150 ease-out pointer-fine:group-hover/dot:scale-100 group-focus-visible/dot:scale-100 motion-reduce:transition-none',
                    NOTE_HUE[note.color].dot
                  )}
                />
              </button>
            </TooltipTrigger>
            <TooltipContent side="right" className="max-w-64 px-2.5 py-1.5 text-xs">
              <span className="line-clamp-2 break-words">{noteTitle(note)}</span>
            </TooltipContent>
          </Tooltip>
        ))}
      </nav>
    </TooltipProvider>
  )
}
