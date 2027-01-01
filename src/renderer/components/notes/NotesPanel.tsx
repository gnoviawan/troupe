import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import { ListChecks } from '@/components/icons'
import { SidePanelHeader } from '@/components/shell/SidePanelHeader'
import { NeutralCountBadge } from '@/components/ui/count-badge'
import {
  BAND_FOCUS_CLASS,
  INNER_FIELD_FOCUS_CLASS,
  QUIET_ICON_BUTTON_CLASS
} from '@/components/ui/panel-styles'
import { logFrontendError } from '@/lib/log-api'
import { isExcerptDrag, readExcerptDrag } from '@/lib/thread-notes/excerpt-dom'
import { insertChecklistPrefix } from '@/lib/thread-notes/note-markdown'
import { MAX_COMMENT_CHARS, type ThreadNote } from '@/lib/thread-notes/note-model'
import { cn } from '@/lib/utils'
import { useThreadNotes } from '@/stores/conversation-notes'
import { useThreadNotesStore } from '@/stores/thread-notes-store'
import { NoteCard } from './NoteCard'
import { jumpToNote, useActiveNotesChat, useNoteSources } from './note-sources'

const UNDO_MS = 5000

/**
 * The right panel's Notes view: the shown chat's notes, newest on top, with
 * "Add a note…" at the foot. Chat selections can be dropped anywhere on the
 * list, at the gap the insertion line marks.
 */
