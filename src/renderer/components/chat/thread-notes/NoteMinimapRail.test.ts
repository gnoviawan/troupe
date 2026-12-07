import { describe, expect, it } from 'vitest'
import type { NoteSourceState, ThreadNote } from '@/lib/thread-notes/note-model'
import type { TurnTimelineItem } from '../chat-timeline'
import { noteRailDots } from './NoteMinimapRail'

const message = (id: string) =>
  ({ kind: 'message', key: id, message: { id, role: 'agent' } }) as unknown as TurnTimelineItem

const note = (id: string, messageId: string, kind: ThreadNote['kind'] = 'excerpt'): ThreadNote => ({
  id,
  chatId: 'c',
  kind,
  color: 'amber',
  excerpt: 'text',
  comment: '',
  sourceMessageId: messageId,
  createdAt: 0,
  updatedAt: 0
})

describe('noteRailDots', () => {
  const items = ['m1', 'm2', 'm3', 'm4'].map(message)

  it('places one dot per live excerpt note and stacks notes on the same message', () => {
    const notes = [note('a', 'm1'), note('b', 'm3'), note('c', 'm3'), note('d', 'm2', 'freeform')]
    const sources = new Map<string, NoteSourceState>([
      ['a', { status: 'live', messageId: 'm1' }],
      ['b', { status: 'live', messageId: 'm3' }],
      ['c', { status: 'live', messageId: 'm3' }],
      ['d', { status: 'live', messageId: 'm2' }]
    ])
    const dots = noteRailDots(items, notes, sources)
    expect(dots.map((d) => [d.note.id, d.stack])).toEqual([
      ['a', 0],
      ['b', 0],
      ['c', 1]
    ])
    expect(dots[0]?.fraction).toBeCloseTo(0.125)
  })

  it('stacks dots on different messages that land on the same spot', () => {
    const notes = [note('a', 'm1'), note('b', 'm2')]
    const sources = new Map<string, NoteSourceState>([
      ['a', { status: 'live', messageId: 'm1' }],
      ['b', { status: 'live', messageId: 'm2' }]
    ])
    const dots = noteRailDots(items, notes, sources, (index) => 0.5 + index * 0.001)
    expect(dots.map((d) => d.stack)).toEqual([0, 1])
  })

  it('has no dots for gone sources, so the rail and its gutter stay away', () => {
    const sources = new Map<string, NoteSourceState>([['a', { status: 'gone' }]])
    expect(noteRailDots(items, [note('a', 'm1')], sources)).toEqual([])
  })
})
