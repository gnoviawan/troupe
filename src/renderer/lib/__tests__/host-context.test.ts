import { afterEach, describe, expect, it, vi } from 'vitest'
import { findUnresolvedCommand, openCommand } from '../command-journal'
import {
  __resetHostAuthenticationForTesting,
  activateAuthenticatedHost,
  hostClientCanMount,
  hostKey,
  hostStorageKey,
  hostStorageReady,
  migrateHostStorage,
  setActiveHostId,
  switchHost
} from '../host-context'
import { getTabFocusedSessionId, setTabFocusedSessionId } from '../web-tab-session'

vi.mock('../log-api', () => ({ logFrontendError: vi.fn() }))
vi.stubGlobal('navigator', {
  locks: { request: async (_name: string, callback: () => void) => callback() }
})
afterEach(() => {
  __resetHostAuthenticationForTesting()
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

it('waits for the deferred migration lock before consumers run', async () => {
  setActiveHostId('A')
  localStorage.clear()
  sessionStorage.setItem('termul.commandJournal', 'pending-id-1')
  const locks = navigator.locks
  let release!: () => void
  const deferred = new Promise<void>((resolve) => {
    release = resolve
  })
  Object.defineProperty(navigator, 'locks', {
    configurable: true,
    value: {
      request: async (_name: string, callback: () => void) => {
        await deferred
        callback()
      }
    }
  })
  let consumed = false
  const mounting = hostStorageReady().then(() => {
    expect(sessionStorage.getItem(hostStorageKey(sessionStorage, 'termul.commandJournal'))).toBe(
      'pending-id-1'
    )
    consumed = true
  })
  await Promise.resolve()
  expect(consumed).toBe(false)
  expect(sessionStorage.getItem('troupe-host:A:termul.commandJournal')).toBeNull()
  release()
  await mounting
  expect(consumed).toBe(true)
  expect(sessionStorage.getItem('termul.commandJournal')).toBeNull()
  Object.defineProperty(navigator, 'locks', { configurable: true, value: locks })
})

it('key lookup never starts a lazy migration', () => {
  setActiveHostId('A')
  sessionStorage.setItem('termul.commandJournal', 'pending-id-1')
  expect(hostStorageKey(sessionStorage, 'termul.commandJournal')).toBe(
    'troupe-host:A:termul.commandJournal'
  )
  expect(sessionStorage.getItem('termul.commandJournal')).toBe('pending-id-1')
  expect(sessionStorage.getItem('troupe-host:A:termul.commandJournal')).toBeNull()
})

it('retains legacy cache and permits mount when copying exceeds quota', async () => {
  setActiveHostId('A')
  sessionStorage.setItem('termul.commandJournal', 'pending')
  const write = Storage.prototype.setItem
  const denied = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(function (key, value) {
    if (key === 'troupe-host:A:termul.commandJournal')
      throw new DOMException('quota', 'QuotaExceededError')
    write.call(this, key, value)
  })
  await expect(hostStorageReady()).resolves.toBeUndefined()
  expect(hostStorageKey(sessionStorage, 'termul.commandJournal')).toBe('termul.commandJournal')
  expect(sessionStorage.getItem('termul.commandJournal')).toBe('pending')
  expect(hostClientCanMount()).toBe(true)
  denied.mockRestore()
})

it('degrades a rejected migration lock without blocking mount', async () => {
  setActiveHostId('A')
  const locks = navigator.locks
  Object.defineProperty(navigator, 'locks', {
    configurable: true,
    value: {
      request: async () => {
        throw new Error('denied')
      }
    }
  })
  sessionStorage.setItem('termul.commandJournal', 'pending')
  await expect(hostStorageReady()).resolves.toBeUndefined()
  expect(sessionStorage.getItem('termul.commandJournal')).toBe('pending')
  expect(hostClientCanMount()).toBe(true)
  Object.defineProperty(navigator, 'locks', { configurable: true, value: locks })
})

it('requires a reload when first authentication arrives after local consumers mounted', () => {
  __resetHostAuthenticationForTesting()
  expect(hostClientCanMount()).toBe(true)
  expect(activateAuthenticatedHost('A')).toBe(false)
  expect(hostKey('cache')).toBe('cache')
})

it('does not migrate or mount while reloading and carries target through denied storage', async () => {
  __resetHostAuthenticationForTesting()
  setActiveHostId('A')
  sessionStorage.setItem('termul.commandJournal', 'pending')
  const original = window.location
  const assign = vi.fn()
  const reload = vi.fn()
  Object.defineProperty(window, 'location', {
    configurable: true,
    value: {
      href: 'https://app.test/?view=chat',
      assign,
      reload
    }
  })
  const denied = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
    throw new Error('denied')
  })
  try {
    switchHost('B')
    switchHost('B')
    await hostStorageReady()
    expect(assign).toHaveBeenCalledExactlyOnceWith('https://app.test/?view=chat&troupeHostId=B')
    expect(reload).not.toHaveBeenCalled()
    expect(hostClientCanMount()).toBe(false)
    expect(sessionStorage.getItem('termul.commandJournal')).toBe('pending')
    expect(sessionStorage.getItem('troupe-legacy-host')).toBeNull()
  } finally {
    denied.mockRestore()
    Object.defineProperty(window, 'location', { configurable: true, value: original })
  }
})
