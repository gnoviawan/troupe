import { AnimatePresence, motion, useReducedMotion } from 'framer-motion'
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { BlockQuote, Note } from '@/components/icons'
import { Kbd } from '@/components/ui/kbd'
import { FOCUS_RING_OVERLAY_CLASS } from '@/components/ui/panel-styles'
import { createSelectionContext, type SelectionContext } from '@/lib/composer/selection-context'
import { logFrontendError } from '@/lib/log-api'
import { isMac } from '@/lib/platform'
import {
  type ExcerptPayload,
  excerptSourceOf,
  startExcerptDrag
} from '@/lib/thread-notes/excerpt-dom'
import { cn } from '@/lib/utils'
import { matchesShortcut, useKeyboardShortcutsStore } from '@/stores/keyboard-shortcuts-store'
import { iconPop } from './chat-motion'

/** Marks an element whose text can become a selection context (user and agent bubbles). */
const SOURCE_SELECTOR = '[data-selection-context-source]'
const CODE_BODY_SELECTOR = '[data-streamdown="code-block-body"]'
const SHORTCUT_LABEL = isMac ? '⌘L' : 'Ctrl+L'
const SAVE_SHORTCUT_LABEL = isMac ? '⌘⇧L' : 'Ctrl+Shift+L'
const BUTTON_HEIGHT = 32
const BUTTON_GAP = 6
/** The bar's width before it is measured: one action, or both. */
const EST_BAR_WIDTH = 164
const EST_BOTH_BAR_WIDTH = 324
/** The gap the bar keeps from the list's left and right edges. */
const BAR_MARGIN = 8
/** Below these list widths the bar drops its shortcut hints, then its labels. */
const COMPACT_HINTS_BELOW = 360
const ICONS_ONLY_BELOW = 260

/** How much of each action the bar shows at a list width. */
export type SelectionBarDensity = 'full' | 'labels' | 'icons'

export function selectionBarDensity(layerWidth: number): SelectionBarDensity {
  if (layerWidth < ICONS_ONLY_BELOW) return 'icons'
  if (layerWidth < COMPACT_HINTS_BELOW) return 'labels'
  return 'full'
}

/**
 * The bar's horizontal centre in the layer: on the selection, but moved in so
 * the whole bar (`barWidth`) keeps `BAR_MARGIN` from both edges. A layer too
 * narrow for that centres it.
 */
export function clampBarCentre(centre: number, layerWidth: number, barWidth: number): number {
  const half = barWidth / 2 + BAR_MARGIN
  if (layerWidth <= half * 2) return layerWidth / 2
  return Math.min(Math.max(centre, half), layerWidth - half)
}

interface MessageSelection {
  context: SelectionContext
  /** The same selection as a note excerpt, with the message it came from. */
  excerpt: ExcerptPayload
  /** Button anchor, relative to the layer: the selection's horizontal centre, its top and bottom. */
  centre: number
  /** The layer's width when the selection was read. */
  layerWidth: number
  top: number
  bottom: number
}

function elementOf(node: Node): Element | null {
  return node.nodeType === Node.ELEMENT_NODE ? (node as Element) : node.parentElement
}

/**
 * The current document selection when both of its ends are inside chat
 * messages of `root`, else null. A selection inside one code block keeps the
 * block's language.
 */
