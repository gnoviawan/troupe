import { afterEach, describe, expect, it, vi } from 'vitest'
import { findUnresolvedCommand, openCommand } from '../command-journal'
import { hostKey, hostStorageKey, setActiveHostId } from '../host-context'
import { getTabFocusedSessionId, setTabFocusedSessionId } from '../web-tab-session'

vi.mock('../log-api', () => ({ logFrontendError: vi.fn() }))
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
  it('moves legacy data once to the first host', () => {
    sessionStorage.setItem('cache', 'messages-c1')
    setActiveHostId('A')
    expect(hostStorageKey(sessionStorage, 'cache')).toBe('troupe-host:A:cache')
    hostStorageKey(sessionStorage, 'cache')
    expect(sessionStorage.getItem('troupe-host:A:cache')).toBe('messages-c1')
    expect(sessionStorage.getItem('cache')).toBeNull()
    setActiveHostId('B')
    hostStorageKey(sessionStorage, 'cache')
    expect(sessionStorage.getItem('troupe-host:B:cache')).toBeNull()
  })
})

it('retains the original when a namespace copy fails and retries only for its owner', () => {
  sessionStorage.setItem('cache', 'legacy')
  setActiveHostId('A')
  const write = sessionStorage.setItem.bind(sessionStorage)
  const spy = vi.spyOn(Storage.prototype, 'setItem').mockImplementation((key, value) => {
    if (key === 'troupe-host:A:cache') throw new Error('quota')
    write(key, value)
  })
  hostStorageKey(sessionStorage, 'cache')
  expect(sessionStorage.getItem('cache')).toBe('legacy')
  spy.mockRestore()
  setActiveHostId('B')
  hostStorageKey(sessionStorage, 'cache')
  expect(sessionStorage.getItem('troupe-host:B:cache')).toBeNull()
  setActiveHostId('A')
  hostStorageKey(sessionStorage, 'cache')
  expect(sessionStorage.getItem('troupe-host:A:cache')).toBe('legacy')
})
