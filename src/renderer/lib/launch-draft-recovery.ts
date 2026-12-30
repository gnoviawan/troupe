/**
 * Hands a recovered launch prompt (a cross-computer launch that could not
 * start) to a launcher composer that is already mounted. A composer mounted
 * later picks the prompt up from its persisted launch draft instead.
 */

export const LAUNCH_DRAFT_RECOVERED_EVENT = 'termul:launch-draft-recovered'

export interface RecoveredLaunchDraft {
  projectId: string
  /** The pane whose launcher should show the prompt. */
  paneId: string
  text: string
}

export function announceRecoveredLaunchDraft(draft: RecoveredLaunchDraft): void {
  if (typeof window === 'undefined') return
  window.dispatchEvent(new CustomEvent(LAUNCH_DRAFT_RECOVERED_EVENT, { detail: draft }))
}

/** Subscribe to recovered prompts; returns the unsubscribe function. */
export function onRecoveredLaunchDraft(
  listener: (draft: RecoveredLaunchDraft) => void
): () => void {
  if (typeof window === 'undefined') return () => {}
  const handler = (event: Event): void => {
    const detail = (event as CustomEvent<RecoveredLaunchDraft>).detail
    if (detail && typeof detail.text === 'string') listener(detail)
  }
  window.addEventListener(LAUNCH_DRAFT_RECOVERED_EVENT, handler)
  return () => window.removeEventListener(LAUNCH_DRAFT_RECOVERED_EVENT, handler)
}

/** The composer text after a recovered prompt lands: never drops what is typed. */
export function mergeRecoveredPrompt(current: string, recovered: string): string {
  if (!current.trim() || current === recovered) return recovered
  if (current.includes(recovered)) return current
  return `${current}\n\n${recovered}`
}
