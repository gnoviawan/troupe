import { logFrontendError } from '@/lib/log-api'

/**
 * Paint a thread window in its opener's theme from the first frame (#2476).
 *
 * The colour theme and UI zoom are applied by script once the app settings
 * load (`applyColorTheme` writes the root's `dark` class and token custom
 * properties; the zoom is the root's `style.zoom`). A new window would paint
 * the default theme first and switch a moment later: a visible flash. The
 * opener is the same origin and already shows the user's theme, so copy its
 * root class and inline style before React renders. The settings loader then
 * applies the same values, so nothing changes on screen.
 *
 * Returns whether the theme was copied. Without an opener (a reload of the
 * window, or a tab the user opened from the copied URL) nothing is copied and
 * the window keeps its normal boot.
 */
export function adoptOpenerTheme(win: Window = window): boolean {
  let openerRoot: HTMLElement | null = null
  try {
    // A cross-origin or closed opener throws or reads null; both mean "none".
    openerRoot = win.opener && !win.opener.closed ? win.opener.document.documentElement : null
  } catch {
    openerRoot = null
  }
  if (!openerRoot) return false
  try {
    const root = win.document.documentElement
    root.className = openerRoot.className
    root.style.cssText = openerRoot.style.cssText
    return true
  } catch (error) {
    void logFrontendError({
      level: 'warn',
      source: 'thread-window',
      message: `[thread-window] copying the opener theme failed: ${error instanceof Error ? error.message : String(error)}`
    })
    return false
  }
}
