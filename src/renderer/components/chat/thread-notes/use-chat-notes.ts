/**
 * The chat side of thread notes, used by the message list: saving a
 * selection, tinting saved excerpts in their bubbles, and scrolling to (and
 * pulsing) an excerpt when the Notes panel or the rail asks.
 */
import { UNASSIGNED_PROJECT_ID } from '@shared/types/web-projects.types'
import type { Virtualizer } from '@tanstack/react-virtual'
import { useReducedMotion } from 'framer-motion'
import { createContext, useCallback, useEffect, useId, useRef, useState } from 'react'
import { toast } from 'sonner'
import { NOTE_HUE } from '@/components/chat/NoteChip'
import { openNotesTab, openQuickNotesTab } from '@/components/shell/column-tab-focus'
import { sessionAgentDisplayName } from '@/hooks/use-agent-display-name'
import { isMobileWebShellViewport } from '@/hooks/use-mobile-web-shell'
import { logFrontendError } from '@/lib/log-api'
import {
  type ExcerptPayload,
  findExcerptRange,
  messageBubbleSelector
} from '@/lib/thread-notes/excerpt-dom'
import {
  type NoteColor,
  type NoteSourceState,
  resolveNoteSource,
  type ThreadNote
} from '@/lib/thread-notes/note-model'
import { whenScrollSettled } from '@/lib/thread-notes/scroll-settle'
import { sessionProjectId, useAcpStore } from '@/stores/acp-store'
import { useQuickChatSessionId } from '@/stores/quick-chat-store'
import { findThreadNote, useThreadNotesStore } from '@/stores/thread-notes-store'
import type { TimelineItem, TurnTimelineItem } from '../chat-timeline'

/** Index of the timeline row that holds `messageId` (directly or inside a turn's activity), or -1. */
export function timelineIndexOfMessage(
  items: readonly TurnTimelineItem[],
  messageId: string
): number {
  const holds = (item: TimelineItem | TurnTimelineItem): boolean =>
    item.kind === 'activity'
      ? item.items.some(holds)
      : item.kind === 'message' && item.message.id === messageId
  return items.findIndex(holds)
}

const bubbleSelector = messageBubbleSelector

/**
 * The chat's "Save to Notes" for its messages, so a message's touch actions
 * (the actions sheet, select-text mode) can save without a pointer
 * selection. Undefined where the chat cannot keep notes.
 */
export const NoteSaveContext = createContext<((payload: ExcerptPayload) => void) | undefined>(
  undefined
)

/**
 * In-chat note highlights. Each mounted chat list registers the ranges of the
 * excerpts it shows; the union per hue is published to the CSS Custom
 * Highlight API (`::highlight(troupe-note-<hue>)` in index.css), so the
 * rendered message DOM is never touched. Where the API is missing the tint is
 * skipped; the rail and the jump pulse still work.
 */

type HighlightColor = Exclude<NoteColor, 'neutral'>
const COLORS: readonly HighlightColor[] = ['amber', 'violet', 'blue', 'emerald']

const owners = new Map<string, Map<HighlightColor, Range[]>>()

interface HighlightRegistryLike {
  set: (name: string, value: unknown) => void
  delete: (name: string) => void
}

function registry(): HighlightRegistryLike | null {
  const css = (globalThis as { CSS?: { highlights?: HighlightRegistryLike } }).CSS
  const Ctor = (globalThis as { Highlight?: new (...ranges: Range[]) => unknown }).Highlight
  return css?.highlights && Ctor ? css.highlights : null
}

function highlightsSupported(): boolean {
  return registry() !== null
}

function publish(): void {
  const reg = registry()
  if (!reg) return
  const Ctor = (globalThis as unknown as { Highlight: new (...ranges: Range[]) => unknown })
    .Highlight
  for (const color of COLORS) {
    const ranges: Range[] = []
    for (const byColor of owners.values()) ranges.push(...(byColor.get(color) ?? []))
    const name = `troupe-note-${color}`
    if (ranges.length === 0) reg.delete(name)
    else reg.set(name, new Ctor(...ranges))
  }
}

