import { type Editor, mergeAttributes, Node } from '@tiptap/core'
import { NodeViewWrapper, type ReactNodeViewProps, ReactNodeViewRenderer } from '@tiptap/react'
import { type MutableRefObject, useEffect } from 'react'
import { toast } from 'sonner'
import { X } from '@/components/icons'
import { FOCUS_RING_CLASS } from '@/components/ui/panel-styles'
import { NOTE_PILL_NODE } from '@/lib/composer/doc-to-prompt'
import { noteLabelText, noteToken } from '@/lib/composer/note-tokens'
import { logFrontendError } from '@/lib/log-api'
import { noteTitle } from '@/lib/thread-notes/note-model'
import { cn } from '@/lib/utils'
import { findThreadNote, useThreadNotesStore } from '@/stores/thread-notes-store'
import { NoteChip, useNoteColor } from '../NoteChip'
import { insertPillAtCaret } from './insert-pill'

export const NotePill = Node.create({
  name: NOTE_PILL_NODE,
  group: 'inline',
  inline: true,
  atom: true,
  selectable: true,
  draggable: false,
  addAttributes() {
    return {
      label: { default: '' },
      noteId: { default: '' }
    }
  },
  parseHTML() {
    return []
  },
  renderHTML({ node, HTMLAttributes }) {
    return [
      'span',
      mergeAttributes(HTMLAttributes, {
        'data-note-pill': '',
        'data-note-id': node.attrs.noteId
      })
    ]
  },
  renderText({ node }) {
    return noteToken({
      label: String(node.attrs.label ?? ''),
      noteId: String(node.attrs.noteId ?? '')
    })
  },
  addNodeView() {
    return ReactNodeViewRenderer(NotePillNodeView)
  }
})

function NotePillNodeView({ node, selected, deleteNode }: ReactNodeViewProps): React.JSX.Element {
  const noteId = String(node.attrs.noteId ?? '')
  const label = String(node.attrs.label ?? '')
  // The pill follows the live note: its hue, and a struck label once deleted.
  const color = useNoteColor(noteId)
  return (
    <NodeViewWrapper
      as="span"
      className={cn(
        'group/note-pill inline-flex align-baseline leading-none',
        selected && 'rounded-md ring-2 ring-primary/40'
      )}
      data-note-pill="true"
      data-note-id={noteId}
    >
      <NoteChip label={label} color={color ?? 'neutral'} missing={color === null}>
        <button
          type="button"
          aria-label={`Remove note ${label}`}
          title="Remove"
          contentEditable={false}
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => deleteNode()}
          className={cn(
            // Fine pointers only: on touch, Backspace removes the pill and a
            // 14px target would be a miss.
            '-mr-0.5 hidden size-3.5 shrink-0 items-center justify-center rounded-sm text-muted-foreground pointer-fine:inline-flex',
            'opacity-0 transition-opacity duration-150 ease-out hover:text-foreground',
            'group-hover/note-pill:opacity-100 focus-visible:opacity-100',
            FOCUS_RING_CLASS
          )}
        >
          <X size={10} aria-hidden="true" />
        </button>
      </NoteChip>
    </NodeViewWrapper>
  )
}

const LOG_SOURCE = 'note-mention-insert'
/** Tries before a mention gives up on an editor that is not ready (about 1s). */
export const NOTE_MENTION_ATTEMPTS = 10
const RETRY_MS = 100

type MentionRequest = { chatId: string; noteId: string; nonce: number }

/**
 * One attempt at the Notes panel's mention request. Inserts the pill and
 * settles the request when the editor is ready; drops a request for a deleted
 * note. Returns `'retry'` while the editor is not mounted or editable and
 * attempts remain; on the last one it settles the request (with a toast) so
 * it never stays pending.
 */
export function attemptNoteMention(
  editor: Editor | null,
  request: MentionRequest,
  attempt: number
): 'done' | 'retry' | 'stale' {
  const store = useThreadNotesStore.getState()
  if (store.mentionRequest?.nonce !== request.nonce) return 'stale'
  const note = findThreadNote(request.noteId)
  if (!note) {
    store.settleRequest('mention', request.nonce)
    return 'done'
  }
  if (!editor || editor.isDestroyed || !editor.isEditable) {
    if (attempt + 1 < NOTE_MENTION_ATTEMPTS) return 'retry'
    store.settleRequest('mention', request.nonce)
    toast.error('Could not mention that note. Try again.')
    void logFrontendError({
      level: 'warn',
      source: LOG_SOURCE,
      message: 'Could not mention a note: the composer editor is unavailable'
    })
    return 'done'
  }
  try {
    insertPillAtCaret(editor, NOTE_PILL_NODE, {
      label: noteLabelText(noteTitle(note)),
      noteId: note.id
    })
  } catch (err) {
    toast.error('Could not mention that note. Try again.')
    void logFrontendError({
      level: 'warn',
      source: LOG_SOURCE,
      message: `Could not mention a note: ${err instanceof Error ? err.name : 'unknown error'}`
    })
  }
  store.settleRequest('mention', request.nonce)
  return 'done'
}

/**
 * Insert a note pill at this chat's composer caret when the Notes panel asks
 * (the card's `@` action). A request that arrives while the composer is
 * disabled waits until it is enabled; one for a deleted note is dropped. An
 * editor that is not ready yet gets a few retries, then the request settles
 * either way.
 */
export function useNoteMentionInsert(
  editorRef: MutableRefObject<Editor | null>,
  sessionId: string,
  disabled: boolean
): void {
  const request = useThreadNotesStore((s) =>
    s.mentionRequest?.chatId === sessionId ? s.mentionRequest : null
  )
  useEffect(() => {
    if (!request || disabled) return
    let cancelled = false
    let timer = 0
    const run = (attempt: number): void => {
      if (cancelled) return
      if (attemptNoteMention(editorRef.current, request, attempt) === 'retry') {
        timer = window.setTimeout(() => run(attempt + 1), RETRY_MS)
      }
    }
    queueMicrotask(() => run(0))
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
  }, [request, disabled, editorRef])
}
