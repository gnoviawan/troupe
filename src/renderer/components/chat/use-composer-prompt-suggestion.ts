import { useCallback, useEffect, useRef } from 'react'
import { logFrontendError } from '@/lib/log-api'
import {
  offeredPromptSuggestion,
  type PromptSuggestionSession,
  usePromptSuggestionStore
} from '@/stores/prompt-suggestion-store'

interface UseComposerPromptSuggestionArgs {
  /** The chat the composer belongs to. */
  session: PromptSuggestionSession & { id: string }
  /** A prompt turn runs: nothing is offered then. */
  busy: boolean
  /** The composer holds no text and no attachment. */
  empty: boolean
  /** A slash or mention menu is open: it keeps Tab. */
  menuOpen: boolean
  /** A recalled history prompt is shown. */
  browsingHistory: boolean
  /** Off while the composer cannot take input. */
  enabled: boolean
  /** The chat is on screen (its tab is the pane's active one). */
  visible: boolean
  /** Put `text` in the composer, caret at the end. Never sends. */
  fill: (text: string) => void
}

interface ComposerPromptSuggestion {
  /** The predicted prompt the empty composer offers, or `null`. */
  suggestion: string | null
  /** Run from the composer's `onBeforeEditorKeyDown`; `true` means handled. */
  onSuggestionKeyDown: (event: KeyboardEvent) => boolean | undefined
  /** Fill the composer with the suggestion (Tab, or a tap on the phone). */
  accept: () => void
}

const LOG_SOURCE = 'composer-prompt-suggestion'

/** Boundary logs. Never pass suggestion or draft text here. */
function logSuggestion(message: string): void {
  void logFrontendError({ level: 'info', source: LOG_SOURCE, message })
}

/**
 * The agent's predicted next prompt in an empty composer (ACP prompt
 * suggestions). Tab fills the composer with it and sends nothing; Escape or
 * typing dismisses it. Run its key handler after the history and slash or
 * mention handlers, so an open menu and a history browse keep their keys.
 */
export function useComposerPromptSuggestion({
  session,
  busy,
  empty,
  menuOpen,
  browsingHistory,
  enabled,
  visible,
  fill
}: UseComposerPromptSuggestionArgs): ComposerPromptSuggestion {
  const hold = usePromptSuggestionStore((s) => s.held[session.id])
  const dismiss = usePromptSuggestionStore((s) => s.dismiss)
  const offered = enabled && !busy ? offeredPromptSuggestion(hold, session) : null
  const suggestion = offered && empty && !browsingHistory ? offered : null

  // Typing drops the suggestion: it predicted the next prompt, not this one.
  // Only text typed into an empty composer counts: a draft already there
  // keeps the suggestion for when it is cleared, and a recalled history
  // prompt is not typing.
  const previous = useRef<{ sessionId: string; empty: boolean } | null>(null)
  useEffect(() => {
    const before = previous.current
    previous.current = { sessionId: session.id, empty }
    if (!offered || browsingHistory || empty) return
    if (before?.sessionId !== session.id || !before.empty) return
    logSuggestion('dismissed by typing')
    dismiss(session.id)
  }, [offered, empty, browsingHistory, session.id, dismiss])

  // Leaving the chat drops the suggestion it offered: another tab took its
  // place, the composer switched chats, or it unmounted. Coming back does not
  // offer a prediction the user already walked away from. A suggestion that
  // arrives while the chat is out of sight waits: it has not been seen yet.
  const seenIn = useRef<string | null>(null)
  useEffect(() => {
    if (suggestion && visible) seenIn.current = session.id
  }, [suggestion, visible, session.id])
  useEffect(() => {
    if (visible) return
    const seen = seenIn.current
    if (!seen) return
    seenIn.current = null
    logSuggestion('dropped: its chat was left')
    dismiss(seen)
  }, [visible, dismiss])
  useEffect(() => {
    const id = session.id
    return () => {
      if (seenIn.current !== id) return
      seenIn.current = null
      logSuggestion('dropped: its chat was left')
      dismiss(id)
    }
  }, [session.id, dismiss])

  const accept = useCallback(() => {
    if (!suggestion) return
    logSuggestion('accepted')
    dismiss(session.id)
    fill(suggestion)
  }, [suggestion, session.id, dismiss, fill])

  const onSuggestionKeyDown = useCallback(
    (event: KeyboardEvent): boolean | undefined => {
      if (!suggestion || menuOpen || event.isComposing) return undefined
      if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return undefined
      if (event.key === 'Tab') {
        event.preventDefault()
        accept()
        return true
      }
      if (event.key === 'Escape') {
        event.preventDefault()
        logSuggestion('dismissed')
        dismiss(session.id)
        return true
      }
      return undefined
    },
    [suggestion, menuOpen, accept, dismiss, session.id]
  )

  return { suggestion, onSuggestionKeyDown, accept }
}