/** Replace one chat list's highlight ranges. */
function setNoteHighlights(owner: string, ranges: Map<NoteColor, Range[]>): void {
  const next = new Map<HighlightColor, Range[]>()
  for (const [color, list] of ranges) {
    if (color !== 'neutral' && list.length > 0) next.set(color, list)
  }
  if (next.size === 0 && !owners.has(owner)) return
  if (next.size === 0) owners.delete(owner)
  else owners.set(owner, next)
  publish()
}

function clearNoteHighlights(owner: string): void {
  if (owners.delete(owner)) publish()
}

const PULSE_MS = 600
/** Reduced motion: a static ring held long enough to be found. */
const STATIC_PULSE_MS = 1200

/** One box of a jump pulse, in the timeline content's coordinates. */
export interface NotePulseBox {
  left: number
  top: number
  width: number
  height: number
}

/**
 * The one jump pulse on screen: tints over the excerpt's line boxes, or (when
 * the text cannot be placed) a ring round the whole bubble. `key` changes per
 * pulse so a repeat restarts the animation.
 */
export interface NotePulse {
  key: number
  hueVar: string
  mode: 'text' | 'ring'
  boxes: NotePulseBox[]
}

let pulseKey = 0

/**
 * Where to draw the pulse for `range` in `bubble`, relative to `content` (the
 * positioned timeline container the overlay is drawn in). Null when the
 * bubble is not inside it.
 */
function measurePulse(
  content: HTMLElement,
  bubble: HTMLElement,
  range: Range | null,
  hueVar: string
): NotePulse | null {
  if (!content.contains(bubble)) return null
  const base = content.getBoundingClientRect()
  const toBox = (rect: DOMRect | DOMRectReadOnly, pad: number): NotePulseBox => ({
    left: rect.left - base.left - pad,
    top: rect.top - base.top,
    width: rect.width + pad * 2,
    height: rect.height
  })
  const rects = (
    range && typeof range.getClientRects === 'function' ? [...range.getClientRects()] : []
  ).filter((rect) => rect.width > 0 && rect.height > 0)
  pulseKey += 1
  if (rects.length > 0) {
    return { key: pulseKey, hueVar, mode: 'text', boxes: rects.map((rect) => toBox(rect, 1)) }
  }
  return { key: pulseKey, hueVar, mode: 'ring', boxes: [toBox(bubble.getBoundingClientRect(), 0)] }
}

/**
 * Tint each live excerpt inside its mounted source bubble. Rows mount and
 * unmount as the virtualized list scrolls and agent text streams in, so the
 * ranges are rebuilt (once per frame at most) whenever the list's DOM changes.
 */
export function useThreadNoteHighlights(
  root: HTMLElement | null,
  notes: readonly ThreadNote[],
  sources: ReadonlyMap<string, NoteSourceState>
): void {
  const owner = useId()
  useEffect(() => {
    const live = notes.filter(
      (n) => n.kind === 'excerpt' && n.excerpt && sources.get(n.id)?.status === 'live'
    )
    if (!root || live.length === 0 || !highlightsSupported()) {
      clearNoteHighlights(owner)
      return
    }
    const apply = (): void => {
      const byColor = new Map<NoteColor, Range[]>()
      for (const note of live) {
        const source = sources.get(note.id)
        if (source?.status !== 'live' || !note.excerpt) continue
        for (const bubble of root.querySelectorAll<HTMLElement>(bubbleSelector(source.messageId))) {
          const range = findExcerptRange(bubble, note.excerpt, note.sourceOffset)
          if (!range) continue
          const list = byColor.get(note.color) ?? []
          list.push(range)
          byColor.set(note.color, list)
        }
      }
      setNoteHighlights(owner, byColor)
    }
    let frame = 0
    const schedule = (): void => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(apply)
    }
    apply()
    const observer = new MutationObserver(schedule)
    observer.observe(root, { childList: true, subtree: true, characterData: true })
    return () => {
      observer.disconnect()
      cancelAnimationFrame(frame)
      clearNoteHighlights(owner)
    }
  }, [root, notes, sources, owner])
}

