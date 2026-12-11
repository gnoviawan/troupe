import { useCallback, useRef, useState } from 'react'
import { FIELD_FOCUS_CLASS } from '@/components/ui/panel-styles'
import { renameChat } from '@/lib/chat-rename'
import { cn } from '@/lib/utils'
import { logRailEvent } from '../shell-log'

/** The inline rename state of one Rail chat list (project chats or quick chats). */
export interface RailChatRename {
  /** The chat whose row shows the rename field, or null. */
  editingId: string | null
  draft: string
  onDraft: (value: string) => void
  /** Opens the field on a chat, holding its current title. */
  onStart: (entry: { id: string; title: string }) => void
  /** Stores the draft (a blank or unchanged title does nothing) and closes the field. */
  onSave: (id: string) => void
  /** Closes the field and keeps the title. */
  onCancel: () => void
}

/**
 * Inline rename for a Rail chat list. `titleOf` gives the title the row
 * shows, the `previous` a failed rename goes back to. Enter or blur saves,
 * Escape cancels; a blur after Escape (the field unmounting) does not save.
 */
export function useRailChatRename(titleOf: (id: string) => string | undefined): RailChatRename {
  const [editingId, setEditingId] = useState<string | null>(null)
  const [draft, setDraft] = useState('')
  // The field being edited, read synchronously: a blur that follows Escape
  // or Enter in the same tick must not save a second time.
  const editingRef = useRef<string | null>(null)
  const draftRef = useRef('')

  const onDraft = useCallback((value: string) => {
    draftRef.current = value
    setDraft(value)
  }, [])
  const onStart = useCallback((entry: { id: string; title: string }) => {
    logRailEvent(`rename chat ${entry.id} start`)
    editingRef.current = entry.id
    draftRef.current = entry.title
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
      renameChat(id, draftRef.current, titleOf(id) ?? '')
    },
    [titleOf]
  )
  return { editingId, draft, onDraft, onStart, onSave, onCancel }
}

/** F2 on a focused chat row opens its rename field (as in the file tree). */
export function isRenameKey(event: React.KeyboardEvent): boolean {
  return event.key === 'F2' && !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey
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
          rename.onSave(id)
        } else if (event.key === 'Escape') {
          event.preventDefault()
          event.stopPropagation()
          rename.onCancel()
        }
      }}
    />
  )
}
