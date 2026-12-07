import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  __clearCommandJournalForTesting,
  __resetCommandJournalForTesting,
  COMMAND_JOURNAL_MAX_AGE_MS,
  COMMAND_JOURNAL_MAX_ENTRIES,
  COMMAND_JOURNAL_STORAGE_KEY,
  findUnresolvedCommand,
  listUnresolvedCommands,
  openCommand,
  prepareCommandJournal,
  resolveCommand
} from './command-journal'
import { setActiveHostId } from './host-context'
import { logFrontendError } from './log-api'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))

const initialLocks = Object.getOwnPropertyDescriptor(navigator, 'locks')

beforeEach(() => {
  setActiveHostId('local')
  sessionStorage.clear()
  __clearCommandJournalForTesting()
})

afterEach(() => {
  vi.restoreAllMocks()
  if (initialLocks) Object.defineProperty(navigator, 'locks', initialLocks)
  else Reflect.deleteProperty(navigator, 'locks')
  setActiveHostId('local')
  sessionStorage.clear()
  __clearCommandJournalForTesting()
})

describe('command-journal', () => {
  beforeEach(() => {
    window.sessionStorage.clear()
    __resetCommandJournalForTesting()
    vi.mocked(logFrontendError).mockClear()
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('persists the id before returning it, so a reload still finds it (reuse across reload)', () => {
    const entry = openCommand('create_session', 'agent-1|/w|')
    // Stored the moment openCommand returned — before any send could happen.
    expect(window.sessionStorage.getItem(COMMAND_JOURNAL_STORAGE_KEY)).toContain(entry.commandId)

    // A reload loses module memory; storage is the only survivor.
    __resetCommandJournalForTesting()
    const found = findUnresolvedCommand('create_session', 'agent-1|/w|')
    expect(found?.commandId).toBe(entry.commandId)
  })

  it('stores identifiers only: no payload, credential or body field ever lands in storage', () => {
    openCommand('spawn_agent', 'cfg|name|cmd|SECRET-ENV-VALUE')
    const raw = window.sessionStorage.getItem(COMMAND_JOURNAL_STORAGE_KEY) ?? '[]'
    const stored = JSON.parse(raw)
    expect(Object.keys(stored[0]).sort()).toEqual(['commandId', 'createdAt', 'entityKey', 'kind'])
    // The key is digested: nothing content-derived is readable from storage.
    expect(raw).not.toContain('SECRET-ENV-VALUE')
  })

  it('long keys that share a prefix never alias', () => {
    const prefix = 'x'.repeat(600)
    const a = openCommand('create_session', `${prefix}|a`)
    const b = openCommand('create_session', `${prefix}|b`)
    expect(findUnresolvedCommand('create_session', `${prefix}|a`)?.commandId).toBe(a.commandId)
    expect(findUnresolvedCommand('create_session', `${prefix}|b`)?.commandId).toBe(b.commandId)
  })

  it('keeps the in-memory id authoritative after a failed write (storage would show stale state)', () => {
    const entry = openCommand('close_session', 'a|s1')
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('quota')
    })
    const second = openCommand('close_session', 'a|s2')
    vi.restoreAllMocks()
    // Storage still holds only the first entry, but the second must be found.
    expect(findUnresolvedCommand('close_session', 'a|s2')?.commandId).toBe(second.commandId)
    expect(findUnresolvedCommand('close_session', 'a|s1')?.commandId).toBe(entry.commandId)
  })

  it('a retry of the same intent finds its id; another kind or entity does not', () => {
    const entry = openCommand('close_session', 'a|s1')
    expect(findUnresolvedCommand('close_session', 'a|s1')?.commandId).toBe(entry.commandId)
    expect(findUnresolvedCommand('close_session', 'a|s2')).toBeNull()
    expect(findUnresolvedCommand('dispose_ephemeral_session', 'a|s1')).toBeNull()
  })

  it('skips ids that a live send is using (a concurrent try is a different command)', () => {
    const first = openCommand('create_session', 'k')
    const second = openCommand('create_session', 'k')
    expect(findUnresolvedCommand('create_session', 'k')?.commandId).toBe(second.commandId)
    expect(
      findUnresolvedCommand('create_session', 'k', Date.now(), new Set([second.commandId]))
        ?.commandId
    ).toBe(first.commandId)
  })

  it('is cleared on resolution: the next try mints a new id', () => {
    const entry = openCommand('promote_session', 'a|s1')
    resolveCommand(entry.commandId)
    expect(findUnresolvedCommand('promote_session', 'a|s1')).toBeNull()
    expect(window.sessionStorage.getItem(COMMAND_JOURNAL_STORAGE_KEY)).toBeNull()
    expect(openCommand('promote_session', 'a|s1').commandId).not.toBe(entry.commandId)
  })

  it('garbage-collects entries past the max age', () => {
    const start = 1_000_000
    const old = openCommand('close_session', 'a|old', start)
    const fresh = openCommand('close_session', 'a|fresh', start + COMMAND_JOURNAL_MAX_AGE_MS - 1)
    const now = start + COMMAND_JOURNAL_MAX_AGE_MS
    expect(findUnresolvedCommand('close_session', 'a|old', now)).toBeNull()
    expect(listUnresolvedCommands(now).map((e) => e.commandId)).toEqual([fresh.commandId])
    expect(old.commandId).not.toBe(fresh.commandId)
  })

  it('is bounded: the oldest entries drop past the cap', () => {
    const first = openCommand('close_session', 'k0')
    for (let i = 1; i <= COMMAND_JOURNAL_MAX_ENTRIES; i++) openCommand('close_session', `k${i}`)
    const kept = listUnresolvedCommands()
    expect(kept).toHaveLength(COMMAND_JOURNAL_MAX_ENTRIES)
    expect(kept.some((e) => e.commandId === first.commandId)).toBe(false)
  })

  it('falls back to memory with ONE warning when storage throws', () => {
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('quota')
    })
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('denied')
    })
    const entry = openCommand('close_session', 'a|s1')
    openCommand('close_session', 'a|s2')
    expect(findUnresolvedCommand('close_session', 'a|s1')?.commandId).toBe(entry.commandId)
    expect(logFrontendError).toHaveBeenCalledTimes(1)
    expect(JSON.stringify(vi.mocked(logFrontendError).mock.calls)).not.toContain(entry.commandId)
  })

  it('ignores a corrupt stored journal instead of throwing', () => {
    window.sessionStorage.setItem(COMMAND_JOURNAL_STORAGE_KEY, '{not json')
    expect(findUnresolvedCommand('close_session', 'a|s1')).toBeNull()
    expect(() => openCommand('close_session', 'a|s1')).not.toThrow()
  })
})

