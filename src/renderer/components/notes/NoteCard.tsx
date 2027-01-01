import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { NOTE_HUE } from '@/components/chat/NoteChip'
import { requestExternalLinkOpen } from '@/components/external-link/ExternalLinkConfirm'
import { AtSign, Check, Edit, X } from '@/components/icons'
import { Button } from '@/components/ui/button'
import { Kbd } from '@/components/ui/kbd'
import {
  FIELD_FOCUS_CLASS,
  FOCUS_RING_CLASS,
  QUIET_ICON_BUTTON_CLASS
} from '@/components/ui/panel-styles'
import { isMac } from '@/lib/platform'
import { formatRelativeTimeFromMs } from '@/lib/relative-time'
import {
  type NoteInline,
  parseNoteMarkdown,
  toggleChecklistLine
} from '@/lib/thread-notes/note-markdown'
import {
  MAX_COMMENT_CHARS,
  type NoteSourceState,
  noteTitle,
  type ThreadNote
} from '@/lib/thread-notes/note-model'
import { cn } from '@/lib/utils'
import { useThreadNotesStore } from '@/stores/thread-notes-store'

/**
 * The card's icon actions: 24px on a mouse; on a touch screen a 32px glyph
 * slot whose `::before` reaches 44px (the row's 12px gap keeps the hit areas
 * from overlapping).
 */
const ACTION_CLASS = cn(
  QUIET_ICON_BUTTON_CLASS,
  'relative size-6 pointer-coarse:size-8',
  'pointer-coarse:before:absolute pointer-coarse:before:-inset-1.5'
)

/** Clicks on these never jump: they are the card's own controls. */
const CARD_CONTROL_SELECTOR = 'button, a, textarea, input, label, [data-note-check]'

interface NoteCardProps {
  note: ThreadNote
  /** The chat the panel shows; after an agent switch not always the note's own. */
  chatId: string
  source: NoteSourceState
  onJump: (note: ThreadNote) => void
  onDelete: (note: ThreadNote) => void
}

/**
 * One note (Paper note card): the kept excerpt in a well, the user's text as
 * Markdown with live checkboxes, and a meta row with the source, time and the
 * note's actions. The actions show on hover or keyboard focus, and always on
 * a touch screen. A click on the card jumps to the excerpt in the chat.
 */
export function NoteCard({
  note,
  chatId,
  source,
  onJump,
  onDelete
}: NoteCardProps): React.JSX.Element {
  const [editing, setEditing] = useState(false)
  const gone = source.status === 'gone'
  const canJump =
    note.kind === 'excerpt' && (source.status === 'live' || source.status === 'unloaded')
  const hue = NOTE_HUE[note.color]

  const toggleItem = (line: number): void => {
    useThreadNotesStore
      .getState()
      .updateNoteComment(note.chatId, note.id, toggleChecklistLine(note.comment, line))
  }

  const jumpFromCard = (event: React.MouseEvent<HTMLElement>): void => {
    if (!canJump || editing) return
    const target = event.target as Element
    if (target.closest(CARD_CONTROL_SELECTOR)) return
    // A drag-select inside the card is not a click on it.
    if (!(document.getSelection()?.isCollapsed ?? true)) return
    onJump(note)
  }

  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: the excerpt well is the keyboard path to the same jump
    <article
      aria-label={noteTitle(note)}
      data-note-id={note.id}
      onClick={jumpFromCard}
      className={cn(
        'group/card flex flex-col gap-2 rounded-lg border-[0.5px] border-border bg-card p-2.5 transition-colors duration-150 ease-out',
        canJump && !editing && 'cursor-pointer pointer-fine:hover:border-field-border'
      )}
    >
      {note.kind === 'excerpt' && note.excerpt && (
        <ExcerptWell note={note} canJump={canJump} onJump={() => onJump(note)} />
      )}
      {editing ? (
        <NoteEditor note={note} onDone={() => setEditing(false)} />
      ) : (
        note.comment && <NoteMarkdown source={note.comment} onToggleItem={toggleItem} />
      )}
      <footer className="flex min-h-6 items-center gap-1.5 text-xs leading-4 text-muted-foreground">
        <span aria-hidden="true" className={cn('size-1.5 shrink-0 rounded-full', hue.dot)} />
        <span className="hidden min-w-0 items-center gap-1 @[220px]/notes:flex">
          {note.sourceAuthor && <span className="truncate">{note.sourceAuthor}</span>}
          {note.sourceAuthor && <span aria-hidden="true">·</span>}
          <time dateTime={new Date(note.createdAt).toISOString()} className="shrink-0 tabular-nums">
            {formatRelativeTimeFromMs(note.createdAt)}
          </time>
        </span>
        {gone && (
          <span
            className="shrink-0 rounded-sm border-[0.5px] border-border px-1 text-muted-foreground"
            title="The message this came from was deleted or compacted"
          >
            Source gone
          </span>
        )}
        {!editing && (
          <div
            className={cn(
              'ml-auto flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity duration-150 ease-out pointer-coarse:gap-3',
              'pointer-fine:group-hover/card:opacity-100 group-focus-within/card:opacity-100 pointer-coarse:opacity-100'
            )}
          >
            <button
              type="button"
              className={ACTION_CLASS}
              aria-label="Mention in the composer"
              title="Mention in the composer"
              onClick={() => useThreadNotesStore.getState().requestMention(chatId, note.id)}
            >
              <AtSign size={13} aria-hidden="true" />
            </button>
            <button
              type="button"
              className={ACTION_CLASS}
              aria-label="Edit note"
              title="Edit note"
              onClick={() => setEditing(true)}
            >
              <Edit size={13} aria-hidden="true" />
            </button>
            <button
              type="button"
              className={ACTION_CLASS}
              aria-label="Delete note"
              title="Delete note"
              onClick={() => onDelete(note)}
            >
              <X size={13} aria-hidden="true" />
            </button>
          </div>
        )}
      </footer>
    </article>
  )
}

