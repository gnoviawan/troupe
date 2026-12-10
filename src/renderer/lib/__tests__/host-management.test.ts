import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { type SessionPayload, setCachedSessionPayload } from '../acp-history-persistence'
import { __resetHostAuthenticationForTesting, hostKey, setActiveHostId } from '../host-context'
import {
  clearHostNamespacedStorage,
  extractOfflineChatSummary,
  HostRemovalError,
  LOCAL_HOST_ID,
  loadOfflineHostChats,
  parseConnectHostUrl,
  removeSavedHostData
} from '../host-management'
import {
  createOfflineChatCache,
  type OfflineChat,
  type OfflineChatBackend,
  offlineChatCache
} from '../offline-chat-cache'
import { createSavedHostStore, type SavedHost, type SavedHostsBackend } from '../saved-hosts'

vi.mock('../log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

function memoryHosts(): SavedHostsBackend {
  const map = new Map<string, SavedHost>()
  return {
    async getAll() {
      return [...map.values()].map((h) => JSON.parse(JSON.stringify(h)) as SavedHost)
    },
    async put(host) {
      map.set(host.id, JSON.parse(JSON.stringify(host)) as SavedHost)
    },
    async delete(id) {
      map.delete(id)
    },
    async clear() {
      map.clear()
    }
  }
}

function memoryChats(): OfflineChatBackend {
  const rows = new Map<string, OfflineChat>()
  return {
    all: async () => [...rows.values()],
    put: async (row) => {
      rows.set(`${row.hostId}/${row.chatId}`, row)
    },
    delete: async (hostId, chatId) => {
      rows.delete(`${hostId}/${chatId}`)
    }
  }
}

function makeRealSessionPayload(id: string, title: string, lastActivityAt: number): SessionPayload {
  return {
    metadata: {
      id,
      projectId: 'proj-1',
      agentId: 'claude',
      title,
      createdAt: lastActivityAt - 60_000,
      lastActivityAt
    },
    messages: [
      {
        id: 'm-1',
        role: 'user',
        blocks: [{ type: 'text', text: 'Run vitest on the host switcher' }],
        streaming: false,
        timestamp: lastActivityAt - 30_000
      },
      {
        id: 'm-thought',
        role: 'thought',
        blocks: [{ type: 'text', text: 'Internal reasoning should stay hidden' }],
        streaming: false,
        timestamp: lastActivityAt - 20_000
      },
      {
        id: 'm-handoff',
        role: 'user',
        blocks: [{ type: 'text', text: 'Handoff summary' }],
        streaming: false,
        timestamp: lastActivityAt - 15_000,
        handoffBoundary: true
      },
      {
        id: 'm-2',
        role: 'agent',
        blocks: [
          { type: 'text', text: 'All 12 tests passed.' },
          { type: 'resource_link', name: 'HostSwitcher.test.tsx' }
        ],
        streaming: false,
        timestamp: lastActivityAt
      }
    ]
  }
}

beforeEach(() => {
  localStorage.clear()
  sessionStorage.clear()
  __resetHostAuthenticationForTesting()
})

afterEach(async () => {
  localStorage.clear()
  sessionStorage.clear()
  __resetHostAuthenticationForTesting()
  await offlineChatCache.deleteHost('host-real-cache').catch(() => {})
})

describe('host-management', () => {
  it('removes only the target host record, cached chats, credential, and namespaced storage', async () => {
    const hostsStore = createSavedHostStore(memoryHosts())
    const chatCache = createOfflineChatCache(async () => memoryChats())
    const creds = new Map<string, string>([
      ['host-1', 'secret-1'],
      ['host-2', 'secret-2']
    ])

    await hostsStore.upsertHost(
      { id: 'host-1', displayName: 'One', publicSpki: 'spki-1', generation: 1 },
      [],
      1_000
    )
    await hostsStore.upsertHost(
      { id: 'host-2', displayName: 'Two', publicSpki: 'spki-2', generation: 1 },
      [],
      1_000
    )
    await chatCache.put('host-1', 'c1', makeRealSessionPayload('c1', 'Chat 1', 1_000))
    await chatCache.put('host-2', 'c1', makeRealSessionPayload('c1', 'Chat 2', 1_000))

    localStorage.setItem('unscoped-local-key', 'keep-local')
    localStorage.setItem(hostKey('termul-store:prefs', 'host-1'), 'h1-prefs')
    localStorage.setItem(hostKey('termul-store:prefs', 'host-2'), 'h2-prefs')
    sessionStorage.setItem(hostKey('termul.commandJournal', 'host-1'), 'h1-journal')
    sessionStorage.setItem(hostKey('termul.commandJournal', 'host-2'), 'h2-journal')
    sessionStorage.setItem('troupe.activeHostId', 'host-1')

    await removeSavedHostData('host-1', {
      hostsStore,
      chatCache,
      clearCredential: async (id) => {
        creds.delete(id)
      }
    })

    expect(await hostsStore.getHost('host-1', 1_000)).toBeNull()
    expect(await chatCache.listHost('host-1')).toEqual([])
    expect(creds.has('host-1')).toBe(false)
    expect(localStorage.getItem(hostKey('termul-store:prefs', 'host-1'))).toBeNull()
    expect(sessionStorage.getItem(hostKey('termul.commandJournal', 'host-1'))).toBeNull()
    expect(sessionStorage.getItem('troupe.activeHostId')).toBeNull()

    // Local and other host data remain completely intact.
    expect(localStorage.getItem('unscoped-local-key')).toBe('keep-local')
    expect((await hostsStore.getHost('host-2', 1_000))?.displayName).toBe('Two')
    expect((await loadOfflineHostChats('host-2', chatCache)).map((c) => c.title)).toEqual([
      'Chat 2'
    ])
    expect(creds.get('host-2')).toBe('secret-2')
    expect(localStorage.getItem(hostKey('termul-store:prefs', 'host-2'))).toBe('h2-prefs')
    expect(sessionStorage.getItem(hostKey('termul.commandJournal', 'host-2'))).toBe('h2-journal')
  })

  it('keeps the host record and throws HostRemovalError when cache, credential, or storage deletion fails', async () => {
    const hostsStore = createSavedHostStore(memoryHosts())
    await hostsStore.upsertHost(
      { id: 'host-1', displayName: 'One', publicSpki: 'spki-1', generation: 1 },
      [],
      1_000
    )

    // 1. Failing chat cache deletion preserves the host record and credential.
    const failingBackend = memoryChats()
    const failingCache = createOfflineChatCache(async () => ({
      ...failingBackend,
      delete: async () => {
        throw new Error('IDB transaction blocked')
      }
    }))
    await failingCache.put('host-1', 'c1', makeRealSessionPayload('c1', 'Saved', 1_000))
    const clearCred = vi.fn(async () => {})

    await expect(
      removeSavedHostData('host-1', {
        hostsStore,
        chatCache: failingCache,
        clearCredential: clearCred
      })
    ).rejects.toMatchObject({ name: 'HostRemovalError', step: 'chats' })
    expect(clearCred).not.toHaveBeenCalled()
    expect((await hostsStore.getHost('host-1', 1_000))?.displayName).toBe('One')

    // 2. Failing credential deletion preserves the host record.
    const workingCache = createOfflineChatCache(async () => memoryChats())
    await expect(
      removeSavedHostData('host-1', {
        hostsStore,
        chatCache: workingCache,
        clearCredential: async () => {
          throw new Error('key store locked')
        }
      })
    ).rejects.toMatchObject({ name: 'HostRemovalError', step: 'credential' })
    expect((await hostsStore.getHost('host-1', 1_000))?.displayName).toBe('One')

    // 3. Failing storage deletion preserves the host record.
    const throwingStorage: Storage = {
      length: 1,
      clear: () => {},
      getItem: () => 'v',
      key: () => hostKey('termul-store:prefs', 'host-1'),
      setItem: () => {},
      removeItem: () => {
        throw new Error('storage locked')
      }
    }
    await expect(
      removeSavedHostData('host-1', {
        hostsStore,
        chatCache: workingCache,
        clearCredential: async () => {},
        localStorageRef: throwingStorage,
        sessionStorageRef: null
      })
    ).rejects.toBeInstanceOf(HostRemovalError)
    expect((await hostsStore.getHost('host-1', 1_000))?.displayName).toBe('One')
  })

  it('never removes local host data', async () => {
    const hostsStore = createSavedHostStore(memoryHosts())
    const chatCache = createOfflineChatCache(async () => memoryChats())
    const clearCredential = vi.fn(async () => {})
    localStorage.setItem('termul-store:prefs', 'local-prefs')

    await removeSavedHostData(LOCAL_HOST_ID, { hostsStore, chatCache, clearCredential })
    clearHostNamespacedStorage(LOCAL_HOST_ID)

    expect(clearCredential).not.toHaveBeenCalled()
    expect(localStorage.getItem('termul-store:prefs')).toBe('local-prefs')
  })

  it('validates pasted pairing and host URLs literally', () => {
    expect(parseConnectHostUrl('https://studio.example.com/#pair=abc&host=h1&key=k1')).toBe(
      'https://studio.example.com/#pair=abc&host=h1&key=k1'
    )
    expect(parseConnectHostUrl('http://192.168.1.42:8080')).toBe('http://192.168.1.42:8080/')
    expect(parseConnectHostUrl('javascript:alert(1)')).toBeNull()
    expect(parseConnectHostUrl('https://user:pass@example.com')).toBeNull()
    expect(parseConnectHostUrl('   ')).toBeNull()
  })

  it('decodes real SessionPayload messages written by setCachedSessionPayload (role agent + blocks)', async () => {
    setActiveHostId('host-real-cache')
    const realPayload = makeRealSessionPayload('chat-9', 'Fix tests', 5_000)

    // Write through the real persistence cache writer, not a synthetic shape.
    setCachedSessionPayload('chat-9', realPayload)

    // Wait for the queued write to land in offlineChatCache, then read back via loadOfflineHostChats.
    const chats = await vi.waitFor(async () => {
      const list = await loadOfflineHostChats('host-real-cache', offlineChatCache)
      expect(list).toHaveLength(1)
      return list
    })

    expect(chats[0]).toEqual({
      chatId: 'chat-9',
      title: 'Fix tests',
      updatedAt: 5_000,
      messageCount: 2,
      preview: 'All 12 tests passed.\nHostSwitcher.test.tsx',
      messages: [
        { role: 'user', content: 'Run vitest on the host switcher' },
        { role: 'agent', content: 'All 12 tests passed.\nHostSwitcher.test.tsx' }
      ]
    })

    const fallback = extractOfflineChatSummary('chat-empty', {}, 2_000)
    expect(fallback.title).toBe('chat-empty')
    expect(fallback.updatedAt).toBe(2_000)
    expect(fallback.messages).toEqual([])
  })

  it('still attempts durable chat deletion after entering memory-only fallback', async () => {
    const hostsStore = createSavedHostStore(memoryHosts())
    await hostsStore.upsertHost(
      { id: 'host-1', displayName: 'One', publicSpki: 'spki-1', generation: 1 },
      [],
      1_000
    )

    const underlying = memoryChats()
    let failWrites = false
    let failDeletes = false
    const flakyCache = createOfflineChatCache(async () => ({
      all: () => underlying.all(),
      put: async (row) => {
        if (failWrites) throw new Error('transient idb write failure')
        return underlying.put(row)
      },
      delete: async (hostId, chatId) => {
        if (failDeletes) throw new Error('idb locked during delete')
        return underlying.delete(hostId, chatId)
      }
    }))

    // First write lands durably; second write triggers memory-only fallback.
    await flakyCache.put('host-1', 'c1', makeRealSessionPayload('c1', 'Durable chat', 1_000))
    failWrites = true
    await flakyCache.put('host-1', 'c2', makeRealSessionPayload('c2', 'Transient chat', 2_000))

    // Removal must still attempt durable deletion and surface failure instead of skipping it.
    failDeletes = true
    await expect(
      removeSavedHostData('host-1', {
        hostsStore,
        chatCache: flakyCache,
        clearCredential: async () => {}
      })
    ).rejects.toMatchObject({ name: 'HostRemovalError', step: 'chats' })
    expect((await hostsStore.getHost('host-1', 1_000))?.displayName).toBe('One')
    expect((await underlying.all()).some((r) => r.hostId === 'host-1')).toBe(true)
  })
})