function readMessageSelection(root: HTMLElement): MessageSelection | null {
  const selection = document.getSelection()
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return null
  const range = selection.getRangeAt(0)
  const start = elementOf(range.startContainer)
  const end = elementOf(range.endContainer)
  if (!start || !end || !root.contains(start) || !root.contains(end)) return null
  const startSource = start.closest(SOURCE_SELECTOR)
  const endSource = end.closest(SOURCE_SELECTOR)
  if (!startSource || !endSource || !root.contains(startSource) || !root.contains(endSource)) {
    return null
  }
  if (start.closest('[contenteditable="true"]') || end.closest('[contenteditable="true"]')) {
    return null
  }
  const codeBody = start.closest(CODE_BODY_SELECTOR)
  const language =
    codeBody && codeBody === end.closest(CODE_BODY_SELECTOR)
      ? (codeBody.getAttribute('data-language') ?? '')
      : undefined
  const context = createSelectionContext(selection.toString(), language)
  if (!context) return null
  // jsdom has no Range#getBoundingClientRect; the start element is a fine fallback.
  const rect =
    typeof range.getBoundingClientRect === 'function'
      ? range.getBoundingClientRect()
      : start.getBoundingClientRect()
  const layer = root.getBoundingClientRect()
  const centre = rect.left + rect.width / 2 - layer.left
  return {
    context,
    excerpt: {
      text: context.text,
      isCode: context.language !== undefined,
      source: excerptSourceOf(range)
    },
    centre,
    layerWidth: layer.width,
    top: rect.top - layer.top,
    bottom: rect.bottom - layer.top
  }
}

/**
 * The current selection as a note excerpt when it lies inside chat messages
 * of `root` (a bubble itself works), else null. Used by the touch path, where
 * no floating bar shows.
 */
export function readSelectionExcerpt(root: HTMLElement): ExcerptPayload | null {
  return readMessageSelection(root)?.excerpt ?? null
}

/** Cmd+L / Ctrl+L adds to context; with Shift it saves to Notes. */
function selectionShortcut(event: KeyboardEvent): 'add' | 'save' | null {
  if (event.key.toLowerCase() !== 'l' || event.altKey) return null
  const mod = isMac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey
  if (!mod) return null
  return event.shiftKey ? 'save' : 'add'
}

function isBoundAppShortcut(event: KeyboardEvent): boolean {
  const { shortcuts } = useKeyboardShortcutsStore.getState()
  return Object.values(shortcuts).some((s) => matchesShortcut(event, s.customKey ?? s.defaultKey))
}

interface SelectionContextLayerProps {
  /** Adds the selection to the composer. Without it the layer is a plain container. */
  onAdd?: (context: SelectionContext) => void
  /** Saves the selection as a note on this chat; also lets it be dragged into the Notes panel. */
  onSaveNote?: (excerpt: ExcerptPayload) => void
  /** Who a dragged excerpt is attributed to, and which chat it belongs to. */
  noteDrag?: { chatId: string; authorOf: (role: 'user' | 'agent') => string }
  className?: string
  children: React.ReactNode
}

/**
 * Container for the message list that turns selected message text into a
 * selection context or a note. With a pointer selection it floats an
 * "Add to context | Save to Notes" bar near the selection; Cmd+L / Ctrl+L
 * adds the selection from the keyboard and Cmd+Shift+L / Ctrl+Shift+L saves
 * it. Touch selections get no floating bar (the OS selection menu owns that
 * space), but the shortcuts still work. A selection can also be dragged out
 * onto the Notes panel.
 */
