import { act, fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { ThreadNote } from '@/lib/thread-notes/note-model'
import {
  _resetThreadNotesForTesting,
  hydrateThreadNotes,
  useThreadNotesStore
} from '@/stores/thread-notes-store'
import { NoteCard } from './NoteCard'
import { _resetQuickAddDraftsForTesting, NoteQuickAdd } from './NotesPanel'

vi.mock('@/lib/api', () => ({
  persistenceApi: {
    read: vi.fn(() => Promise.resolve({ success: false, code: 'KEY_NOT_FOUND', error: 'none' })),
    write: vi.fn(() => Promise.resolve({ success: true, data: undefined }))
  }
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

const notes = () => useThreadNotesStore.getState().byChat['chat-a'] ?? []

beforeEach(async () => {
  _resetThreadNotesForTesting()
  _resetQuickAddDraftsForTesting()
  await hydrateThreadNotes('chat-a')
})

function addChecklistNote(): ThreadNote {
  const note = useThreadNotesStore.getState().addExcerptNote({
    chatId: 'chat-a',
    excerpt: 'Retry backs off for 30s',
    sourceMessageId: 'm1',
    comment: 'Before the PR\n- [ ] Test a mixed snapshot\n- [x] Ask about write-back'
  })
  if (!note) throw new Error('note not added')
  return note
}

function renderCard(note: ThreadNote, onJump = vi.fn()) {
  render(
    <NoteCard
      note={note}
      chatId="chat-a"
      source={{ status: 'live', messageId: 'm1' }}
      onJump={onJump}
      onDelete={vi.fn()}
    />
  )
  return onJump
}

describe('NoteCard checklist', () => {
  it('toggles an item from its box, its text or its row without jumping to the chat', () => {
    const onJump = renderCard(addChecklistNote())
    const box = screen.getByRole('checkbox', { name: 'Mark as done' })
    const row = box.closest('label') as HTMLElement
    expect(row).toHaveAttribute('data-note-check')

    fireEvent.click(box)
    expect(notes()[0]?.comment).toContain('- [x] Test a mixed snapshot')

    fireEvent.click(screen.getByText('Test a mixed snapshot'))
    fireEvent.click(row)
    expect(onJump).not.toHaveBeenCalled()
  })

  it('still jumps on a click elsewhere on the card', () => {
    const onJump = renderCard(addChecklistNote())
    fireEvent.click(screen.getByText('Before the PR'))
    expect(onJump).toHaveBeenCalledTimes(1)
  })

  it('gives the note editor the 1px focus edge over its 0.5px resting hairline', () => {
    renderCard(addChecklistNote())
    fireEvent.click(screen.getByRole('button', { name: 'Edit note' }))
    const field = screen.getByRole('textbox', { name: 'Your note on this excerpt' })
    expect(field).toHaveClass(
      'border-[0.5px]',
      'focus-visible:border',
      'focus-visible:border-focus-ring'
    )
  })

  it('keeps the box 13px and gives the row a 44px touch target', () => {
    renderCard(addChecklistNote())
    const box = screen.getByRole('checkbox', { name: 'Mark as done' })
    expect(box).toHaveClass('size-[13px]')
    expect(box.closest('label')).toHaveClass('pointer-coarse:py-3')
  })
})

describe('NoteQuickAdd', () => {
  it('adds one note for an Enter that repeats or lands before the field clears', () => {
    const onAdd = vi.fn()
    render(<NoteQuickAdd onAdd={onAdd} />)
    const field = screen.getByRole('textbox', { name: 'Add a note' })
    fireEvent.change(field, { target: { value: 'Ship the list' } })
    act(() => {
      // Two presses in one batch: the second still sees the old text.
      field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
      field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
    })
    fireEvent.keyDown(field, { key: 'Enter', repeat: true })
    expect(onAdd).toHaveBeenCalledTimes(1)
    expect(onAdd).toHaveBeenCalledWith('Ship the list')
    expect(field).toHaveValue('')
  })

  it('ignores a repeating Enter even with text in the field', () => {
    const onAdd = vi.fn()
    render(<NoteQuickAdd onAdd={onAdd} />)
    const field = screen.getByRole('textbox', { name: 'Add a note' })
    fireEvent.change(field, { target: { value: 'held' } })
    fireEvent.keyDown(field, { key: 'Enter', repeat: true })
    expect(onAdd).not.toHaveBeenCalled()
    fireEvent.keyDown(field, { key: 'Enter' })
    expect(onAdd).toHaveBeenCalledTimes(1)
  })

  it('keeps each chat its own draft, so a draft never saves into another chat', () => {
    const added: Array<[string, string]> = []
    const Host = ({ chatId }: { chatId: string }) => (
      <NoteQuickAdd key={chatId} chatId={chatId} onAdd={(body) => added.push([chatId, body])} />
    )
    const { rerender } = render(<Host chatId="chat-a" />)
    const fieldOf = () => screen.getByRole('textbox', { name: 'Add a note' })
    fireEvent.change(fieldOf(), { target: { value: 'For chat A' } })

    rerender(<Host chatId="chat-b" />)
    expect(fieldOf()).toHaveValue('')
    fireEvent.keyDown(fieldOf(), { key: 'Enter' })
    expect(added).toEqual([])
    fireEvent.change(fieldOf(), { target: { value: 'For chat B' } })
    fireEvent.keyDown(fieldOf(), { key: 'Enter' })
    expect(added).toEqual([['chat-b', 'For chat B']])

    rerender(<Host chatId="chat-a" />)
    expect(fieldOf()).toHaveValue('For chat A')
    fireEvent.keyDown(fieldOf(), { key: 'Enter' })
    expect(added).toEqual([
      ['chat-b', 'For chat B'],
      ['chat-a', 'For chat A']
    ])
    rerender(<Host chatId="chat-b" />)
    rerender(<Host chatId="chat-a" />)
    expect(fieldOf()).toHaveValue('')
  })
})