function ExcerptWell({
  note,
  canJump,
  onJump
}: {
  note: ThreadNote
  canJump: boolean
  onJump: () => void
}): React.JSX.Element {
  const className = cn(
    'block w-full rounded-md border-[0.5px] border-border bg-background px-2 py-1.5 text-left text-xs leading-4 text-foreground',
    note.isCode
      ? 'line-clamp-8 whitespace-pre-wrap font-mono [overflow-wrap:anywhere]'
      : 'line-clamp-6 whitespace-pre-line break-words'
  )
  if (!canJump) return <div className={className}>{note.excerpt}</div>
  return (
    <button
      type="button"
      onClick={(event) => {
        event.stopPropagation()
        onJump()
      }}
      aria-label={`Jump to the excerpt in the chat: ${noteTitle(note)}`}
      className={cn(className, FOCUS_RING_CLASS)}
    >
      {note.excerpt}
    </button>
  )
}

/** Inline editor for the note's text; the excerpt above it stays read-only. */
function NoteEditor({ note, onDone }: { note: ThreadNote; onDone: () => void }): React.JSX.Element {
  const [draft, setDraft] = useState(note.comment)
  const ref = useRef<HTMLTextAreaElement>(null)
  const empty = draft.trim() === ''
  // A freeform note is only its text: it cannot be saved empty (Delete removes it).
  const canSave = !(note.kind === 'freeform' && empty)

  useEffect(() => {
    const el = ref.current
    if (!el) return
    el.focus()
    el.setSelectionRange(el.value.length, el.value.length)
  }, [])
  // biome-ignore lint/correctness/useExhaustiveDependencies: the text is the trigger; the effect re-measures the field after it changes
  useLayoutEffect(() => {
    const el = ref.current
    if (!el) return
    el.style.height = 'auto'
    el.style.height = `${el.scrollHeight}px`
  }, [draft])

  const save = (): void => {
    if (!canSave) return
    useThreadNotesStore.getState().updateNoteComment(note.chatId, note.id, draft)
    onDone()
  }

  return (
    <div className="flex flex-col gap-1.5">
      <textarea
        ref={ref}
        value={draft}
        maxLength={MAX_COMMENT_CHARS}
        rows={2}
        aria-label={note.kind === 'excerpt' ? 'Your note on this excerpt' : 'Note'}
        placeholder={note.kind === 'excerpt' ? 'Add your note…' : 'Write a note…'}
        onChange={(event) => setDraft(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Escape') {
            event.preventDefault()
            event.stopPropagation()
            onDone()
          } else if (event.key === 'Enter' && (isMac ? event.metaKey : event.ctrlKey)) {
            event.preventDefault()
            save()
          }
        }}
        className={cn(
          'max-h-72 min-h-10 w-full resize-none rounded-md border-[0.5px] border-field-border bg-background px-2 py-1.5',
          'text-sm leading-5 text-foreground placeholder:text-muted-foreground pointer-coarse:text-base',
          FIELD_FOCUS_CLASS,
          // The 0.5px resting hairline steps up to the 1px focus edge every field shows.
          'focus-visible:border'
        )}
      />
      <div className="flex items-center justify-end gap-1">
        <Button type="button" variant="ghost" size="xs" onClick={onDone}>
          Cancel
          <Kbd keys="esc" />
        </Button>
        <Button type="button" variant="secondary" size="xs" onClick={save} disabled={!canSave}>
          Save
          <Kbd keys={['mod', 'enter']} />
        </Button>
      </div>
    </div>
  )
}

interface NoteMarkdownProps {
  source: string
  /** Flip the checklist item on `line`. Without it checkboxes are read-only. */
  onToggleItem?: (line: number) => void
  className?: string
}

/**
 * A note body: the small Markdown subset of `note-markdown`, at reading size
 * (14/20). Checkbox clicks and link clicks stay inside the card: they never
 * reach the card's jump-to-source click.
 */
