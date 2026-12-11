import type { Editor } from '@tiptap/core'
import { type Dispatch, type SetStateAction, useCallback, useEffect, useRef, useState } from 'react'
import { docToDisplayText } from '@/lib/composer/doc-to-prompt'
import { draftFromTokens } from '@/lib/composer/draft-from-tokens'
import { logFrontendError } from '@/lib/log-api'
import type { ChatMessage } from '@/stores/acp-store'
import {
  PROMPT_HISTORY_IDLE,
  type PromptHistoryDirection,
  type PromptHistoryState,
  promptHistoryFromMessages,
  stepPromptHistory
} from './composer-history'

interface UseComposerPromptHistoryArgs {
  /** The chat the composer belongs to; a browse ends when it changes. */
  sessionId: string
  messages: readonly ChatMessage[]
  value: string
  setValue: Dispatch<SetStateAction<string>>
  editorRef: React.MutableRefObject<Editor | null>
  scheduleRestoreCaret: (displayOffset: number) => void
  /** Keep the @-mention tracker in step with a recalled prompt. */
  onRecall?: (text: string) => void
  /**
   * A slash or mention menu is open. A browse does not start then (the menu
   * owns the arrows, also with no matching rows), but a running browse keeps
   * them: a recalled `/command` prompt opens the slash menu.
   */
  menuOpen: boolean
  /** Off while the composer cannot take input, and on the phone shell. */
  enabled: boolean
}

interface ComposerPromptHistory {
  /** Run from the composer's `onBeforeEditorKeyDown`; `true` means handled. */
  onHistoryKeyDown: (event: KeyboardEvent) => boolean | undefined
  /** 1-based position while a recalled prompt is shown, else `null`. */
  position: { index: number; total: number } | null
}

interface Browse {
  nav: PromptHistoryState
  /**
   * The prompt list, read from the transcript on the first ArrowUp and kept
   * while browsing: a prompt that lands mid-browse (a queued send) does not
   * shift the position. The next browse reads the transcript again.
   */
  entries: readonly string[]
  /** The composer values that mean "the recalled prompt, unedited". */
  shown: readonly string[]
  /** The chat whose prompts these are. */
  sessionId: string | null
}

const IDLE_BROWSE: Browse = { nav: PROMPT_HISTORY_IDLE, entries: [], shown: [], sessionId: null }

const LOG_SOURCE = 'composer-prompt-history'

/** Boundary and failure logs. Never pass prompt or draft text here. */
function logHistory(level: 'info' | 'warn', message: string): void {
  void logFrontendError({ level, source: LOG_SOURCE, message })
}

/**
 * ArrowUp on the first line of the composer recalls the chat's earlier
 * prompts; ArrowDown on the last line walks back and finally restores the
 * unsent draft. An edit to a recalled prompt ends browsing: the edited text is
 * the new draft. Run it before the slash and mention menu keys: it leaves the
 * arrows to an open menu unless a browse is running.
 *
 * Nothing is computed while the user is not browsing: the transcript is read
 * once, on the ArrowUp that starts a browse, so a streaming turn costs nothing.
 */
