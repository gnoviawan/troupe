import type { NoteColor } from '@/lib/thread-notes/note-model'
import { cn } from '@/lib/utils'
import { useThreadNotesStore } from '@/stores/thread-notes-store'

interface NoteChipProps {
  label: string
  /** The live note's hue; `neutral` when the note is gone. */
  color: NoteColor
  /** The note was deleted: the chip stays readable but is dropped on send. */
  missing?: boolean
  className?: string
  children?: React.ReactNode
}

/**
 * A note mention (composer pill and user bubble). Foreground text on a quiet
 * edge tinted with the note's hue, so every hue keeps AA contrast and the chip
 * never reads as the blue conversation chip.
 */
export function NoteChip({
  label,
  color,
  missing = false,
  className,
  children
}: NoteChipProps): React.JSX.Element {
  const hue = NOTE_HUE[color]
  const title = missing ? `${label} (note deleted, not sent)` : `${label} (note)`
  return (
    <span
      data-note-chip=""
      className={cn(
        'inline-flex h-[1.3em] max-w-full items-center gap-1 rounded-md border-[0.5px] bg-foreground/[0.04] px-1 align-baseline leading-none',
        'text-inherit font-medium text-foreground',
        hue.chipBorder,
        missing && 'text-muted-foreground line-through',
        className
      )}
    >
      <span aria-hidden="true" className={cn('size-1.5 shrink-0 rounded-full', hue.dot)} />
      <span className="max-w-[40ch] truncate" title={title}>
        {label}
      </span>
      {children}
    </span>
  )
}

/** The live hue of a note across every loaded chat, or null once it is deleted. */
export function useNoteColor(noteId: string): NoteColor | null {
  return useThreadNotesStore((state) => {
    for (const notes of Object.values(state.byChat)) {
      const note = notes.find((n) => n.id === noteId)
      if (note) return note.color
    }
    return null
  })
}

/** A sent note mention in a user bubble, in the note's current hue. */
export function MentionedNoteChip({
  label,
  noteId
}: {
  label: string
  noteId: string
}): React.JSX.Element {
  const color = useNoteColor(noteId)
  return <NoteChip label={label} color={color ?? 'neutral'} />
}

/**
 * Class strings per note hue, spelled out so Tailwind sees every one. `dot`
 * is the swatch (rail dot, card meta, chip); `chipBorder` is the 35% hue edge
 * of the composer chip; `hueVar` feeds the pulse CSS (`--note-hue`).
 */
export const NOTE_HUE: Record<NoteColor, { dot: string; chipBorder: string; hueVar: string }> = {
  amber: {
    dot: 'bg-note-dot-amber',
    chipBorder: 'border-note-amber/35',
    hueVar: 'var(--note-amber)'
  },
  violet: {
    dot: 'bg-note-dot-violet',
    chipBorder: 'border-note-violet/35',
    hueVar: 'var(--note-violet)'
  },
  blue: {
    dot: 'bg-note-dot-blue',
    chipBorder: 'border-note-blue/35',
    hueVar: 'var(--note-blue)'
  },
  emerald: {
    dot: 'bg-note-dot-emerald',
    chipBorder: 'border-note-emerald/35',
    hueVar: 'var(--note-emerald)'
  },
  neutral: {
    dot: 'bg-note-dot-neutral',
    chipBorder: 'border-note-neutral/35',
    hueVar: 'var(--note-neutral)'
  }
}