export function NotesPanel({ projectId }: { projectId: string }): React.JSX.Element {
  const chatId = useActiveNotesChat(projectId)
  const notes = useThreadNotes(chatId)
  const sources = useNoteSources(chatId, notes)
  const listRef = useRef<HTMLElement>(null)
  const [dropIndex, setDropIndex] = useState<number | null>(null)

  // Escape (or a drop elsewhere) ends the drag without a drop here.
  useEffect(() => {
    if (dropIndex === null) return
    const clear = (): void => setDropIndex(null)
    document.addEventListener('dragend', clear)
    document.addEventListener('drop', clear)
    return () => {
      document.removeEventListener('dragend', clear)
      document.removeEventListener('drop', clear)
    }
  }, [dropIndex])

  const indexAt = (clientY: number): number => {
    const cards = listRef.current?.querySelectorAll<HTMLElement>('[data-note-id]') ?? []
    let index = 0
    for (const card of cards) {
      const rect = card.getBoundingClientRect()
      if (clientY > rect.top + rect.height / 2) index++
    }
    // A new note goes into this chat's record, so above those from before an agent switch.
    return Math.min(index, notes.filter((note) => note.chatId === chatId).length)
  }

  const onDragOver = (event: React.DragEvent): void => {
    if (!chatId || !isExcerptDrag(event.dataTransfer)) return
    event.preventDefault()
    event.dataTransfer.dropEffect = 'copy'
    const index = indexAt(event.clientY)
    if (index !== dropIndex) setDropIndex(index)
  }

  const onDragLeave = (event: React.DragEvent): void => {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDropIndex(null)
  }

  const onDrop = (event: React.DragEvent): void => {
    const excerpt = readExcerptDrag(event.dataTransfer)
    const index = dropIndex ?? 0
    setDropIndex(null)
    if (!excerpt || !chatId) return
    event.preventDefault()
    const note = useThreadNotesStore.getState().addExcerptNote(
      {
        chatId: excerpt.chatId,
        excerpt: excerpt.text,
        isCode: excerpt.isCode,
        sourceMessageId: excerpt.source?.messageId,
        sourceRole: excerpt.source?.role,
        sourceAuthor: excerpt.author,
        sourceOffset: excerpt.source?.offset
      },
      excerpt.chatId === chatId ? index : 0
    )
    if (!note) toast.error('Could not save that selection to Notes.')
    void logFrontendError({
      level: 'info',
      source: 'threadNotes',
      message: `Excerpt dropped on the Notes panel (${note ? 'saved' : 'rejected'})`
    })
  }

  const onDelete = useCallback((note: ThreadNote) => {
    const store = useThreadNotesStore.getState()
    const deleted = store.deleteNote(note.chatId, note.id)
    if (!deleted) return
    // Sonner pauses this timer while the window is hidden, hovered or
    // focused, so the 5s to Undo only runs while the toast can be seen.
    toast('Note deleted', {
      duration: UNDO_MS,
      action: { label: 'Undo', onClick: () => useThreadNotesStore.getState().restoreNote(deleted) }
    })
  }, [])

  const onJump = useCallback(
    (note: ThreadNote) => {
      if (chatId) void jumpToNote(note, chatId)
    },
    [chatId]
  )

  const onAdd = (body: string): void => {
    if (!chatId) return
    if (!useThreadNotesStore.getState().addFreeformNote(chatId, body)) {
      toast.error('Could not add that note.')
    }
  }

  return (
    <div className="@container/notes flex h-full min-h-0 flex-col">
      <SidePanelHeader
        title="Notes"
        badge={
          notes.length > 0 ? (
            <NeutralCountBadge
              count={notes.length}
              max={99}
              data-testid="notes-panel-count"
              className="h-4 min-w-4 text-2xs font-medium"
            />
          ) : undefined
        }
      />
      {!chatId ? (
        <p className="px-3 py-4 text-xs leading-4 text-muted-foreground">
          Open a chat to keep notes on it.
        </p>
      ) : (
        <>
          <section
            ref={listRef}
            aria-label="Notes in this chat"
            onDragOver={onDragOver}
            onDragLeave={onDragLeave}
            onDrop={onDrop}
            className="flex min-h-0 flex-1 flex-col gap-2 overflow-y-auto p-2 [scrollbar-gutter:stable]"
          >
            {notes.length === 0 ? (
              <EmptyDropZone active={dropIndex !== null} />
            ) : (
              <ul className="flex flex-col gap-2">
                {notes.map((note, index) => (
                  <li key={note.id} className="relative">
                    {dropIndex === index && <DropLine position="top" />}
                    <NoteCard
                      note={note}
                      chatId={chatId}
                      source={sources.get(note.id) ?? { status: 'none' }}
                      onJump={onJump}
                      onDelete={onDelete}
                    />
                    {dropIndex === notes.length && index === notes.length - 1 && (
                      <DropLine position="bottom" />
                    )}
                  </li>
                ))}
              </ul>
            )}
          </section>
          {/* Keyed by chat: a draft typed for one chat never saves into another. */}
          <NoteQuickAdd key={chatId} chatId={chatId} onAdd={onAdd} />
        </>
      )}
    </div>
  )
}

/** The 2px blue insertion line, centred in the 8px gap beside a card. */
function DropLine({ position }: { position: 'top' | 'bottom' }): React.JSX.Element {
  return (
    <div
      aria-hidden="true"
      className={cn(
        'pointer-events-none absolute inset-x-0 h-0.5 rounded-full bg-primary-fill',
        position === 'top' ? '-top-[5px]' : '-bottom-[5px]'
      )}
    />
  )
}

function EmptyDropZone({ active }: { active: boolean }): React.JSX.Element {
  return (
    <div
      className={cn(
        'flex flex-1 flex-col items-center justify-center gap-1 rounded-lg border border-dashed px-4 py-8 text-center transition-colors duration-150 ease-out',
        active ? 'border-primary-fill bg-primary-fill/[0.04]' : 'border-border'
      )}
    >
      <p className="text-xs font-medium leading-4 text-foreground">Drop a selection here</p>
      <p className="text-xs leading-4 text-muted-foreground">
        or select chat text and click Save to Notes
      </p>
    </div>
  )
}

/** Unsent quick-add text per chat, kept for this window's lifetime. */
const quickAddDrafts = new Map<string, string>()

/** Test-only: forget the unsent quick-add drafts. */
export function _resetQuickAddDraftsForTesting(): void {
  quickAddDrafts.clear()
}