export function SelectionContextLayer({
  onAdd,
  onSaveNote,
  noteDrag,
  className,
  children
}: SelectionContextLayerProps): React.JSX.Element {
  const rootRef = useRef<HTMLDivElement>(null)
  const reduced = useReducedMotion() ?? false
  const [current, setCurrent] = useState<MessageSelection | null>(null)
  const pointerRef = useRef<{ down: boolean; type: string }>({ down: false, type: 'mouse' })
  const enabled = onAdd !== undefined || onSaveNote !== undefined
  const both = onAdd !== undefined && onSaveNote !== undefined
  const barRef = useRef<HTMLDivElement>(null)
  const [barWidth, setBarWidth] = useState<number | null>(null)

  const refresh = useCallback(() => {
    const root = rootRef.current
    const pointer = pointerRef.current
    if (!root || pointer.down || pointer.type === 'touch') {
      setCurrent(null)
      return
    }
    setCurrent(readMessageSelection(root))
  }, [])

  const add = useCallback(
    (selection: MessageSelection | null, via: 'button' | 'shortcut'): boolean => {
      if (!selection || !onAdd) return false
      onAdd(selection.context)
      document.getSelection()?.removeAllRanges()
      setCurrent(null)
      void logFrontendError({
        level: 'info',
        source: 'SelectionContextLayer',
        message: `Selection context requested via ${via}`
      })
      return true
    },
    [onAdd]
  )

  const save = useCallback(
    (selection: MessageSelection | null, via: 'button' | 'shortcut'): boolean => {
      if (!selection || !onSaveNote) return false
      onSaveNote(selection.excerpt)
      document.getSelection()?.removeAllRanges()
      setCurrent(null)
      void logFrontendError({
        level: 'info',
        source: 'SelectionContextLayer',
        message: `Save to Notes requested via ${via}`
      })
      return true
    },
    [onSaveNote]
  )

  useEffect(() => {
    if (!enabled) return
    const root = rootRef.current
    if (!root) return
    let frame = 0
    const schedule = (): void => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(refresh)
    }
    const onPointerDown = (event: PointerEvent): void => {
      // A press on the button itself must not hide it before its click lands.
      if ((event.target as Element | null)?.closest?.('[data-selection-context-add]')) return
      pointerRef.current = { down: true, type: event.pointerType || 'mouse' }
      setCurrent(null)
    }
    const onPointerUp = (event: PointerEvent): void => {
      if (!pointerRef.current.down) return
      pointerRef.current = { down: false, type: event.pointerType || pointerRef.current.type }
      schedule()
    }
    // A drag of the selection takes over the pointer: the browser fires
    // `pointercancel` (and later `dragend`), never `pointerup`. Clear the
    // press without scheduling so the bar stays hidden after the drag, and a
    // later keyboard selection still shows it.
    const onPointerCancel = (): void => {
      if (!pointerRef.current.down) return
      pointerRef.current = { ...pointerRef.current, down: false }
    }
    const onSelectionChange = (): void => {
      if (pointerRef.current.down) return
      refresh()
    }
    const onKeyDown = (event: KeyboardEvent): void => {
      const action = selectionShortcut(event)
      if (!action || isBoundAppShortcut(event)) return
      const rootNow = rootRef.current
      if (!rootNow) return
      const selection = readMessageSelection(rootNow)
      const done = action === 'add' ? add(selection, 'shortcut') : save(selection, 'shortcut')
      if (!done) return
      event.preventDefault()
      event.stopPropagation()
    }
    const onDragStart = (event: DragEvent): void => {
      if (!onSaveNote || !noteDrag || !event.dataTransfer) return
      const selection = readMessageSelection(root)
      if (!selection) return
      const { excerpt } = selection
      startExcerptDrag(event.dataTransfer, {
        ...excerpt,
        chatId: noteDrag.chatId,
        author: excerpt.source ? noteDrag.authorOf(excerpt.source.role) : undefined
      })
      setCurrent(null)
    }
    root.addEventListener('pointerdown', onPointerDown)
    document.addEventListener('pointerup', onPointerUp)
    document.addEventListener('pointercancel', onPointerCancel)
    document.addEventListener('dragend', onPointerCancel)
    document.addEventListener('selectionchange', onSelectionChange)
    document.addEventListener('keydown', onKeyDown)
    root.addEventListener('dragstart', onDragStart)
    root.addEventListener('scroll', schedule, true)
    return () => {
      root.removeEventListener('dragstart', onDragStart)
      cancelAnimationFrame(frame)
      root.removeEventListener('pointerdown', onPointerDown)
      document.removeEventListener('pointerup', onPointerUp)
      document.removeEventListener('pointercancel', onPointerCancel)
      document.removeEventListener('dragend', onPointerCancel)
      document.removeEventListener('selectionchange', onSelectionChange)
      document.removeEventListener('keydown', onKeyDown)
      root.removeEventListener('scroll', schedule, true)
    }
  }, [enabled, refresh, add, save, onSaveNote, noteDrag])

  const density = current ? selectionBarDensity(current.layerWidth) : 'full'
  // Measure the bar as drawn (its labels and density vary) so the clamp keeps
  // all of it inside the list. offsetWidth ignores the pop-in scale.
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new selection or density re-measures the bar
  useLayoutEffect(() => {
    const width = barRef.current?.offsetWidth
    if (width && width !== barWidth) setBarWidth(width)
  }, [current, density, barWidth])

  const pop = iconPop(reduced)
  const placeBelow = current !== null && current.top < BUTTON_HEIGHT + BUTTON_GAP
  const x = current
    ? clampBarCentre(
        current.centre,
        current.layerWidth,
        barWidth ?? (both ? EST_BOTH_BAR_WIDTH : EST_BAR_WIDTH)
      )
    : 0
  return (
    <div ref={rootRef} className={className}>
      {children}
      <AnimatePresence>
        {enabled && current && (
          <motion.div
            key="add-to-context"
            className="pointer-events-none absolute z-30"
            style={{
              left: x,
              x: '-50%',
              top: placeBelow
                ? current.bottom + BUTTON_GAP
                : current.top - BUTTON_HEIGHT - BUTTON_GAP
            }}
            initial={pop.initial}
            animate={pop.animate}
            exit={pop.exit}
            transition={pop.transition}
          >
            <div
              ref={barRef}
              data-selection-context-add=""
              data-density={density}
              className={cn(
                'pointer-events-auto inline-flex h-8 items-stretch overflow-hidden rounded-lg border-[0.5px] border-border',
                'bg-popover text-xs font-medium text-popover-foreground shadow-md'
              )}
            >
              {onAdd && (
                <SelectionAction
                  label="Add to context"
                  shortcut={SHORTCUT_LABEL}
                  icon={
                    <BlockQuote
                      size={14}
                      className="shrink-0 text-muted-foreground"
                      aria-hidden="true"
                    />
                  }
                  density={density}
                  onClick={() => add(current, 'button')}
                />
              )}
              {both && <span aria-hidden="true" className="my-1.5 w-[0.5px] shrink-0 bg-border" />}
              {onSaveNote && (
                <SelectionAction
                  label="Save to Notes"
                  shortcut={SAVE_SHORTCUT_LABEL}
                  icon={
                    <Note size={14} className="shrink-0 text-muted-foreground" aria-hidden="true" />
                  }
                  density={density}
                  onClick={() => save(current, 'button')}
                />
              )}
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  )
}

function SelectionAction({
  label,
  shortcut,
  icon,
  density,
  onClick
}: {
  label: string
  shortcut: string
  icon: React.ReactNode
  density: SelectionBarDensity
  onClick: () => void
}): React.JSX.Element {
  return (
    <button
      type="button"
      aria-label={label}
      title={`${label} (${shortcut})`}
      // Keep the selection: a mousedown on the button would collapse it.
      onMouseDown={(event) => event.preventDefault()}
      onClick={onClick}
      className={cn(
        'relative inline-flex items-center gap-1.5 whitespace-nowrap px-2.5',
        // The 6% foreground hover wash, flattened over the popover: a bare
        // `bg-foreground/[0.06]` replaces the solid fill and lets the
        // selected text show through the floating bar.
        'transition-colors pointer-fine:hover:bg-[color-mix(in_oklab,oklch(var(--popover)),oklch(var(--foreground))_6%)]',
        // The bar clips its children, so the ring is drawn inset.
        FOCUS_RING_OVERLAY_CLASS
      )}
    >
      {icon}
      {density !== 'icons' && <span>{label}</span>}
      {density === 'full' && <Kbd className="px-1 py-px">{shortcut}</Kbd>}
    </button>
  )
}