export function useComposerPromptHistory({
  sessionId,
  messages,
  value,
  setValue,
  editorRef,
  scheduleRestoreCaret,
  onRecall,
  menuOpen,
  enabled
}: UseComposerPromptHistoryArgs): ComposerPromptHistory {
  // Read on key press only, so a new transcript does not rebuild the handler.
  const messagesRef = useRef(messages)
  messagesRef.current = messages
  const [browse, setBrowse] = useState<Browse>(IDLE_BROWSE)
  // Browsing holds only while the composer still shows the recalled prompt of
  // this chat. A send, an edit or a chat switch ends it.
  const browsing =
    browse.nav.index >= 0 && browse.sessionId === sessionId && browse.shown.includes(value)
  // Forget an ended browse, so undoing the edit or coming back to the chat
  // cannot revive it with its old position and draft.
  const ended = browse.nav.index >= 0 && !browsing
  const endedSessionId = browse.sessionId
  useEffect(() => {
    if (!ended) return
    const reason = endedSessionId === sessionId ? 'composer changed' : 'chat switched'
    logHistory('info', `browse ended (session ${endedSessionId}, ${reason})`)
    setBrowse(IDLE_BROWSE)
  }, [ended, endedSessionId, sessionId])

  const onHistoryKeyDown = useCallback(
    (event: KeyboardEvent): boolean | undefined => {
      if (!enabled) return undefined
      const direction = historyDirection(event)
      if (!direction) return undefined
      const editor = editorRef.current
      if (!editor || editor.isDestroyed || !caretOnEdgeLine(editor, direction)) return undefined
      // Outside a browse, ArrowDown is the editor's and an open menu keeps
      // ArrowUp; skip the transcript read.
      if (!browsing && (direction === 'newer' || menuOpen)) return undefined
      const nav = browsing ? browse.nav : PROMPT_HISTORY_IDLE
      const entries = browsing ? browse.entries : promptHistoryFromMessages(messagesRef.current)
      const step = stepPromptHistory(nav, entries, direction, value)
      if (!step) return undefined
      event.preventDefault()
      if (step.text === null) return true
      const text = step.text
      if (!browsing) {
        logHistory('info', `browse started (session ${sessionId}, ${entries.length} prompts)`)
      } else if (step.state.index < 0) {
        logHistory('info', `browse ended (session ${sessionId}, draft restored)`)
      }
      setBrowse(
        step.state.index >= 0
          ? {
              nav: step.state,
              entries,
              shown: [text, editorDisplayValue(editor, text)],
              sessionId
            }
          : IDLE_BROWSE
      )
      setValue(text)
      onRecall?.(text)
      scheduleRestoreCaret(text.length)
      return true
    },
    [
      enabled,
      editorRef,
      browsing,
      browse,
      menuOpen,
      sessionId,
      value,
      setValue,
      onRecall,
      scheduleRestoreCaret
    ]
  )

  return {
    onHistoryKeyDown,
    position: browsing ? { index: browse.nav.index + 1, total: browse.entries.length } : null
  }
}

function historyDirection(event: KeyboardEvent): PromptHistoryDirection | null {
  if (event.shiftKey || event.altKey || event.metaKey || event.ctrlKey || event.isComposing) {
    return null
  }
  if (event.key === 'ArrowUp') return 'older'
  if (event.key === 'ArrowDown') return 'newer'
  return null
}

/**
 * The caret is collapsed on the composer's first line (ArrowUp) or last line
 * (ArrowDown). Each composer line is one paragraph; inside it, a wrapped line
 * is checked against the rendered layout so ArrowUp still moves the caret up
 * a soft-wrapped prompt.
 */
function caretOnEdgeLine(editor: Editor, direction: PromptHistoryDirection): boolean {
  const { selection, doc } = editor.state
  if (!selection.empty) return false
  const block = selection.$head.index(0)
  if (direction === 'older' ? block !== 0 : block !== doc.childCount - 1) return false
  try {
    return editor.view.endOfTextblock(direction === 'older' ? 'up' : 'down')
  } catch (err) {
    // No layout to measure (a detached or test DOM): the paragraph check holds.
    if (!layoutFallbackLogged) {
      layoutFallbackLogged = true
      logHistory('warn', `caret line check fell back to paragraphs: ${errorText(err)}`)
    }
    return true
  }
}

/** The layout fallback can repeat on every key; log it once per app run. */
let layoutFallbackLogged = false

/**
 * The error's kind only: a ProseMirror message can quote the doc content,
 * which is the user's prompt.
 */
function errorText(err: unknown): string {
  return err instanceof Error ? err.name : typeof err
}

/**
 * The value the editor reports for `text` once it re-reads its doc. Pills
 * carry a padding block, so this can differ from the raw prompt text.
 */
function editorDisplayValue(editor: Editor, text: string): string {
  try {
    return docToDisplayText(editor.schema.nodeFromJSON(draftFromTokens(text)))
  } catch (err) {
    logHistory('warn', `recalled prompt did not parse to an editor doc: ${errorText(err)}`)
    return text
  }
}
