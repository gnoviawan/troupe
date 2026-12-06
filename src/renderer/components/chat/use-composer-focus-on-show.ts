import { useEffect, useRef } from 'react'
import { EDITABLE_COMPOSER, focusComposerWhenReady, isTypingOutside } from '@/lib/focus-composer'
import { logFrontendError } from '@/lib/log-api'

/**
 * Frames to wait for the composer (~10 s): opening a stopped chat restores its
 * session first, and its composer stays read-only well past a second.
 */
const RESTORE_WAIT_FRAMES = 600

interface ComposerFocusOnShow {
  sessionId: string
  /** The chat is its pane's visible tab (or the quick chat view). */
  visible: boolean
  /** Its pane is the active pane when it shows. */
  activePane: boolean
  /** Off on the mobile shell: focus would open the on-screen keyboard. */
  enabled: boolean
}

/**
 * Put focus in a chat's composer when the chat shows (a switch to its tab,
 * a project switch, a reload), so the user can type at once. Like a terminal
 * tab, it takes focus only in the active pane and never from a field the user
 * is typing in. Only the tab turning visible counts: making a visible chat's
 * pane active (a click in its transcript) leaves focus where the click put it.
 * The composer is found by the panel's `data-chat-session`, so a chat still
 * restoring, or read-only until its agent resolves, gets focus once it can
 * take typing. A key or a pointer press while it waits stops the wait, so a
 * late composer never takes focus from what the user just did. A pending
 * agent question renders no composer, so it keeps focus.
 *
 * A launch placeholder that becomes its session keeps the panel mounted and
 * renames its `data-chat-session`: an unfinished wait starts again under the
 * new name. That rename is not a new show, so a wait the user cancelled, or
 * one that already focused the composer, stays settled until the chat shows
 * again.
 */
export function useComposerFocusOnShow({
  sessionId,
  visible,
  activePane,
  enabled
}: ComposerFocusOnShow): void {
  const activePaneRef = useRef(activePane)
  activePaneRef.current = activePane
  /** Whether the chat showed at the last run, so a run on a rename alone is told apart. */
  const shownRef = useRef(false)
  /** The current show's wait ended: the user pressed a key or a pointer, or focus landed. */
  const settledRef = useRef(false)

  useEffect(() => {
    const shown = enabled && visible
    const newShow = shown && !shownRef.current
    shownRef.current = shown
    // Every new show starts unsettled, one in an inactive pane too.
    if (newShow) settledRef.current = false
    if (!shown || !activePaneRef.current) return
    if (!newShow && settledRef.current) return
    const id = sessionId
    const panel = `[data-chat-session="${id}"]`
    const stop = (): void => {
      cancel()
      window.removeEventListener('keydown', onInput, true)
      window.removeEventListener('pointerdown', onInput, true)
    }
    const onInput = (): void => {
      settledRef.current = true
      stop()
    }
    const cancel = focusComposerWhenReady(`${panel} ${EDITABLE_COMPOSER}`, {
      maxFrames: RESTORE_WAIT_FRAMES,
      canFocus: () => {
        const root = document.querySelector(panel)
        // The pane can stop being active while a restoring chat waits.
        const ok = root !== null && activePaneRef.current && !isTypingOutside(root)
        if (ok) settledRef.current = true
        return ok
      },
      onMissed: (reason) => {
        void logFrontendError({
          level: 'info',
          source: 'useComposerFocusOnShow',
          message:
            reason === 'declined'
              ? `Chat ${id} showed while the user was typing elsewhere or its pane went inactive; focus left there`
              : `Chat ${id} showed with no editable composer; focus left where it was`
        })
      }
    })
    window.addEventListener('keydown', onInput, true)
    window.addEventListener('pointerdown', onInput, true)
    return stop
  }, [sessionId, visible, enabled])
}