/** Frames to wait for the target row to mount after the virtualizer scrolls. */
const MOUNT_FRAMES = 60

/**
 * Answer the Notes panel's jump requests for this chat: bring the source
 * message into view (through the virtualizer when its row is not mounted),
 * centre it, and pulse the excerpt once the scroll has landed (`scrollend`, or
 * the offset holding still, capped at `SCROLL_SETTLE_MAX_MS`), so a long smooth
 * scroll does not outlast the pulse. Reduced motion scrolls at once and holds a
 * static ring.
 *
 * Returns the pulse to draw. There is only ever one: a new jump cancels the
 * pending scroll wait and timers of the last one and replaces its pulse. The
 * pulse is React state, drawn by `NotePulseOverlay` beside the rows, so the
 * rows' own DOM is never touched.
 */
export function useNoteJump(
  sessionId: string,
  items: readonly TurnTimelineItem[],
  virtualizer: Virtualizer<HTMLDivElement, Element>,
  viewportEl: HTMLElement | null
): NotePulse | null {
  const reduced = useReducedMotion() ?? false
  const request = useThreadNotesStore((s) =>
    s.jumpRequest?.chatId === sessionId ? s.jumpRequest : null
  )
  // The message to land on, looked up again with every page while the request waits.
  const messageId = useAcpStore((s) => {
    const note = request && findThreadNote(request.noteId)
    if (!note) return undefined
    // After an agent switch the message is here under another id than the note has.
    const source = resolveNoteSource(note, s.messages[sessionId], false, sessionId)
    if (source.status === 'live') return source.messageId
    return note.chatId === sessionId ? note.sourceMessageId : undefined
  })
  const [pulse, setPulse] = useState<NotePulse | null>(null)
  const itemsRef = useRef(items)
  itemsRef.current = items
  // Settling the request re-renders with no request; the scheduled frame and
  // pulse timers must outlive that, so they live in refs, reset by the next
  // jump and cleared on unmount.
  const frameRef = useRef(0)
  const settleTimerRef = useRef(0)
  const cancelSettleRef = useRef<(() => void) | null>(null)
  const clearTimerRef = useRef(0)
  const cancelPending = useCallback((): void => {
    cancelAnimationFrame(frameRef.current)
    window.clearTimeout(settleTimerRef.current)
    cancelSettleRef.current?.()
    cancelSettleRef.current = null
    window.clearTimeout(clearTimerRef.current)
  }, [])
  useEffect(() => cancelPending, [cancelPending])
  // A chat switch drops a pulse drawn for the last chat.
  // biome-ignore lint/correctness/useExhaustiveDependencies: sessionId is the trigger
  useEffect(() => {
    cancelPending()
    setPulse(null)
  }, [sessionId, cancelPending])

  useEffect(() => {
    if (!request || !viewportEl) return
    const note = findThreadNote(request.noteId)
    if (!note || !messageId) return
    useThreadNotesStore.getState().settleRequest('jump', request.nonce)
    cancelPending()
    setPulse(null)
    let frames = 0
    const behavior: ScrollBehavior = reduced ? 'auto' : 'smooth'
    const duration = reduced ? STATIC_PULSE_MS : PULSE_MS
    const hueVar = NOTE_HUE[note.color].hueVar
    const play = (bubble: HTMLElement): void => {
      const content = bubble.closest<HTMLElement>(PULSE_CONTENT_SELECTOR)
      // Measured after the scroll settles, where the excerpt landed.
      const range = note.excerpt ? findExcerptRange(bubble, note.excerpt, note.sourceOffset) : null
      const next = content ? measurePulse(content, bubble, range, hueVar) : null
      if (!next) return
      setPulse(next)
      clearTimerRef.current = window.setTimeout(() => {
        setPulse((current) => (current?.key === next.key ? null : current))
      }, duration)
    }
    const land = (bubble: HTMLElement): void => {
      const range = note.excerpt ? findExcerptRange(bubble, note.excerpt, note.sourceOffset) : null
      const target = range?.startContainer.parentElement ?? bubble
      target.scrollIntoView({ block: 'center', behavior })
      const settled = (): void => {
        cancelSettleRef.current = null
        if (bubble.isConnected) play(bubble)
        else {
          const again = find()
          if (again) play(again)
        }
      }
      if (reduced) settleTimerRef.current = window.setTimeout(settled, 0)
      else cancelSettleRef.current = whenScrollSettled(viewportEl, settled)
    }
    const find = (): HTMLElement | null => viewportEl.querySelector(bubbleSelector(messageId))
    const mounted = find()
    if (mounted) {
      land(mounted)
    } else {
      const index = timelineIndexOfMessage(itemsRef.current, messageId)
      if (index < 0) {
        void logFrontendError({
          level: 'info',
          source: 'threadNotes',
          message: 'Note jump: the source message is not in the loaded timeline'
        })
        return
      }
      virtualizer.scrollToIndex(index, { align: 'center' })
      const wait = (): void => {
        const bubble = find()
        if (bubble) land(bubble)
        else if (++frames < MOUNT_FRAMES) frameRef.current = requestAnimationFrame(wait)
      }
      frameRef.current = requestAnimationFrame(wait)
    }
  }, [request, messageId, viewportEl, virtualizer, reduced, cancelPending])

  return pulse
}

