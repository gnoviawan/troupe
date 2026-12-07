import { type RefObject, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'

/*
 * Composer that opens on focus (docked desktop chat). At rest the composer is
 * one line: `+`, the compact mode chip, the editor, the compact model pill, the
 * context ring and send. Focus (or a draft) opens it into two rows: the editor
 * on top, the controls under it. The toolbar is laid out from the bottom of
 * the body, so `+` and send never move; only the editor glides.
 *
 * The body height and the editor's place are set here, not by React: the
 * editor (Tiptap) changes its own height outside a React render, so a Motion
 * `layout` snapshot would always come too late. Changes play as a FLIP with
 * WAAPI from where things are on screen, so a change in the middle of a glide
 * picks up from there instead of restarting.
 */

/** Open, fold and send: 380ms on `--ease-drawer`. */
export const COMPOSER_GLIDE_MS = 380
export const COMPOSER_GLIDE_EASE = 'cubic-bezier(0.32, 0.72, 0, 1)'
/** One more line while typing: 150ms on `--ease-out`. */
export const COMPOSER_GROW_MS = 150
export const COMPOSER_GROW_EASE = 'cubic-bezier(0.23, 1, 0.32, 1)'

/** 14px × 1.625 = 22.75px a line; the editor grows to six lines, then scrolls. */
export const COMPOSER_FOLD_MAX_LINES = 6
export const COMPOSER_FOLD_MAX_HEIGHT = 22.75 * COMPOSER_FOLD_MAX_LINES
export const COMPOSER_FOLD_MIN_HEIGHT = 26

/** Toolbar: 32px controls, 8px from the card's sides and bottom. */
const BAR_INSET = 8
const BAR_H = 32
/** Gap between a toolbar group and the one-line editor. */
const REST_GAP = 6
/** Open: 16px above the editor, 18px left, 14px right, 10px above the toolbar. */
const OPEN_TOP = 16
const OPEN_LEFT = 18
const OPEN_RIGHT = 14
const OPEN_BOTTOM = BAR_INSET + BAR_H + 10

export interface ComposerFoldGeometry {
  /** Body height (editor area + toolbar). */
  bodyH: number
  /** Editor insets inside the body; the editor is anchored to the bottom. */
  left: number
  right: number
  bottom: number
}

/** Where the editor sits and how tall the body is, open or at rest. */
export function composerFoldGeometry(input: {
  expanded: boolean
  /** Rendered editor height (already capped at six lines by its scroller). */
  editorH: number
  leftGroupW: number
  rightGroupW: number
}): ComposerFoldGeometry {
  if (!input.expanded) {
    return {
      bodyH: BAR_INSET * 2 + BAR_H,
      left: BAR_INSET + input.leftGroupW + REST_GAP,
      right: BAR_INSET + input.rightGroupW + REST_GAP,
      bottom: BAR_INSET + (BAR_H - COMPOSER_FOLD_MIN_HEIGHT) / 2
    }
  }
  const editorH = Math.min(
    COMPOSER_FOLD_MAX_HEIGHT,
    Math.max(COMPOSER_FOLD_MIN_HEIGHT, input.editorH)
  )
  return {
    bodyH: OPEN_TOP + editorH + OPEN_BOTTOM,
    left: OPEN_LEFT,
    right: OPEN_RIGHT,
    bottom: OPEN_BOTTOM
  }
}

/** Open while focused or holding a draft; always open when the fold is off. */
export function isComposerExpanded(state: {
  enabled: boolean
  open: boolean
  hasContent: boolean
}): boolean {
  return !state.enabled || state.open || state.hasContent
}

/**
 * Fold when focus has really left: not into the composer, not into one of its
 * menus or dialogs (they render in a portal), and not because the window lost
 * focus (switching apps should not replay the glide). A draft keeps it open.
 */
export function shouldFoldOnFocusLeave(state: {
  hasContent: boolean
  focusInside: boolean
  focusInPopup: boolean
  windowFocused: boolean
}): boolean {
  return !state.hasContent && !state.focusInside && !state.focusInPopup && state.windowFocused
}

const POPUP_SELECTOR =
  '[data-radix-popper-content-wrapper], [role="dialog"], [role="menu"], [role="listbox"]'

type Key = 'body' | 'cell'

interface UseComposerFoldOptions {
  /** Flag on, desktop, docked (not the start screen), wide pane. */
  enabled: boolean
  /**
   * Motion `layout` is moving the composer (the first-send morph): geometry
   * changes are applied without a glide, so the morph's spring carries them
   * and the fold is part of that one motion.
   */
  layoutDriven: boolean
  /** Text or attachments in the composer: a draft keeps it open. */
  hasContent: boolean
  reduced: boolean
  /** A send is in flight: the editor is read-only and has lost focus. */
  sending: boolean
  /** Focus the editor (a press on the body's empty area, or after a send). */
  focusEditor: () => void
}

export interface ComposerFold {
  expanded: boolean
  bodyRef: RefObject<HTMLDivElement>
  cellRef: RefObject<HTMLDivElement>
  leftRef: RefObject<HTMLDivElement>
  rightRef: RefObject<HTMLDivElement>
  bodyProps: {
    onFocus: (event: React.FocusEvent<HTMLDivElement>) => void
    onBlur: () => void
    onMouseDown: (event: React.MouseEvent<HTMLDivElement>) => void
  }
  /** After a send: fold back to one line; focus stays in the editor. */
  foldAfterSend: () => void
  /**
   * Run `focus` (an editor focus) without opening the composer: a menu that
   * hands focus back to the editor on close leaves a one-line composer as it was.
   */
  focusQuietly: (focus: () => void) => void
}

export function useComposerFold({
  enabled,
  layoutDriven,
  hasContent,
  reduced,
  sending,
  focusEditor
}: UseComposerFoldOptions): ComposerFold {
  const [open, setOpen] = useState(false)
  // A draft opens it and keeps it open after the draft is cleared by hand;
  // only a send or focus leaving folds it.
  if (hasContent && !open) setOpen(true)
  const expanded = isComposerExpanded({ enabled, open, hasContent })

  const bodyRef = useRef<HTMLDivElement>(null)
  const cellRef = useRef<HTMLDivElement>(null)
  const leftRef = useRef<HTMLDivElement>(null)
  const rightRef = useRef<HTMLDivElement>(null)
  const appliedRef = useRef<ComposerFoldGeometry | null>(null)
  const animsRef = useRef<Partial<Record<Key, Animation>>>({})
  const expandedRef = useRef(expanded)
  expandedRef.current = expanded
  const reducedRef = useRef(reduced)
  reducedRef.current = reduced
  const layoutDrivenRef = useRef(layoutDriven)
  layoutDrivenRef.current = layoutDriven
  const hasContentRef = useRef(hasContent)
  hasContentRef.current = hasContent
  const blurTimerRef = useRef<number | null>(null)
  const refocusRef = useRef(false)
  const quietFocusRef = useRef(false)
  const quietTimerRef = useRef<number | null>(null)

  const measure = useCallback((): ComposerFoldGeometry | null => {
    const cell = cellRef.current
    if (!cell) return null
    return composerFoldGeometry({
      expanded: expandedRef.current,
      editorH: cell.offsetHeight,
      leftGroupW: leftRef.current?.offsetWidth ?? 0,
      rightGroupW: rightRef.current?.offsetWidth ?? 0
    })
  }, [])

  const play = useCallback(
    (key: Key, el: HTMLElement, frames: Keyframe[], duration: number, easing: string) => {
      animsRef.current[key]?.cancel()
      animsRef.current[key] = undefined
      if (reducedRef.current || layoutDrivenRef.current || typeof el.animate !== 'function') return
      animsRef.current[key] = el.animate(frames, { duration, easing })
    },
    []
  )

  const apply = useCallback((g: ComposerFoldGeometry) => {
    const body = bodyRef.current
    const cell = cellRef.current
    if (!body || !cell) return
    body.style.height = `${g.bodyH}px`
    cell.style.left = `${g.left}px`
    cell.style.right = `${g.right}px`
    cell.style.bottom = `${g.bottom}px`
    appliedRef.current = g
  }, [])

  /** FLIP from `from` (what is on screen) to `to`. */
  const glide = useCallback(
    (from: ComposerFoldGeometry, to: ComposerFoldGeometry, duration: number, easing: string) => {
      const body = bodyRef.current
      const cell = cellRef.current
      if (!body || !cell) return
      apply(to)
      if (Math.abs(from.bodyH - to.bodyH) > 0.5) {
        play(
          'body',
          body,
          [{ height: `${from.bodyH}px` }, { height: `${to.bodyH}px` }],
          duration,
          easing
        )
      }
      const dx = from.left - to.left
      const dy = to.bottom - from.bottom
      if (Math.abs(dx) > 0.5 || Math.abs(dy) > 0.5) {
        play(
          'cell',
          cell,
          [{ transform: `translate(${dx}px, ${dy}px)` }, { transform: 'none' }],
          duration,
          easing
        )
      }
    },
    [apply, play]
  )

  /** Where the body and editor are on screen now, mid-animation included. */
  const onScreen = useCallback((): ComposerFoldGeometry | null => {
    const body = bodyRef.current
    const cell = cellRef.current
    if (!body || !cell) return null
    const b = body.getBoundingClientRect()
    const c = cell.getBoundingClientRect()
    return {
      bodyH: b.height,
      left: c.left - b.left,
      right: b.right - c.right,
      bottom: b.bottom - c.bottom
    }
  }, [])

  const wasEnabledRef = useRef(false)
  // biome-ignore lint/correctness/useExhaustiveDependencies: `expanded` is the trigger; the geometry is read from the DOM.
  useLayoutEffect(() => {
    const body = bodyRef.current
    const cell = cellRef.current
    if (!enabled) {
      wasEnabledRef.current = false
      appliedRef.current = null
      for (const key of ['body', 'cell'] as const) animsRef.current[key]?.cancel()
      animsRef.current = {}
      if (body) body.style.removeProperty('height')
      if (cell) for (const p of ['left', 'right', 'bottom']) cell.style.removeProperty(p)
      return
    }
    const to = measure()
    if (!to) return
    if (!wasEnabledRef.current) {
      // Turning on (the first send's morph, or a pane widening past 400px):
      // place it at once. During the morph its spring moves the composer
      // from the start screen straight to this geometry, in one motion.
      wasEnabledRef.current = true
      apply(to)
      return
    }
    const from = onScreen()
    if (from) glide(from, to, COMPOSER_GLIDE_MS, COMPOSER_GLIDE_EASE)
    else apply(to)
  }, [enabled, expanded])

  // A new line, or a group that changed width (mode switch, pending spinner).
  useEffect(() => {
    if (!enabled || typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(() => {
      const prev = appliedRef.current
      const next = measure()
      if (!prev || !next) return
      const body = bodyRef.current
      if (body && Math.abs(prev.bodyH - next.bodyH) > 0.5) {
        const fromH = body.getBoundingClientRect().height
        apply(next)
        play(
          'body',
          body,
          [{ height: `${fromH}px` }, { height: `${next.bodyH}px` }],
          COMPOSER_GROW_MS,
          COMPOSER_GROW_EASE
        )
      } else if (
        prev.left !== next.left ||
        prev.right !== next.right ||
        prev.bottom !== next.bottom
      ) {
        apply(next)
      }
    })
    for (const el of [cellRef.current, leftRef.current, rightRef.current]) {
      if (el) observer.observe(el)
    }
    return () => observer.disconnect()
  }, [enabled, measure, apply, play])

  useEffect(
    () => () => {
      if (blurTimerRef.current !== null) window.clearTimeout(blurTimerRef.current)
      if (quietTimerRef.current !== null) window.clearTimeout(quietTimerRef.current)
      for (const key of ['body', 'cell'] as const) animsRef.current[key]?.cancel()
    },
    []
  )

  // Focus can leave without a focusout to catch it: the editor turns read-only
  // or remounts, or the composer opened while the fold was off (a narrow pane).
  // An empty composer that is open with no focus inside folds on the next
  // press outside it.
  useEffect(() => {
    if (!enabled || !open || hasContent) return
    const onPointerDown = (event: PointerEvent) => {
      const composer = bodyRef.current?.closest('[data-chat-composer]')
      const target = event.target
      if (!composer || !(target instanceof Node) || composer.contains(target)) return
      if (target instanceof Element && target.closest(POPUP_SELECTOR)) return
      // Focus inside (the blur path folds it) or in one of its menus.
      const active = document.activeElement
      if (composer.contains(active) || active?.closest(POPUP_SELECTOR)) return
      setOpen(false)
    }
    document.addEventListener('pointerdown', onPointerDown, true)
    return () => document.removeEventListener('pointerdown', onPointerDown, true)
  }, [enabled, open, hasContent])

  const focusQuietly = useCallback((focus: () => void) => {
    // Tiptap focuses on the next frame; the flag is spent by that focus event
    // and cleared anyway if focus never comes.
    quietFocusRef.current = true
    focus()
    if (quietTimerRef.current !== null) window.clearTimeout(quietTimerRef.current)
    quietTimerRef.current = window.setTimeout(() => {
      quietTimerRef.current = null
      quietFocusRef.current = false
    }, 250)
  }, [])

  // A send makes the editor read-only, which drops its focus. Give it back
  // once the send is done (unless focus went somewhere else meanwhile)
  // without opening the composer: it stays on one line until the next key.
  useEffect(() => {
    if (sending || !refocusRef.current) return
    refocusRef.current = false
    const active = document.activeElement
    if (!enabled || (active && active !== document.body)) return
    focusQuietly(focusEditor)
  }, [sending, enabled, focusEditor, focusQuietly])

  const onFocus = useCallback((event: React.FocusEvent<HTMLDivElement>) => {
    if (blurTimerRef.current !== null) {
      window.clearTimeout(blurTimerRef.current)
      blurTimerRef.current = null
    }
    if (quietFocusRef.current) {
      quietFocusRef.current = false
      return
    }
    // Only the editor opens it: the controls work from the one-line row.
    if (cellRef.current?.contains(event.target as Node)) setOpen(true)
  }, [])

  const onBlur = useCallback(() => {
    if (blurTimerRef.current !== null) window.clearTimeout(blurTimerRef.current)
    // Read where focus landed once it has moved.
    blurTimerRef.current = window.setTimeout(() => {
      blurTimerRef.current = null
      const active = document.activeElement
      const fold = shouldFoldOnFocusLeave({
        hasContent: hasContentRef.current,
        focusInside: Boolean(
          active && bodyRef.current?.closest('[data-chat-composer]')?.contains(active)
        ),
        focusInPopup: Boolean(active instanceof Element && active.closest(POPUP_SELECTOR)),
        windowFocused: document.hasFocus()
      })
      if (fold) setOpen(false)
    }, 0)
  }, [])

  const onMouseDown = useCallback(
    (event: React.MouseEvent<HTMLDivElement>) => {
      if (!enabled) return
      const target = event.target as HTMLElement
      // A press in the editor opens it, even when the editor already has focus.
      if (cellRef.current?.contains(target)) {
        setOpen(true)
        return
      }
      // The body's empty area (around the toolbar groups) focuses the editor.
      if (target !== event.currentTarget && !target.hasAttribute('data-composer-toolbar')) return
      event.preventDefault()
      setOpen(true)
      focusEditor()
    },
    [enabled, focusEditor]
  )

  const foldAfterSend = useCallback(() => {
    setOpen(false)
    refocusRef.current = true
  }, [])

  return {
    expanded,
    bodyRef,
    cellRef,
    leftRef,
    rightRef,
    bodyProps: { onFocus, onBlur, onMouseDown },
    foldAfterSend,
    focusQuietly
  }
}
