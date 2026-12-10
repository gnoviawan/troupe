import { hostKey } from './host-context'

export const PUSH_SUBSCRIPTIONS_STORAGE_KEY = 'troupe.push.subscriptions'
/** Legacy single-record key kept only for reading/migrating records with an explicit hostId. */
export const PUSH_SUBSCRIPTION_STORAGE_KEY = 'troupe.push.subscription'
export const PUSH_HIDE_CONTENT_STORAGE_KEY = 'troupe.push.hideContent'
/** Persisted before step (a) of a cross-host move so reload mid-move can recover. */
export const PUSH_MOVE_STORAGE_KEY = 'troupe.push.moveInProgress'
/** Persisted when both move and rollback fail so both hosts show off + honest notice. */
export const PUSH_BOTH_OFF_STORAGE_KEY = 'troupe.push.bothOffHosts'

export interface PushMoveInProgress {
  newHostId: string
  newHostName: string
  newHideContent: boolean
  oldHostId: string
  oldHostName: string
  oldSubscriptionId: string
  oldEndpoint: string
  oldPublicKey?: string
  oldHideContent: boolean
  oldWasUnattributedLegacy?: boolean
}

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
  /** Normalized URL-safe base64 VAPID public key bound to this subscription. */
  publicKey?: string
  /** Cached display name for this host when subscribed (fallback if saved-hosts lookup misses). */
  hostName?: string
  /** Set when another host on this browser origin replaced the PushManager subscription. */
  supersededByHostId?: string
  supersededByHostName?: string
}

