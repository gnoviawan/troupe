import { hostKey } from './host-context'

export const PUSH_SUBSCRIPTIONS_STORAGE_KEY = 'troupe.push.subscriptions'
/** Legacy single-record key kept only for reading/migrating records with an explicit hostId. */
export const PUSH_SUBSCRIPTION_STORAGE_KEY = 'troupe.push.subscription'
export const PUSH_HIDE_CONTENT_STORAGE_KEY = 'troupe.push.hideContent'

export interface PushStorage {
  getItem(key: string): string | null
  setItem(key: string, value: string): void
  removeItem(key: string): void
}

export interface StoredPushSubscription {
  hostId: string
  id: string
  endpoint: string
  hideContent: boolean
}

function parseStoredRecord(value: unknown, fallbackHostId?: string): StoredPushSubscription | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null
  const record = value as Partial<StoredPushSubscription>
  const hostId =
    typeof record.hostId === 'string' && record.hostId.length > 0
      ? record.hostId
      : fallbackHostId && fallbackHostId.length > 0
        ? fallbackHostId
        : null
  if (
    !hostId ||
    typeof record.id !== 'string' ||
    !record.id ||
    typeof record.endpoint !== 'string' ||
    !record.endpoint
  ) {
    return null
  }
  return {
    hostId,
    id: record.id,
    endpoint: record.endpoint,
    hideContent: typeof record.hideContent === 'boolean' ? record.hideContent : true
  }
}

function readLegacyRecord(
  storage: PushStorage | null
): { hostId: string | null; id: string; endpoint: string; hideContent: boolean } | null {
  if (!storage) return null
  try {
    const raw = storage.getItem(PUSH_SUBSCRIPTION_STORAGE_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<StoredPushSubscription>
    if (
      typeof parsed.id !== 'string' ||
      !parsed.id ||
      typeof parsed.endpoint !== 'string' ||
      !parsed.endpoint
    ) {
      return null
    }
    return {
      hostId: typeof parsed.hostId === 'string' && parsed.hostId.length > 0 ? parsed.hostId : null,
      id: parsed.id,
      endpoint: parsed.endpoint,
      hideContent: typeof parsed.hideContent === 'boolean' ? parsed.hideContent : true
    }
  } catch {
    return null
  }
}

export function readStoredSubscriptionMap(
  storage: PushStorage | null
): Record<string, StoredPushSubscription> {
  const result: Record<string, StoredPushSubscription> = {}
  if (!storage) return result
  try {
    const raw = storage.getItem(PUSH_SUBSCRIPTIONS_STORAGE_KEY)
    if (raw) {
      const parsed = JSON.parse(raw) as Record<string, unknown>
      if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
        for (const [key, value] of Object.entries(parsed)) {
          const entry = parseStoredRecord(value, key)
          if (entry && entry.hostId === key) {
            result[key] = entry
          }
        }
      }
    }
  } catch {
    // Corrupted map — fall through to legacy check if attributed.
  }
  const legacy = readLegacyRecord(storage)
  if (legacy?.hostId && !result[legacy.hostId]) {
    result[legacy.hostId] = {
      hostId: legacy.hostId,
      id: legacy.id,
      endpoint: legacy.endpoint,
      hideContent: legacy.hideContent
    }
  }
  return result
}

export function readStoredSubscriptionForHost(
  storage: PushStorage | null,
  hostId: string | null
): StoredPushSubscription | null {
  if (!storage || !hostId) return null
  return readStoredSubscriptionMap(storage)[hostId] ?? null
}

export function writeStoredSubscription(
  storage: PushStorage | null,
  record: StoredPushSubscription
): void {
  if (!storage) return
  try {
    const map = readStoredSubscriptionMap(storage)
    map[record.hostId] = record
    storage.setItem(PUSH_SUBSCRIPTIONS_STORAGE_KEY, JSON.stringify(map))
    const legacy = readLegacyRecord(storage)
    if (legacy?.hostId === record.hostId) {
      storage.removeItem(PUSH_SUBSCRIPTION_STORAGE_KEY)
    }
  } catch {
    // Private mode / quota exceeded; live state still updates.
  }
}

export function clearStoredSubscriptionForHost(storage: PushStorage | null, hostId: string): void {
  if (!storage || !hostId) return
  try {
    const map = readStoredSubscriptionMap(storage)
    delete map[hostId]
    if (Object.keys(map).length === 0) {
      storage.removeItem(PUSH_SUBSCRIPTIONS_STORAGE_KEY)
    } else {
      storage.setItem(PUSH_SUBSCRIPTIONS_STORAGE_KEY, JSON.stringify(map))
    }
    const legacy = readLegacyRecord(storage)
    if (legacy?.hostId === hostId) {
      storage.removeItem(PUSH_SUBSCRIPTION_STORAGE_KEY)
    }
  } catch {
    // Ignore storage removal errors.
  }
}

export function hasOtherEndpointOwner(
  storage: PushStorage | null,
  excludeHostId: string,
  endpoint: string
): boolean {
  if (!storage || !endpoint) return false
  const map = readStoredSubscriptionMap(storage)
  for (const entry of Object.values(map)) {
    if (entry.hostId !== excludeHostId && entry.endpoint === endpoint) {
      return true
    }
  }
  // An unattributed legacy record on this origin may belong to another host; do
  // not destroy its shared browser PushSubscription when unsubscribing hostId.
  const legacy = readLegacyRecord(storage)
  if (legacy && legacy.hostId === null && legacy.endpoint === endpoint) {
    return true
  }
  return false
}

export function hideContentStorageKey(hostId: string | null): string {
  return hostId ? hostKey(PUSH_HIDE_CONTENT_STORAGE_KEY, hostId) : PUSH_HIDE_CONTENT_STORAGE_KEY
}