it('clears every host journal while retaining unrelated session storage', () => {
  setActiveHostId('A')
  openCommand('close_session', 'c1')
  setActiveHostId('B')
  openCommand('close_session', 'c1')
  sessionStorage.setItem('unrelated', 'keep')
  __clearCommandJournalForTesting()
  expect(sessionStorage.getItem('troupe-host:A:termul.commandJournal')).toBeNull()
  expect(sessionStorage.getItem('troupe-host:B:termul.commandJournal')).toBeNull()
  expect(sessionStorage.getItem('unrelated')).toBe('keep')
  setActiveHostId('A')
  expect(listUnresolvedCommands()).toEqual([])
  setActiveHostId('local')
})

it('claims a denied-storage local journal once for the first identified host', () => {
  setActiveHostId('local')
  __clearCommandJournalForTesting()
  const denied = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
    throw new DOMException('denied', 'SecurityError')
  })
  const pending = openCommand('close_session', 'c1')
  setActiveHostId('journal-first-A')
  expect(findUnresolvedCommand('close_session', 'c1')?.commandId).toBe(pending.commandId)
  setActiveHostId('journal-next-B')
  expect(findUnresolvedCommand('close_session', 'c1')).toBeNull()
  setActiveHostId('local')
  setActiveHostId('journal-first-A')
  expect(findUnresolvedCommand('close_session', 'c1')?.commandId).toBe(pending.commandId)
  denied.mockRestore()
  setActiveHostId('local')
  __clearCommandJournalForTesting()
})

it('keeps the first-host pending id while the storage migration lock is delayed', () => {
  setActiveHostId('local')
  __clearCommandJournalForTesting()
  const pending = openCommand('close_session', 'delayed-c1')
  const originalLocks = Object.getOwnPropertyDescriptor(navigator, 'locks')
  Object.defineProperty(navigator, 'locks', {
    configurable: true,
    value: {
      request: vi.fn(() => new Promise(() => {}))
    }
  })
  setActiveHostId('journal-lock-A')
  expect(sessionStorage.getItem('troupe-host:journal-lock-A:termul.commandJournal')).toBeNull()
  expect(findUnresolvedCommand('close_session', 'delayed-c1')?.commandId).toBe(pending.commandId)
  setActiveHostId('journal-lock-B')
  expect(() => findUnresolvedCommand('close_session', 'delayed-c1')).toThrow('migration')
  if (originalLocks) Object.defineProperty(navigator, 'locks', originalLocks)
  else Reflect.deleteProperty(navigator, 'locks')
  setActiveHostId('local')
  __clearCommandJournalForTesting()
})

it('awaits unclaimed legacy ownership after reload before journal access', async () => {
  setActiveHostId('local')
  __clearCommandJournalForTesting()
  const pending = openCommand('close_session', 'reload-c1')
  setActiveHostId('journal-reloaded-A')
  __resetCommandJournalForTesting()
  const originalLocks = Object.getOwnPropertyDescriptor(navigator, 'locks')
  const callbacks: Array<() => void> = []
  Object.defineProperty(navigator, 'locks', {
    configurable: true,
    value: {
      request: (_name: string, callback: () => void) =>
        new Promise<void>((resolve) => {
          callbacks.push(() => {
            callback()
            resolve()
          })
        })
    }
  })
  const prepared = prepareCommandJournal()
  expect(prepared).toBeInstanceOf(Promise)
  expect(() => findUnresolvedCommand('close_session', 'reload-c1')).toThrow('migration')
  expect(() => openCommand('close_session', 'reload-c1')).toThrow('migration')
  expect(sessionStorage.getItem('troupe-host:journal-reloaded-A:termul.commandJournal')).toBeNull()
  for (const callback of callbacks) callback()
  await prepared
  expect(findUnresolvedCommand('close_session', 'reload-c1')?.commandId).toBe(pending.commandId)
  if (originalLocks) Object.defineProperty(navigator, 'locks', originalLocks)
  else Reflect.deleteProperty(navigator, 'locks')
  setActiveHostId('local')
  __clearCommandJournalForTesting()
})
