/** Frames {@link focusComposerWhenReady} waits for the composer to take typing (~1 s). */
const MAX_FRAMES = 60

/** A composer editor (`ChatComposerEditor`) that takes typing. */
export const EDITABLE_COMPOSER = '[data-composer-editor="true"][contenteditable="true"]'

export interface FocusComposerOptions {
  /** Frames to wait for an editable composer (default {@link MAX_FRAMES}, ~1 s). */
  maxFrames?: number
  /** Checked right before focusing; `false` stops trying. */
  canFocus?: () => boolean
  /** Called when no composer took focus: it never turned editable, or `canFocus` said no. */
  onMissed?: (reason: 'timeout' | 'declined') => void
}

/**
 * Put focus in the first composer that `editable` matches (a selector for the
 * `contenteditable="true"` element). A composer that is mounting, or mounted
 * read-only until its agent resolves, gets focus once it turns editable,
 * within about a second (`maxFrames`). Returns a function that stops waiting.
 */
export function focusComposerWhenReady(
  editable: string,
  { maxFrames = MAX_FRAMES, canFocus, onMissed }: FocusComposerOptions = {}
): () => void {
  let frames = 0
  let frame = 0
  const tryFocus = (): void => {
    const editor = document.querySelector<HTMLElement>(editable)
    if (editor) {
      if (canFocus && !canFocus()) {
        onMissed?.('declined')
        return
      }
      editor.focus()
      return
    }
    frames += 1
    if (frames < maxFrames) frame = requestAnimationFrame(tryFocus)
    else onMissed?.('timeout')
  }
  frame = requestAnimationFrame(tryFocus)
  return () => cancelAnimationFrame(frame)
}

/** Inputs that take no typing: a focused one never holds focus against a composer. */
const NON_TEXT_INPUT = [
  'button',
  'checkbox',
  'color',
  'file',
  'hidden',
  'image',
  'radio',
  'range',
  'reset',
  'submit'
]
  .map((type) => `[type="${type}"]`)
  .join(',')
const TEXT_ENTRY = `input:not(${NON_TEXT_INPUT}), textarea, [contenteditable="true"]`

/**
 * Whether the user is typing in a field outside `within`: a text input,
 * textarea or editable element that still shows. A field hidden with the tab
 * the user just left does not count, nor does a checkbox or button.
 */
export function isTypingOutside(within: Element): boolean {
  const active = document.activeElement
  if (!(active instanceof HTMLElement) || within.contains(active)) return false
  if (!active.matches(TEXT_ENTRY)) return false
  return getComputedStyle(active).visibility !== 'hidden'
}
