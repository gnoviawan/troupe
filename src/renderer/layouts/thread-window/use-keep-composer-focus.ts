import { useEffect } from 'react'

/** The composer's typing surface (`ChatComposerEditor`). */
const COMPOSER_EDITOR = '[data-composer-editor="true"]'
const EDITABLE_COMPOSER = `${COMPOSER_EDITOR}[contenteditable="true"]`
/** Frames to wait for the remounted composer to turn editable (~0.5 s). */
const MAX_FRAMES = 30

/** Focus `el` with the caret after its last character (the draft's end). */
function focusAtEnd(el: HTMLElement): void {
  el.focus({ preventScroll: true })
  const selection = window.getSelection()
  if (!selection) return
  const range = document.createRange()
  range.selectNodeContents(el)
  range.collapse(false)
  selection.removeAllRanges()
  selection.addRange(range)
}

/** True when the user has focused a control. Body and the document are not one. */
function userHoldsFocus(): boolean {
  const active = document.activeElement
  return (
    active instanceof Element && active !== document.body && active !== document.documentElement
  )
}

function focusComposerAtEnd(): void {
  let frames = 0
  const attempt = (): void => {
    // The user may focus another control while this waits for an editable composer.
    if (userHoldsFocus()) return
    const editor = document.querySelector<HTMLElement>(EDITABLE_COMPOSER)
    if (editor) {
      focusAtEnd(editor)
      return
    }
    frames += 1
    if (frames < MAX_FRAMES) requestAnimationFrame(attempt)
  }
  attempt()
}

/**
 * Keep typing focus in the composer while a thread window is resized (#2476).
 *
 * Crossing the mobile breakpoint (767 / 768 px, `useMobileWebShell`) swaps
 * the chat panel between its desktop and phone layouts, which remounts the
 * composer: the draft is kept, but focus falls to the body and the user has
 * to click back in. A thread window is resized far more than the main
 * window, so when the composer had focus as the resize began and its editor
 * left the page, focus goes to the new editor, caret at the end.
 */
export function useKeepComposerFocusAcrossLayouts(): void {
  useEffect(() => {
    let focused: HTMLElement | null = null
    let frame = 0
    const check = (): void => {
      frame = 0
      if (!focused) return
      if (focused.isConnected) {
        // Still the same editor: nothing was remounted, unless the user moved on.
        if (!focused.contains(document.activeElement)) focused = null
        return
      }
      focused = null
      const active = document.activeElement
      if (active && active !== document.body) return
      focusComposerAtEnd()
    }
    const onResize = (): void => {
      const active = document.activeElement
      const editor = active instanceof Element ? active.closest<HTMLElement>(COMPOSER_EDITOR) : null
      if (editor) focused = editor
      if (!focused || frame) return
      // The layout switch renders within a frame of the resize; check after it.
      frame = requestAnimationFrame(() => {
        frame = requestAnimationFrame(check)
      })
    }
    window.addEventListener('resize', onResize)
    return () => {
      window.removeEventListener('resize', onResize)
      if (frame) cancelAnimationFrame(frame)
    }
  }, [])
}
