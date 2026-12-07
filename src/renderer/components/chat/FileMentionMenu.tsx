import { forwardRef, type RefObject } from 'react'
import { NOTE_HUE } from '@/components/chat/NoteChip'
import {
  Canvas,
  ChevronLeft,
  File,
  Folder,
  Folder2,
  Layers,
  MessageSquare,
  Note,
  type TermulIcon
} from '@/components/icons'
import { Spinner } from '@/components/ui/spinner'
import { formatRelativeTimeFromMs } from '@/lib/relative-time'
import { cn } from '@/lib/utils'
import { ComposerMenu, type ComposerMenuItem, type ComposerMenuSection } from './composer-menu'
import type { MentionItem, MentionMenuView, MentionRow } from './mention-menu-model'
import { useTapSelect } from './use-tap-select'

/** Default empty-state copy; the picker lists files and folders (gh-896). */
export const MENTION_EMPTY_LABEL = 'No files or folders match. Try another name.'
/** Loading-state copy shown while a filename-search stream is in flight. */
export const MENTION_SEARCHING_LABEL = 'Searching files and folders…'

export type FileMentionMenuHandle = {
  move: (delta: 1 | -1) => void
  selectHighlighted: () => boolean
  drillHighlighted: () => boolean
}

interface FileMentionMenuProps {
  menu: MentionMenuView
  onSelect: (row: MentionRow) => void
  onBack: () => void
  inputRef?: RefObject<HTMLElement | null>
}

function rowIcon(row: MentionRow): TermulIcon {
  switch (row.kind) {
    case 'category':
      return row.target === 'conversations'
        ? MessageSquare
        : row.target === 'canvas'
          ? Canvas
          : row.target === 'notes'
            ? Note
            : Folder2
    case 'canvas-layer':
      return Layers
    case 'conversation':
      return MessageSquare
    case 'note':
      return Note
    case 'file':
      return File
    case 'dir':
    case 'use-folder':
      return Folder
  }
}

/** A note row leads with its hue dot (Paper artboard 05), not an icon. */
function rowLeading(row: MentionRow): React.ReactNode {
  if (row.kind !== 'note') return undefined
  return (
    <span
      aria-hidden="true"
      data-testid="note-mention-dot"
      className={cn('size-1.5 rounded-full', NOTE_HUE[row.note.color].dot)}
    />
  )
}

function rowMeta(row: MentionRow): React.ReactNode {
  if (row.kind === 'note') {
    const { author, createdAt, kindLabel } = row.note
    const time = formatRelativeTimeFromMs(createdAt)
    return (
      <>
        <span>{kindLabel}</span>
        <span aria-hidden="true">·</span>
        <span className="tabular-nums">{author ? `${author} · ${time}` : time}</span>
      </>
    )
  }
  if (row.kind !== 'conversation') return undefined
  const { agentName, lastActivityAt, running } = row.conversation
  return (
    <>
      {running && (
        <span className="flex items-center text-primary">
          <Spinner size={12} label="Running" />
        </span>
      )}
      <span>{`${agentName ?? 'Agent'} · ${formatRelativeTimeFromMs(lastActivityAt)}`}</span>
    </>
  )
}

function toComposerItem(item: MentionItem): ComposerMenuItem {
  const { row } = item
  return {
    key: item.key,
    label: item.label,
    // A note's kind sits with its author and time on the right.
    description: row.kind === 'note' ? null : item.description,
    trailing: rowMeta(row),
    leading: rowLeading(row),
    icon: rowIcon(row),
    iconTile: row.kind === 'category',
    drill: row.kind === 'category' || row.kind === 'dir',
    dimmed: item.ignored,
    payload: row
  }
}

export const FileMentionMenu = forwardRef<FileMentionMenuHandle, FileMentionMenuProps>(
  ({ menu, onSelect, onBack, inputRef }, ref) => {
    const tapSelect = useTapSelect()
    const sections: ComposerMenuSection[] = menu.sections.map((s) => ({
      id: s.id,
      heading: s.heading,
      notice: s.notice,
      items: s.items.map(toComposerItem)
    }))
    const header = menu.header && (
      <button
        type="button"
        tabIndex={-1}
        aria-label={`Back from ${menu.header.title}`}
        {...tapSelect(onBack)}
        onMouseDown={(e) => e.preventDefault()}
        className="flex min-h-11 w-full min-w-0 items-center gap-1.5 rounded-lg px-2 text-left text-xs @[400px]:pointer-fine:min-h-8"
      >
        <ChevronLeft size={12} className="shrink-0 text-foreground" />
        <span className="shrink-0 font-semibold text-foreground">{menu.header.title}</span>
        {menu.header.crumb && (
          <span className="min-w-0 truncate text-muted-foreground">{menu.header.crumb}</span>
        )}
      </button>
    )

    return (
      <ComposerMenu
        key={menu.panelKey}
        ref={ref}
        sections={sections}
        emptyLabel={menu.emptyLabel}
        inputRef={inputRef}
        panel={{ header, enter: menu.enter }}
        onSelect={(_sectionId, cItem) => onSelect(cItem.payload as MentionRow)}
      />
    )
  }
)

FileMentionMenu.displayName = 'FileMentionMenu'