/**
 * "Add a note…" at the foot of the Notes panel. Enter adds the note,
 * Shift+Enter starts a new line, and a blank note is ignored. The checklist
 * button starts a `- [ ] ` item on the caret's line (or the next one). With a
 * `chatId`, the unsent text belongs to that chat: switching chats shows the
 * other chat's draft, and switching back brings this one back.
 */
export function NoteQuickAdd({
  chatId,
  onAdd
}: {
  chatId?: string
  onAdd: (body: string) => void
}): React.JSX.Element {
  const [value, setValueState] = useState(() => (chatId && quickAddDrafts.get(chatId)) || '')
  const setValue = (next: string): void => {
    if (chatId) {
      if (next) quickAddDrafts.set(chatId, next)
      else quickAddDrafts.delete(chatId)
    }
    setValueState(next)
  }
  const ref = useRef<HTMLTextAreaElement>(null)
  const pendingCaret = useRef<number | null>(null)
  // Set by a submit, cleared once the emptied field has rendered: a second
  // Enter that lands before that render (key repeat, a fast double press)
  // still reads the old text, and must not add it again.
  const submittedRef = useRef(false)

  // biome-ignore lint/correctness/useExhaustiveDependencies: the text is the trigger; the effect re-measures the field after it changes
  useLayoutEffect(() => {
    submittedRef.current = false
    const el = ref.current
    if (!el) return
    el.style.height = 'auto'
    el.style.height = `${el.scrollHeight}px`
    if (pendingCaret.current !== null) {
      el.setSelectionRange(pendingCaret.current, pendingCaret.current)
      pendingCaret.current = null
    }
  }, [value])

  const submit = (): void => {
    if (submittedRef.current || !value.trim()) return
    submittedRef.current = true
    const body = value
    setValue('')
    onAdd(body)
  }

  const startChecklist = (): void => {
    const el = ref.current
    const next = insertChecklistPrefix(value, el?.selectionStart ?? value.length)
    pendingCaret.current = next.caret
    setValue(next.value)
    el?.focus()
  }

  return (
    <div className="shrink-0 border-t-[0.5px] border-border p-2">
      <div
        className={cn(
          'flex items-end gap-1 rounded-lg border-[0.5px] border-border bg-card py-1 pr-1 pl-2.5 transition-colors duration-150 ease-out',
          BAND_FOCUS_CLASS,
          'focus-within:ring-1 focus-within:ring-focus-ring'
        )}
      >
        <textarea
          ref={ref}
          value={value}
          rows={1}
          maxLength={MAX_COMMENT_CHARS}
          aria-label="Add a note"
          placeholder="Add a note…"
          onChange={(event) => setValue(event.target.value)}
          onKeyDown={(event) => {
            if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return
            event.preventDefault()
            // A held Enter adds one note, not one per repeat.
            if (event.repeat) return
            submit()
          }}
          className={cn(
            'max-h-40 min-h-6 flex-1 resize-none bg-transparent py-0.5 text-sm leading-5 text-foreground',
            INNER_FIELD_FOCUS_CLASS,
            'placeholder:text-muted-foreground pointer-coarse:text-base'
          )}
        />
        <button
          type="button"
          onMouseDown={(event) => event.preventDefault()}
          onClick={startChecklist}
          className={cn(
            QUIET_ICON_BUTTON_CLASS,
            // 32px on a touch screen, with a 44px target from `::before`.
            'relative size-6 shrink-0 pointer-coarse:size-8',
            'pointer-coarse:before:absolute pointer-coarse:before:-inset-1.5'
          )}
          aria-label="Add a checklist item"
          title="Add a checklist item"
        >
          <ListChecks size={13} aria-hidden="true" />
        </button>
        <span
          aria-hidden="true"
          className="flex h-6 shrink-0 items-center px-1 text-xs text-muted-foreground pointer-coarse:hidden"
        >
          ↵
        </span>
      </div>
    </div>
  )
}
