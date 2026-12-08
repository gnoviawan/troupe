import { clearDeviceCredential } from './device-credential-store'
import { hostKey } from './host-context'
import { logFrontendError } from './log-api'
import { offlineChatCache } from './offline-chat-cache'
import { type SavedHostsStore, savedHostsStore } from './saved-hosts'

export const LOCAL_HOST_ID = 'local'
export const LOCAL_HOST_LABEL = 'This computer'
export const OFFLINE_SAVED_CHATS_LABEL = 'Offline - showing saved chats'

export interface OfflineCachedMessage {
  role: 'user' | 'assistant'
  content: string
}

export interface OfflineCachedChatSummary {
  chatId: string
  title: string
  updatedAt: number | null
  messageCount: number
  preview: string
  messages: OfflineCachedMessage[]
}

export interface RemoveHostDeps {
  hostsStore?: SavedHostsStore
  chatCache?: Pick<typeof offlineChatCache, 'deleteHost'>
  clearCredential?: (hostId: string) => Promise<void>
  localStorageRef?: Storage | null
  sessionStorageRef?: Storage | null
}

function defaultStorage(kind: 'localStorage' | 'sessionStorage'): Storage | null {
  try {
    return typeof window === 'undefined' ? null : window[kind]
  } catch {
    return null
  }
}

/**
 * Remove only the storage keys namespaced to `hostId` from localStorage and
 * sessionStorage. Never touches un-namespaced local data or other hosts' keys.
 */
export function clearHostNamespacedStorage(
  hostId: string,
  storages?: { local?: Storage | null; session?: Storage | null }
): void {
  if (!hostId || hostId === LOCAL_HOST_ID) return
  const prefix = hostKey('', hostId)
  const local = storages?.local !== undefined ? storages.local : defaultStorage('localStorage')
  const session =
    storages?.session !== undefined ? storages.session : defaultStorage('sessionStorage')

  for (const storage of [local, session]) {
    if (!storage) continue
    try {
      const keysToRemove: string[] = []
      for (let i = 0; i < storage.length; i += 1) {
        const key = storage.key(i)
        if (key?.startsWith(prefix)) keysToRemove.push(key)
      }
      for (const key of keysToRemove) storage.removeItem(key)
    } catch {
      // Storage may be unavailable in restricted contexts; continue cleanup.
    }
  }

  if (session) {
    try {
      if (session.getItem('troupe.activeHostId') === hostId) {
        session.removeItem('troupe.activeHostId')
      }
    } catch {
      // Ignore storage access failures.
    }
  }
}

/**
 * Remove a saved host record, its device credential, its cached offline chats,
 * and its namespaced web storage keys. Never removes `'local'` or touches
 * another host's records.
 */
export async function removeSavedHostData(
  hostId: string,
  deps: RemoveHostDeps = {}
): Promise<void> {
  if (!hostId || hostId === LOCAL_HOST_ID) return
  const store = deps.hostsStore ?? savedHostsStore()
  const cache = deps.chatCache ?? offlineChatCache
  const clearCred = deps.clearCredential ?? clearDeviceCredential

  await store.removeHost(hostId)
  await cache.deleteHost(hostId)
  try {
    await clearCred(hostId)
  } catch (error) {
    void logFrontendError({
      level: 'warn',
      source: 'host-management',
      message: `Failed to clear device credential while removing host: ${
        error instanceof Error ? error.message : String(error)
      }`
    })
  }
  clearHostNamespacedStorage(hostId, {
    local: 'localStorageRef' in deps ? deps.localStorageRef : undefined,
    session: 'sessionStorageRef' in deps ? deps.sessionStorageRef : undefined
  })
  void logFrontendError({
    level: 'info',
    source: 'host-management',
    message: 'Removed saved host and its local cache'
  })
}

function extractMessageText(value: unknown): string {
  if (typeof value === 'string') return value
  if (!Array.isArray(value)) return ''
  const parts: string[] = []
  for (const part of value) {
    if (part && typeof part === 'object' && 'text' in part && typeof part.text === 'string') {
      parts.push(part.text)
    }
  }
  return parts.join('\n').trim()
}

export function extractOfflineChatSummary(
  chatId: string,
  payload: unknown,
  accessed: number
): OfflineCachedChatSummary {
  const record = payload && typeof payload === 'object' ? (payload as Record<string, unknown>) : {}
  const metadata =
    record.metadata && typeof record.metadata === 'object'
      ? (record.metadata as Record<string, unknown>)
      : {}
  const rawTitle = typeof metadata.title === 'string' ? metadata.title.trim() : ''
  const updatedAt =
    typeof metadata.lastActivityAt === 'number' && Number.isFinite(metadata.lastActivityAt)
      ? metadata.lastActivityAt
      : typeof metadata.updatedAt === 'number' && Number.isFinite(metadata.updatedAt)
        ? metadata.updatedAt
        : Number.isFinite(accessed)
          ? accessed
          : null

  const messages: OfflineCachedMessage[] = []
  if (Array.isArray(record.messages)) {
    for (const item of record.messages) {
      if (!item || typeof item !== 'object') continue
      const msg = item as Record<string, unknown>
      const role = msg.role === 'user' || msg.role === 'assistant' ? msg.role : null
      if (!role) continue
      const content = extractMessageText(msg.content).trim()
      if (!content) continue
      messages.push({ role, content })
    }
  }

  const lastMessage = messages.at(-1)?.content ?? ''
  return {
    chatId,
    title: rawTitle || chatId,
    updatedAt,
    messageCount: messages.length,
    preview: lastMessage,
    messages
  }
}

export async function loadOfflineHostChats(
  hostId: string,
  cache: Pick<typeof offlineChatCache, 'listHost'> = offlineChatCache
): Promise<OfflineCachedChatSummary[]> {
  if (!hostId || hostId === LOCAL_HOST_ID) return []
  const rows = await cache.listHost(hostId)
  return rows.map((row) => extractOfflineChatSummary(row.chatId, row.payload, row.accessed))
}

/** Validate a pasted host or pairing URL before navigating to it. */
export function parseConnectHostUrl(raw: string): string | null {
  const trimmed = raw.trim()
  if (!trimmed) return null
  try {
    const parsed = new URL(trimmed)
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null
    if (parsed.username || parsed.password) return null
    return parsed.href
  } catch {
    return null
  }
}
