import { logFrontendError } from '../log-api'

/**
 * The launcher hands keyboard focus to the chat it starts (#2967). The
 * launcher's own editor holds focus while it sends, then unmounts after its
 * exit animation, and focus fell back to the page: Tab, the agent's predicted
 * next prompt included, did nothing until the user clicked the field.
 *
 * One request per launch: the launcher names the chat it opens, and that
 * chat's composer takes it once, when it first mounts. Switching tabs and
 * reopening chats never ask for focus.
 */
let pending: string | null = null
/**
 * The launcher composer that held focus when it launched: it may keep focus
 * through its exit animation, which is the hand-off, not the user typing.
 * Any other launcher (another pane's, opened meanwhile) is the user's.
 */
let leaving: Element | null = null

/** The launcher opened `sessionId`'s chat from a prompt. */
export function requestLaunchFocus(sessionId: string): void {
  pending = sessionId
  const active = typeof document === 'undefined' ? null : document.activeElement
  leaving = active?.closest('[data-agent-launcher-composer]') ?? null
}

/** Whether `element` is inside the launcher that started the last launch. */
export function isLeavingLauncher(element: Element | null): boolean {
  return leaving !== null && element !== null && leaving.contains(element)
}

/**
 * Whether `sessionId`'s composer should take focus: `true` once for the chat
 * the last launch opened, then never again.
 */
export function takeLaunchFocus(sessionId: string): boolean {
  if (pending === null || pending !== sessionId) return false
  pending = null
  void logFrontendError({
    level: 'info',
    source: 'composer-launch-focus',
    message: 'The launched chat’s composer takes focus'
  })
  return true
}

/** For tests. */
export function _resetLaunchFocusForTests(): void {
  pending = null
  leaving = null
}
