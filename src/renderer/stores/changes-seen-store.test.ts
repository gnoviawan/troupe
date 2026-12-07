import { beforeEach, describe, expect, it, vi } from 'vitest'
import { setActiveHostId } from '@/lib/host-context'
import {
  CHANGES_SEEN_STORAGE_KEY,
  MAX_SEEN_SESSIONS,
  useChangesSeenStore
} from './changes-seen-store'

beforeEach(() => {
  localStorage.clear()
  useChangesSeenStore.setState({ seen: {}, order: [] })
})

describe('changes-seen store', () => {
  it('stores the fingerprint per chat', () => {
    const { markSeen } = useChangesSeenStore.getState()
    markSeen('s1', 'a')
    markSeen('s2', 'b')
    expect(useChangesSeenStore.getState().seen).toEqual({ s1: 'a', s2: 'b' })
    expect(useChangesSeenStore.getState().order).toEqual(['s1', 's2'])
  })

  it('keeps the latest 200 chats and drops the oldest', () => {
    const { markSeen } = useChangesSeenStore.getState()
    for (let i = 0; i < MAX_SEEN_SESSIONS + 5; i++) markSeen(`s${i}`, `f${i}`)
    const { seen, order } = useChangesSeenStore.getState()
    expect(Object.keys(seen)).toHaveLength(MAX_SEEN_SESSIONS)
    expect(seen.s0).toBeUndefined()
    expect(seen.s4).toBeUndefined()
    expect(seen.s5).toBe('f5')
    expect(order[0]).toBe('s5')
    expect(order.at(-1)).toBe(`s${MAX_SEEN_SESSIONS + 4}`)
  })

  it('a chat marked again moves to the newest slot', () => {
    const { markSeen } = useChangesSeenStore.getState()
    for (let i = 0; i < MAX_SEEN_SESSIONS; i++) markSeen(`s${i}`, 'x')
    markSeen('s0', 'y')
    markSeen('new', 'z')
    const { seen } = useChangesSeenStore.getState()
    expect(seen.s0).toBe('y')
    expect(seen.s1).toBeUndefined()
  })

  it('persists to local storage', () => {
    useChangesSeenStore.getState().markSeen('s1', 'a:1:0:modified')
    const stored = JSON.parse(localStorage.getItem(CHANGES_SEEN_STORAGE_KEY) ?? '{}')
    expect(stored.state.seen).toEqual({ s1: 'a:1:0:modified' })
  })
})

it('keeps literal host keys and restores colliding chat fingerprints', () => {
  setActiveHostId('A')
  useChangesSeenStore.getState().markSeen('c1', 'A-seen')
  setActiveHostId('B')
  expect(useChangesSeenStore.getState().seen).toEqual({})
  useChangesSeenStore.getState().markSeen('c1', 'B-seen')
  expect(
    JSON.parse(localStorage.getItem('troupe-host:A:termul.changes-seen') ?? '{}').state.seen
  ).toEqual({ c1: 'A-seen' })
  expect(
    JSON.parse(localStorage.getItem('troupe-host:B:termul.changes-seen') ?? '{}').state.seen
  ).toEqual({ c1: 'B-seen' })
  setActiveHostId('A')
  expect(useChangesSeenStore.getState().seen).toEqual({ c1: 'A-seen' })
  setActiveHostId('local')
})

it('keeps denied-storage updates in the owning host memory', () => {
  setActiveHostId('seen-memory-A')
  const denied = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
    throw new DOMException('denied', 'SecurityError')
  })
  expect(() => useChangesSeenStore.getState().markSeen('c1', 'only-A')).not.toThrow()
  setActiveHostId('seen-memory-B')
  expect(useChangesSeenStore.getState().seen).toEqual({})
  useChangesSeenStore.getState().markSeen('c1', 'only-B')
  setActiveHostId('seen-memory-A')
  expect(useChangesSeenStore.getState().seen).toEqual({ c1: 'only-A' })
  denied.mockRestore()
  setActiveHostId('local')
})

it('clears the previous host when the new host persisted JSON is corrupt', () => {
  setActiveHostId('seen-corrupt-A')
  useChangesSeenStore.getState().markSeen('c1', 'only-A')
  localStorage.setItem('troupe-host:seen-corrupt-B:termul.changes-seen', '{bad')
  setActiveHostId('seen-corrupt-B')
  expect(useChangesSeenStore.getState().seen).toEqual({})
  expect(useChangesSeenStore.getState().order).toEqual([])
  useChangesSeenStore.getState().markSeen('c2', 'only-B')
  expect(
    JSON.parse(localStorage.getItem('troupe-host:seen-corrupt-B:termul.changes-seen') ?? '{}').state
      .seen
  ).toEqual({ c2: 'only-B' })
  setActiveHostId('local')
})

it('clears the previous host when the new host storage read throws', () => {
  setActiveHostId('seen-read-A')
  useChangesSeenStore.getState().markSeen('c1', 'only-A')
  const denied = vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
    throw new DOMException('denied', 'SecurityError')
  })
  setActiveHostId('seen-read-B')
  expect(useChangesSeenStore.getState().seen).toEqual({})
  expect(useChangesSeenStore.getState().order).toEqual([])
  denied.mockRestore()
  setActiveHostId('local')
})
