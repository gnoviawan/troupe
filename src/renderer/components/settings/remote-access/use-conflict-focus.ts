import { useCallback } from 'react'
import { logFrontendError } from '@/lib/log-api'

/** How long the neutral ring stays on the control a "Change" link points at. */
export const CONFLICT_PULSE_MS = 1_500

/** The neutral ring the target gets (spec section 4): no colour, no left bar. */
export const CONFLICT_PULSE_CLASSES = ['ring-2', 'ring-inset', 'ring-foreground/[0.12]'] as const

const FOCUSABLE =
  'input:not([disabled]), button:not([disabled]), [role="switch"]:not([disabled]), [role="combobox"]:not([disabled]), [tabindex]:not([tabindex="-1"])'

/**
 * Bring the control that causes a conflict into view (#2840 spec section 4):
 * scroll its row to the middle, focus its first enabled control, and give the
 * row a 1.5 s neutral ring. Both controls live on the Remote access page, so a
 * "Change" link is a scroll, never a page jump. A missing target is logged and
 * ignored: no notice may point at a control that isn't there.
 */
export function focusConflictTarget(anchorId: string, doc: Document = document): boolean {
  const target = doc.getElementById(anchorId)
  if (!target) {
    void logFrontendError({
      level: 'warn',
      source: 'RemoteAccess.conflictFocus',
      message: `conflict target ${anchorId} is not on the page`
    })
    return false
  }
  target.scrollIntoView?.({ block: 'center', behavior: 'smooth' })
  const control = target.matches(FOCUSABLE) ? target : target.querySelector<HTMLElement>(FOCUSABLE)
  ;(control ?? target).focus?.({ preventScroll: true })
  target.classList.add(...CONFLICT_PULSE_CLASSES)
  window.setTimeout(() => target.classList.remove(...CONFLICT_PULSE_CLASSES), CONFLICT_PULSE_MS)
  return true
}

/** {@link focusConflictTarget} as a stable callback for "Change" links. */
export function useConflictFocus(): (anchorId: string) => void {
  return useCallback((anchorId: string) => {
    focusConflictTarget(anchorId)
  }, [])
}
