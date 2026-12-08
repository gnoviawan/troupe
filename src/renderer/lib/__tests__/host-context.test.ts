import { afterEach, describe, expect, it, vi } from 'vitest'
import { findUnresolvedCommand, openCommand } from '../command-journal'
import {
  __resetHostAuthenticationForTesting,
  activateAuthenticatedHost,
  getActiveHostId,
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
  const locks = navigator.locks
  let releaseFirst!: () => void
  const firstHold = new Promise<void>((resolve) => {
    releaseFirst = resolve
  })
  let requested = 0
  let active = 0
  let maxActive = 0
  let queue: Promise<void> = Promise.resolve()
  Object.defineProperty(navigator, 'locks', {
    configurable: true,
    value: {
      request: (_name: string, callback: () => void | Promise<void>) => {
        const ticket = ++requested
        const run = queue.then(async () => {
          active += 1
          maxActive = Math.max(maxActive, active)
          try {
            if (ticket === 1) await firstHold
            await callback()
          } finally {
            active -= 1
          }
        })
        queue = run.catch(() => {})
        return run
      }
    }
  })
  try {
    const first = migrateHostStorage(sessionStorage, 'cache', 'A')
    const second = migrateHostStorage(sessionStorage, 'cache', 'B')
    await Promise.resolve()
    expect(requested).toBe(2)
    expect(active).toBe(1)
    expect(sessionStorage.getItem('troupe-host:A:cache')).toBeNull()
    expect(sessionStorage.getItem('troupe-host:B:cache')).toBeNull()
    releaseFirst()
    await Promise.all([first, second])
    expect(maxActive).toBe(1)
    expect(sessionStorage.getItem('troupe-host:A:cache')).toBe('literal transcript')
    expect(sessionStorage.getItem('troupe-host:B:cache')).toBeNull()
    expect(sessionStorage.getItem('cache')).toBeNull()
    expect(sessionStorage.getItem('troupe-legacy-host')).toBe('A')
  } finally {
    Object.defineProperty(navigator, 'locks', { configurable: true, value: locks })
  }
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

it('rejects a different host after hostless local activation even before consumers mount', () => {
  __resetHostAuthenticationForTesting()
  expect(activateAuthenticatedHost('local')).toBe(true)
  expect(activateAuthenticatedHost('local')).toBe(true)
  expect(activateAuthenticatedHost('A')).toBe(false)
  expect(getActiveHostId()).toBe('local')
})

it('continues migrating remaining keys after QuotaExceededError on a preceding large key', async () => {
  const entries = new Map<string, string>([
    ['acp/sessions/large', 'x'.repeat(64_000)],
    ['termul.commandJournal', '[{"commandId":"cmd-1"}]'],
    ['termul.web.focusedSessionId', 'chat-1']
  ])
  const fakeStorage: Storage = {
    get length() {
      return entries.size
    },
    clear() {
      entries.clear()
    },
    getItem(key: string) {
      return entries.get(key) ?? null
    },
    key(index: number) {
      return [...entries.keys()][index] ?? null
    },
    removeItem(key: string) {
      entries.delete(key)
    },
    setItem(key: string, value: string) {
      if (key === 'troupe-host:A:acp/sessions/large') {
        throw new DOMException('quota exceeded', 'QuotaExceededError')
      }
      entries.set(key, value)
    }
  }
  const originalSession = Object.getOwnPropertyDescriptor(window, 'sessionStorage')
  Object.defineProperty(window, 'sessionStorage', { configurable: true, value: fakeStorage })
  localStorage.clear()
  try {
    setActiveHostId('A')
    await expect(hostStorageReady()).resolves.toBeUndefined()
    expect(fakeStorage.getItem('troupe-host:A:termul.commandJournal')).toBe(
      '[{"commandId":"cmd-1"}]'
    )
    expect(fakeStorage.getItem('termul.commandJournal')).toBeNull()
    expect(hostStorageKey(fakeStorage, 'termul.commandJournal')).toBe(
      'troupe-host:A:termul.commandJournal'
    )
    expect(fakeStorage.getItem('troupe-host:A:termul.web.focusedSessionId')).toBe('chat-1')
    expect(fakeStorage.getItem('termul.web.focusedSessionId')).toBeNull()
    expect(hostStorageKey(fakeStorage, 'termul.web.focusedSessionId')).toBe(
      'troupe-host:A:termul.web.focusedSessionId'
    )
    expect(fakeStorage.getItem('troupe-host:A:acp/sessions/large')).toBeNull()
    expect(fakeStorage.getItem('acp/sessions/large')).toBe('x'.repeat(64_000))
    expect(hostStorageKey(fakeStorage, 'acp/sessions/large')).toBe('acp/sessions/large')
    expect(hostStorageKey(fakeStorage, 'termul.favoriteModels.v1')).toBe(
      'troupe-host:A:termul.favoriteModels.v1'
    )
  } finally {
    if (originalSession) Object.defineProperty(window, 'sessionStorage', originalSession)
  }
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
