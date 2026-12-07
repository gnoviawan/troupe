import { useState } from 'react'

/**
 * Text a compact composer control shows only while the composer is open: it
 * fades in (60ms delay, then 150ms `--ease-out`, `animate-label-in`) when the
 * control leaves `compact`, so it appears after the placeholder has risen out
 * of the toolbar row. Nothing animates on mount or where `compact` never
 * changes (the launcher, settings). Reduced motion: no fade.
 */
export function useLabelReveal(compact: boolean): {
  className: string | undefined
  onAnimationEnd: () => void
} {
  const [wasCompact, setWasCompact] = useState(compact)
  const [revealing, setRevealing] = useState(false)
  if (wasCompact !== compact) {
    setWasCompact(compact)
    setRevealing(!compact)
  }
  return {
    className: revealing ? 'animate-label-in motion-reduce:animate-none' : undefined,
    onAnimationEnd: () => setRevealing(false)
  }
}
