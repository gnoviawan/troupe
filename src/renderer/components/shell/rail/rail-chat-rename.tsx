import { useCallback, useEffect, useRef, useState } from 'react'
import { FIELD_FOCUS_CLASS } from '@/components/ui/panel-styles'
import { renameChat } from '@/lib/chat-rename'
import { cn } from '@/lib/utils'
import { logRailEvent } from '../shell-log'

/** The attribute a Rail chat row carries, so a closed rename field can focus it again. */
export const RAIL_CHAT_ROW_ATTR = 'data-rail-chat-row'

/** The inline rename state of one Rail chat list (project chats or quick chats). */
export interface RailChatRename {
  /** The chat whose row shows the rename field, or null. */
  editingId: string | null
  draft: string
  onDraft: (value: string) => void
  /** Opens the field on a chat, holding the title its row shows. */
  onStart: (entry: { id: string; title: string }) => void
  /** Stores the draft (a blank or unchanged title does nothing) and closes the field. */
  onSave: (id: string) => void
  /** Closes the field and keeps the title. */
  onCancel: () => void
}

/**
 * Inline rename for a Rail chat list. `storedTitleOf` gives the title stored
 * on the session (what a refused rename goes back to), or undefined once the
 * chat is gone from the list; the title the row showed when the field opened
 * is what an unchanged edit is compared with. Enter or blur saves, Escape
 * cancels; a blur after Escape (the field unmounting) does not save. A chat
 * that leaves the list (deleted elsewhere) closes its field.
 */
export function useRailChatRename(
  storedTitleOf: (id: string) => string | undefined
): RailChatRename {
  const [editingId, setEditingId] = useState<string | null>(null)
  const [draft, setDraft] = useState('')
  // The field being edited, read synchronously: a blur that follows Escape
  // or Enter in the same tick must not save a second time.
  const editingRef = useRef<string | null>(null)
  const draftRef = useRef('')
  const shownRef = useRef('')

  const onDraft = useCallback((value: string) => {
    draftRef.current = value
    setDraft(value)
  }, [])
  const onStart = useCallback((entry: { id: string; title: string }) => {
    logRailEvent(`rename chat ${entry.id} start`)
    editingRef.current = entry.id
    draftRef.current = entry.title
    shownRef.current = entry.title
    setEditingId(entry.id)
    setDraft(entry.title)
  }, [])
  const onCancel = useCallback(() => {
    editingRef.current = null
    setEditingId(null)
  }, [])
  const onSave = useCallback(
    (id: string) => {
      if (editingRef.current !== id) return
      editingRef.current = null
      setEditingId(null)
      renameChat(id, draftRef.current, storedTitleOf(id) ?? shownRef.current, shownRef.current)
    },
    [storedTitleOf]
  )

  // A removed row unmounts its focused field without a blur: close the
  // field, or the collapsed Rail's peek would stay held open for it.
  useEffect(() => {
    if (editingId !== null && storedTitleOf(editingId) === undefined) {
      logRailEvent(`rename chat ${editingId} closed: the chat left the list`)
      editingRef.current = null
      setEditingId(null)
    }
  }, [editingId, storedTitleOf])

  return { editingId, draft, onDraft, onStart, onSave, onCancel }
}

/** F2 on a focused chat row opens its rename field (as in the file tree). */
export function isRenameKey(event: React.KeyboardEvent): boolean {
  return event.key === 'F2' && !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey
}

/**
 * After Enter or Escape the field gives way to the row: put focus back on it
 * so F2 works again. A blur (Tab, a click elsewhere) keeps its own target.
 */
function focusRowAfterExit(field: HTMLElement, id: string): void {
  const scope = field.closest('[role="list"], ul') ?? document
  requestAnimationFrame(() => {
    const row = Array.from(scope.querySelectorAll<HTMLElement>(`[${RAIL_CHAT_ROW_ATTR}]`)).find(
      (element) => element.getAttribute(RAIL_CHAT_ROW_ATTR) === id
    )
    row?.focus()
  })
}

/** The rename field, as tall as a chat row, in place of the row. */
export function RailChatRenameField({
  id,
  title,
  rename,
  className
}: {
  id: string
  title: string
  rename: RailChatRename
  className?: string
}): React.JSX.Element {
  return (
    <input
      aria-label={`Rename ${title}`}
      data-testid="rail-chat-rename-field"
      className={cn(
        'mx-2 h-7.5 min-w-0 w-[calc(100%-1rem)] rounded-md border border-border bg-background px-2 text-xs text-foreground pointer-coarse:text-base',
        FIELD_FOCUS_CLASS,
        className
      )}
      value={rename.draft}
      ref={(node) => {
        if (node && document.activeElement !== node) {
          node.focus()
          node.select()
        }
      }}
      onChange={(event) => rename.onDraft(event.target.value)}
      onBlur={() => rename.onSave(id)}
      onKeyDown={(event) => {
        // Enter that confirms an IME composition is not a commit.
        if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
          event.preventDefault()
          focusRowAfterExit(event.currentTarget, id)
          rename.onSave(id)
        } else if (event.key === 'Escape') {
          event.preventDefault()
          event.stopPropagation()
          focusRowAfterExit(event.currentTarget, id)
          rename.onCancel()
        }
      }}
    />
  )
}