/** The timeline container the pulse overlay is positioned in. */
const PULSE_CONTENT_SELECTOR = '[data-slot="message-scroller-content"]'

/** One toast at a time, so saving twice in a row restarts it instead of stacking. */
const SAVED_TOAST_ID = 'thread-note-saved'

/**
 * Save a chat selection as an excerpt note on this chat and show the Notes
 * panel (keeping focus where it is), or, on the phone shell where there is no
 * panel, confirm with a toast. A quick or older chat keeps notes too: the
 * quick chat view opens its Notes panel, and elsewhere (its own window) the
 * toast confirms. Returns the handler, or undefined for a chat nothing is
 * known of yet.
 */
export function useSaveExcerptNote(
  chatId: string
): ((payload: ExcerptPayload, index?: number) => void) | undefined {
  const projectId = useAcpStore((s) => sessionProjectId(s, chatId))
  const unassigned = useAcpStore((s) => {
    const session = s.sessions[chatId]
    return session?.kind === 'quick' || session?.projectId === UNASSIGNED_PROJECT_ID
  })
  const inQuickView = useQuickChatSessionId() === chatId
  const authorOf = useExcerptAuthor(chatId)
  const save = useCallback(
    (payload: ExcerptPayload, index?: number) => {
      const { source } = payload
      const note = useThreadNotesStore.getState().addExcerptNote(
        {
          chatId,
          excerpt: payload.text,
          isCode: payload.isCode,
          sourceMessageId: source?.messageId,
          sourceRole: source?.role,
          sourceAuthor: source ? authorOf(source.role) : undefined,
          sourceOffset: source?.offset
        },
        index
      )
      if (!note) {
        toast.error('Could not save that selection to Notes.')
        return
      }
      // The phone shell has no Notes panel to open, so confirm with a toast.
      if (isMobileWebShellViewport() || (!inQuickView && !projectId))
        toast('Saved to Notes', { id: SAVED_TOAST_ID, duration: 2000 })
      else if (!projectId || inQuickView) openQuickNotesTab()
      else openNotesTab(projectId, { focus: false })
    },
    [chatId, projectId, inQuickView, authorOf]
  )
  return projectId || unassigned || inQuickView ? save : undefined
}

/**
 * The author shown on a note saved from `role`'s message in this chat. The
 * agent's name is read from the store when the note is saved, not captured at
 * render: a restored chat gets its name from the session index and the config
 * list, which can land after the chat first renders, and a render-time value
 * would save "Agent" for a save made just after a reload.
 */
export function useExcerptAuthor(chatId: string): (role: 'user' | 'agent') => string {
  return useCallback(
    (role) =>
      role === 'user'
        ? 'You'
        : (sessionAgentDisplayName(useAcpStore.getState(), chatId) ?? 'Agent'),
    [chatId]
  )
}
