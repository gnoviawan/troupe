import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { hostKey } from '../host-context'
import {
  clearHostNamespacedStorage,
  extractOfflineChatSummary,
  LOCAL_HOST_ID,
  loadOfflineHostChats,
  parseConnectHostUrl,
  removeSavedHostData
} from '../host-management'
import {
  createOfflineChatCache,
  type OfflineChat,
  type OfflineChatBackend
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

beforeEach(() => {
  localStorage.clear()
  sessionStorage.clear()
})

afterEach(() => {
  localStorage.clear()
  sessionStorage.clear()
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
    await chatCache.put('host-1', 'c1', { metadata: { id: 'c1', title: 'Chat 1' }, messages: [] })
    await chatCache.put('host-2', 'c1', { metadata: { id: 'c1', title: 'Chat 2' }, messages: [] })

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

  it('extracts chat titles, messages, and fallbacks from cached payloads', () => {
    const summary = extractOfflineChatSummary(
      'chat-9',
      {
        metadata: { id: 'chat-9', title: 'Fix tests', lastActivityAt: 5_000 },
        messages: [
          { role: 'user', content: 'Run vitest' },
          { role: 'assistant', content: [{ text: 'All 12 tests passed.' }] }
        ]
      },
      1_000
    )
    expect(summary).toEqual({
      chatId: 'chat-9',
      title: 'Fix tests',
      updatedAt: 5_000,
      messageCount: 2,
      preview: 'All 12 tests passed.',
      messages: [
        { role: 'user', content: 'Run vitest' },
        { role: 'assistant', content: 'All 12 tests passed.' }
      ]
    })

    const fallback = extractOfflineChatSummary('chat-empty', {}, 2_000)
    expect(fallback.title).toBe('chat-empty')
    expect(fallback.updatedAt).toBe(2_000)
    expect(fallback.messages).toEqual([])
  })
})