function optionalNonEmptyString(value: unknown): string | undefined {
  return typeof value === 'string' && value.length > 0 ? value : undefined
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
  const publicKey = optionalNonEmptyString(record.publicKey)
  const hostName = optionalNonEmptyString(record.hostName)
  const supersededByHostId = optionalNonEmptyString(record.supersededByHostId)
  const supersededByHostName = optionalNonEmptyString(record.supersededByHostName)
  return {
    hostId,
    id: record.id,
    endpoint: record.endpoint,
    hideContent: typeof record.hideContent === 'boolean' ? record.hideContent : true,
    ...(publicKey ? { publicKey } : {}),
    ...(hostName ? { hostName } : {}),
    ...(supersededByHostId ? { supersededByHostId } : {}),
    ...(supersededByHostName ? { supersededByHostName } : {})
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

export interface OtherEndpointOwners {
  owners: StoredPushSubscription[]
  hasUnattributedLegacy: boolean
}

export function findOtherActiveEndpointOwners(
  storage: PushStorage | null,
  excludeHostId: string,
  endpoint: string
): OtherEndpointOwners {
  if (!storage || !endpoint) return { owners: [], hasUnattributedLegacy: false }
  const map = readStoredSubscriptionMap(storage)
  const owners: StoredPushSubscription[] = []
  for (const entry of Object.values(map)) {
    if (
      entry.hostId !== excludeHostId &&
      !entry.supersededByHostId &&
      entry.endpoint === endpoint
    ) {
      owners.push(entry)
    }
  }
  const legacy = readLegacyRecord(storage)
  const hasUnattributedLegacy = Boolean(
    legacy && legacy.hostId === null && legacy.endpoint === endpoint
  )
  return { owners, hasUnattributedLegacy }
}

export function hasOtherEndpointOwner(
  storage: PushStorage | null,
  excludeHostId: string,
  endpoint: string
): boolean {
  const { owners, hasUnattributedLegacy } = findOtherActiveEndpointOwners(
    storage,
    excludeHostId,
    endpoint
  )
  return owners.length > 0 || hasUnattributedLegacy
}

/**
 * Mark active local records on `oldEndpoint` (owned by other hosts) as
 * superseded by `newHostId`, and remove any unattributed legacy record for that
 * dead endpoint. Their remote hosts prune the revoked endpoint on 410 Gone.
 */
export function markEndpointOwnersSuperseded(
  storage: PushStorage | null,
  newHostId: string,
  newHostName: string,
  oldEndpoint: string
): string[] {
  if (!storage || !newHostId || !oldEndpoint) return []
  const supersededHostIds: string[] = []
  try {
    const map = readStoredSubscriptionMap(storage)
    let changed = false
    for (const entry of Object.values(map)) {
      if (
        entry.hostId !== newHostId &&
        !entry.supersededByHostId &&
        entry.endpoint === oldEndpoint
      ) {
        map[entry.hostId] = {
          ...entry,
          supersededByHostId: newHostId,
          supersededByHostName: newHostName
        }
        supersededHostIds.push(entry.hostId)
        changed = true
      }
    }
    if (changed) {
      storage.setItem(PUSH_SUBSCRIPTIONS_STORAGE_KEY, JSON.stringify(map))
    }
    const legacy = readLegacyRecord(storage)
    if (legacy && legacy.hostId === null && legacy.endpoint === oldEndpoint) {
      storage.removeItem(PUSH_SUBSCRIPTION_STORAGE_KEY)
    }
  } catch {
    // Ignore storage update errors; browser subscription was already replaced.
  }
  return supersededHostIds
}

export function clearUnattributedLegacyIfEndpoint(
  storage: PushStorage | null,
  endpoint: string
): void {
  if (!storage || !endpoint) return
  try {
    const legacy = readLegacyRecord(storage)
    if (legacy && legacy.hostId === null && legacy.endpoint === endpoint) {
      storage.removeItem(PUSH_SUBSCRIPTION_STORAGE_KEY)
    }
  } catch {
    // Ignore storage removal errors.
  }
}

export function readPushMoveInProgress(storage: PushStorage | null): PushMoveInProgress | null {
  if (!storage) return null
  try {
    const raw = storage.getItem(PUSH_MOVE_STORAGE_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<PushMoveInProgress>
    if (
      !parsed ||
      typeof parsed !== 'object' ||
      typeof parsed.newHostId !== 'string' ||
      !parsed.newHostId ||
      typeof parsed.newHostName !== 'string' ||
      !parsed.newHostName ||
      typeof parsed.oldHostId !== 'string' ||
      typeof parsed.oldHostName !== 'string' ||
      !parsed.oldHostName ||
      typeof parsed.oldEndpoint !== 'string' ||
      !parsed.oldEndpoint
    ) {
      return null
    }
    const oldPublicKey = optionalNonEmptyString(parsed.oldPublicKey)
    return {
      newHostId: parsed.newHostId,
      newHostName: parsed.newHostName,
      newHideContent: typeof parsed.newHideContent === 'boolean' ? parsed.newHideContent : true,
      oldHostId: parsed.oldHostId,
      oldHostName: parsed.oldHostName,
      oldSubscriptionId:
        typeof parsed.oldSubscriptionId === 'string' ? parsed.oldSubscriptionId : '',
      oldEndpoint: parsed.oldEndpoint,
      ...(oldPublicKey ? { oldPublicKey } : {}),
      oldHideContent: typeof parsed.oldHideContent === 'boolean' ? parsed.oldHideContent : true,
      ...(parsed.oldWasUnattributedLegacy === true ? { oldWasUnattributedLegacy: true } : {})
    }
  } catch {
    return null
  }
}

export function writePushMoveInProgress(
  storage: PushStorage | null,
  move: PushMoveInProgress
): void {
  if (!storage) return
  try {
    storage.setItem(PUSH_MOVE_STORAGE_KEY, JSON.stringify(move))
  } catch {
    // Private mode / quota exceeded; live recovery still runs in this session.
  }
}

export function clearPushMoveInProgress(storage: PushStorage | null): void {
  if (!storage) return
  try {
    storage.removeItem(PUSH_MOVE_STORAGE_KEY)
  } catch {
    // Ignore storage removal errors.
  }
}

export function hasPushBothOffNotice(storage: PushStorage | null, hostId: string | null): boolean {
  if (!storage || !hostId) return false
  try {
    const raw = storage.getItem(PUSH_BOTH_OFF_STORAGE_KEY)
    if (!raw) return false
    const parsed = JSON.parse(raw) as unknown
    return Array.isArray(parsed) && parsed.some((id) => id === hostId)
  } catch {
    return false
  }
}

export function writePushBothOffNotice(storage: PushStorage | null, hostIds: string[]): void {
  if (!storage) return
  const unique = [...new Set(hostIds.filter((id) => typeof id === 'string' && id.length > 0))]
  if (unique.length === 0) return
  try {
    storage.setItem(PUSH_BOTH_OFF_STORAGE_KEY, JSON.stringify(unique))
  } catch {
    // Ignore storage write errors.
  }
}

export function clearPushBothOffNotice(storage: PushStorage | null): void {
  if (!storage) return
  try {
    storage.removeItem(PUSH_BOTH_OFF_STORAGE_KEY)
  } catch {
    // Ignore storage removal errors.
  }
}

export function hideContentStorageKey(hostId: string | null): string {
  return hostId ? hostKey(PUSH_HIDE_CONTENT_STORAGE_KEY, hostId) : PUSH_HIDE_CONTENT_STORAGE_KEY
}