function NoteMarkdown({ source, onToggleItem, className }: NoteMarkdownProps): React.JSX.Element {
  const blocks = useMemo(() => parseNoteMarkdown(source), [source])
  return (
    <div
      className={cn(
        'flex min-w-0 flex-col gap-1.5 break-words text-sm leading-5 text-foreground',
        className
      )}
    >
      {blocks.map((block, index) => {
        const key = `${block.kind}-${index}`
        switch (block.kind) {
          case 'paragraph':
            return (
              <p key={key}>
                {block.lines.map((line, i) => (
                  <span key={i}>
                    {i > 0 && <br />}
                    <Inline nodes={line} />
                  </span>
                ))}
              </p>
            )
          case 'quote':
            return (
              <blockquote key={key} className="border-l-2 border-border pl-2 text-muted-foreground">
                {block.lines.map((line, i) => (
                  <span key={i}>
                    {i > 0 && <br />}
                    <Inline nodes={line} />
                  </span>
                ))}
              </blockquote>
            )
          case 'code':
            return (
              <pre
                key={key}
                className="overflow-x-auto rounded-md border-[0.5px] border-border bg-background px-2 py-1.5 font-mono text-xs leading-4"
              >
                <code>{block.text}</code>
              </pre>
            )
          case 'list': {
            const List = block.ordered ? 'ol' : 'ul'
            return (
              <List
                key={key}
                start={block.ordered && block.start !== 1 ? block.start : undefined}
                className={cn(
                  'flex flex-col gap-0.5 pl-5',
                  block.ordered ? 'list-decimal' : 'list-disc'
                )}
              >
                {block.items.map((item, i) => (
                  <li key={i} className="marker:text-muted-foreground">
                    <Inline nodes={item} />
                  </li>
                ))}
              </List>
            )
          }
          case 'checklist':
            return (
              <ul key={key} className="flex flex-col gap-1 pointer-coarse:gap-0">
                {block.items.map((item) => (
                  <li key={item.line}>
                    <ChecklistItem
                      checked={item.checked}
                      onToggle={onToggleItem ? () => onToggleItem(item.line) : undefined}
                    >
                      <Inline nodes={item.content} />
                    </ChecklistItem>
                  </li>
                ))}
              </ul>
            )
          default:
            return null
        }
      })}
    </div>
  )
}

/**
 * One checklist row (Paper card `3LKW-0`): a 13px box, blue fill and a white
 * check when done, then the item's text. The whole row is the box's label, so
 * a click on the box, the gap or the text toggles the item, and the click
 * stops here: it never reaches the card's jump to the source. On a touch
 * screen the row grows to a 44px target (12px above and below one line); the
 * box itself stays 13px.
 */
function ChecklistItem({
  checked,
  onToggle,
  children
}: {
  checked: boolean
  onToggle?: () => void
  children: React.ReactNode
}): React.JSX.Element {
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: the click only stops here; the nested checkbox is the keyboard path (Space)
    <label
      data-note-check=""
      onClick={(event) => event.stopPropagation()}
      className="flex items-start gap-2 has-enabled:cursor-pointer pointer-coarse:py-3"
    >
      {/* `mt` centres the 13px box on the first 20px line. */}
      <span className="relative mt-[3.5px] flex size-[13px] shrink-0">
        <input
          type="checkbox"
          checked={checked}
          disabled={!onToggle}
          aria-label={checked ? 'Mark as not done' : 'Mark as done'}
          onClick={(event) => event.stopPropagation()}
          onChange={() => onToggle?.()}
          className={cn(
            'peer size-[13px] appearance-none rounded-sm border-[0.5px] transition-colors duration-150 ease-out',
            FOCUS_RING_CLASS,
            'border-field-border bg-background pointer-fine:enabled:hover:border-muted-foreground',
            'checked:border-primary-fill checked:bg-primary-fill pointer-fine:checked:enabled:hover:border-primary-fill'
          )}
        />
        <Check
          size={10}
          strokeWidth={2.5}
          aria-hidden="true"
          className="pointer-events-none absolute top-1/2 left-1/2 hidden -translate-x-1/2 -translate-y-1/2 text-primary-foreground peer-checked:block"
        />
      </span>
      <span className={cn('min-w-0', checked && 'text-muted-foreground line-through')}>
        {children}
      </span>
    </label>
  )
}

function Inline({ nodes }: { nodes: NoteInline[] }): React.JSX.Element {
  return (
    <>
      {nodes.map((node, i) => {
        switch (node.kind) {
          case 'text':
            return <span key={i}>{node.text}</span>
          case 'code':
            return (
              <code
                key={i}
                className="rounded-sm border-[0.5px] border-border bg-background px-1 font-mono text-xs"
              >
                {node.text}
              </code>
            )
          case 'strong':
            return (
              <strong key={i} className="font-semibold">
                <Inline nodes={node.children} />
              </strong>
            )
          case 'em':
            return (
              <em key={i}>
                <Inline nodes={node.children} />
              </em>
            )
          case 'link':
            return (
              <a
                key={i}
                href={node.href}
                className="text-foreground underline decoration-muted-foreground/60 underline-offset-2 pointer-fine:hover:decoration-foreground"
                onClick={(event) => {
                  event.preventDefault()
                  event.stopPropagation()
                  requestExternalLinkOpen(node.href, { returnFocusTo: event.currentTarget })
                }}
              >
                <Inline nodes={node.children} />
              </a>
            )
          default:
            return null
        }
      })}
    </>
  )
}
