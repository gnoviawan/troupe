import { afterEach, describe, expect, it, vi } from 'vitest'
import { findUnresolvedCommand, openCommand } from '../command-journal'
import { hostKey, hostStorageKey, migrateHostStorage, setActiveHostId } from '../host-context'
import { getTabFocusedSessionId, setTabFocusedSessionId } from '../web-tab-session'

vi.mock('../log-api', () => ({ logFrontendError: vi.fn() }))
vi.stubGlobal('navigator', {
  locks: { request: async (_name: string, callback: () => void) => callback() }
})
afterEach(() => {
  setActiveHostId('local')
  sessionStorage.clear()
})
describe('host context', () => {
  it('preserves legacy keys without a host', () => {
    expect(hostKey('termul.commandJournal')).toBe('termul.commandJournal')
  })
  it('isolates pending commands and offline focus for identical chat ids', () => {
    setActiveHostId('A')
    const entry = openCommand('send', 'c1')
    setTabFocusedSessionId('c1')
    setActiveHostId('B')
    expect(findUnresolvedCommand('send', 'c1')).toBeNull()
    expect(getTabFocusedSessionId()).toBeNull()
    setTabFocusedSessionId('b-chat')
    setActiveHostId('A')
    expect(findUnresolvedCommand('send', 'c1')?.commandId).toBe(entry.commandId)
    expect(getTabFocusedSessionId()).toBe('c1')
  })
  it('moves legacy data once to the first host', async () => {
    sessionStorage.setItem('cache', 'messages-c1')
    setActiveHostId('A')
    expect(hostStorageKey(sessionStorage, 'cache')).toBe('troupe-host:A:cache')
    await migrateHostStorage(sessionStorage, 'cache')
    expect(sessionStorage.getItem('troupe-host:A:cache')).toBe('messages-c1')
    expect(sessionStorage.getItem('cache')).toBeNull()
    setActiveHostId('B')
    await migrateHostStorage(sessionStorage, 'cache')
    expect(sessionStorage.getItem('troupe-host:B:cache')).toBeNull()
  })
})

it('retains the original when a namespace copy fails and retries only for its owner', async () => {
  sessionStorage.setItem('cache', 'legacy')
  setActiveHostId('A')
  const write = sessionStorage.setItem.bind(sessionStorage)
  const spy = vi.spyOn(Storage.prototype, 'setItem').mockImplementation((key, value) => {
    if (key === 'troupe-host:A:cache') throw new Error('quota')
    write(key, value)
  })
  await migrateHostStorage(sessionStorage, 'cache').catch(() => {})
  expect(sessionStorage.getItem('cache')).toBe('legacy')
  spy.mockRestore()
  setActiveHostId('B')
  await migrateHostStorage(sessionStorage, 'cache').catch(() => {})
  expect(sessionStorage.getItem('troupe-host:B:cache')).toBeNull()
  setActiveHostId('A')
  await migrateHostStorage(sessionStorage, 'cache').catch(() => {})
  expect(sessionStorage.getItem('troupe-host:A:cache')).toBe('legacy')
})

it('preserves newer legacy data when target already exists', async () => {
  sessionStorage.setItem('cache', 'newer')
  sessionStorage.setItem('troupe-host:A:cache', 'older')
  await migrateHostStorage(sessionStorage, 'cache', 'A')
  expect(sessionStorage.getItem('cache')).toBe('newer')
  expect(sessionStorage.getItem('troupe-host:A:cache')).toBe('older')
})
it('claims legacy data for exactly one concurrent host', async () => {
  sessionStorage.setItem('cache', 'literal transcript')
  await Promise.all([
    migrateHostStorage(sessionStorage, 'cache', 'A'),
    migrateHostStorage(sessionStorage, 'cache', 'B')
  ])
  expect(sessionStorage.getItem('troupe-host:A:cache')).toBe('literal transcript')
  expect(sessionStorage.getItem('troupe-host:B:cache')).toBeNull()
})

it('skips migration without Web Locks', async () => {
  const locks = navigator.locks
  Object.defineProperty(navigator, 'locks', { configurable: true, value: undefined })
  try {
    sessionStorage.setItem('cache', 'unclaimed')
    await migrateHostStorage(sessionStorage, 'cache', 'A')
    expect(sessionStorage.getItem('cache')).toBe('unclaimed')
    expect(sessionStorage.getItem('troupe-host:A:cache')).toBeNull()
  } finally {
    Object.defineProperty(navigator, 'locks', { configurable: true, value: locks })
  }
})

it('keeps an owning host legacy journal readable while copying fails', async () => {
  setActiveHostId('A')
  sessionStorage.setItem('troupe-legacy-host', 'A')
  sessionStorage.setItem('journal', 'pending-id-1')
  const write = sessionStorage.setItem.bind(sessionStorage)
  const spy = vi.spyOn(Storage.prototype, 'setItem').mockImplementation((key, value) => {
    if (key === 'troupe-host:A:journal') throw new Error('quota')
    write(key, value)
  })
  expect(hostStorageKey(sessionStorage, 'journal')).toBe('journal')
  await migrateHostStorage(sessionStorage, 'journal').catch(() => {})
  expect(sessionStorage.getItem(hostStorageKey(sessionStorage, 'journal'))).toBe('pending-id-1')
  spy.mockRestore()
})
