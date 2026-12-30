import { isTauriContext } from './tauri-context'

function restoredHostId(): string {
  if (isTauriContext()) return 'local'
  try {
    const carried = new URL(window.location.href).searchParams.get('troupeHostId')
    return carried ?? window.sessionStorage.getItem('troupe.activeHostId') ?? 'local'
  } catch {
    return 'local'
  }
}
let activeHostId = restoredHostId()
let authenticated = false
let reloadPending = false
let consumersMounted = false
let resolveAuthenticated: () => void
let ready = new Promise<void>((resolve) => {
  resolveAuthenticated = resolve
})
const never = new Promise<void>(() => {})
export function authenticatedHostReady(): Promise<void> {
  if (reloadPending) return never
  if (isTauriContext()) return Promise.resolve()
  if (authenticated || activeHostId === 'local') return Promise.resolve()
  return ready
}
export function activateAuthenticatedHost(id: string): boolean {
  if (reloadPending) return false
  if (authenticated) return id === activeHostId
  if (activeHostId !== id && (activeHostId !== 'local' || consumersMounted)) return false
  setActiveHostId(id)
  authenticated = true
  resolveAuthenticated()
  return true
}
export function switchHost(id: string): void {
  if (reloadPending) return
  reloadPending = true
  try {
    window.sessionStorage.setItem('troupe.activeHostId', id)
  } catch {
    const target = new URL(window.location.href)
    target.searchParams.set('troupeHostId', id)
    window.location.assign(target.href)
    return
  }
  const target = new URL(window.location.href)
  if (target.searchParams.has('troupeHostId')) {
    target.searchParams.delete('troupeHostId')
    window.history.replaceState(null, '', target.href)
  }
  window.location.reload()
}
export function hostClientCanMount(): boolean {
  if (reloadPending) return false
  consumersMounted = true
  return true
}

export function __resetHostAuthenticationForTesting(): void {
  authenticated = false
  reloadPending = false
  consumersMounted = false
  ready = new Promise<void>((resolve) => {
    resolveAuthenticated = resolve
  })
  setActiveHostId('local')
}

export function getActiveHostId(): string {
  return activeHostId
}

export function hostKey(key: string, hostId = activeHostId): string {
  return hostId === 'local' ? key : `troupe-host:${encodeURIComponent(hostId)}:${key}`
}

export function setActiveHostId(id: string): void {
  if (!id || id === activeHostId) return
  activeHostId = id
  try {
    if (id === 'local') window.sessionStorage.removeItem('troupe.activeHostId')
    else window.sessionStorage.setItem('troupe.activeHostId', id)
  } catch {
    /* Offline namespace selection still works for this page. */
  }
}

/** Migration is serialized across tabs; without Web Locks legacy data stays intact. */
export async function migrateHostStorage(
  storage: Storage,
  key: string,
  hostId = activeHostId
): Promise<void> {
  if (hostId === 'local' || typeof navigator === 'undefined' || !navigator.locks) return
  await navigator.locks.request('troupe-legacy-host-migration', () => {
    if (reloadPending) return
    const target = hostKey(key, hostId)
    const claim = 'troupe-legacy-host'
    const owner = storage.getItem(claim)
    if (owner !== null && owner !== hostId) return
    const legacy = storage.getItem(key)
    if (legacy === null) return
    storage.setItem(claim, hostId)
    if (storage.getItem(target) !== null) return
    storage.setItem(target, legacy)
    if (storage.getItem(target) === legacy && storage.getItem(key) === legacy)
      storage.removeItem(key)
  })
}

export function hostStorageKey(storage: Storage, key: string): string {
  const target = hostKey(key)
  try {
    if (
      storage.getItem(target) === null &&
      storage.getItem('troupe-legacy-host') === activeHostId &&
      storage.getItem(key) !== null
    )
      return key
  } catch {
    /* Consumers keep their memory fallback when storage is denied. */
  }
  return target
}

const LEGACY_EXACT_KEYS = new Set([
  'termul.commandJournal',
  'termul.web.focusedSessionId',
  'termul.changes-seen',
  'termul.automation-suggestion-snoozes',
  'termul.favoriteModels.v1'
])

function isLegacyHostKey(key: string | null): key is string {
  return (
    key !== null &&
    (key.startsWith('termul-store:') ||
      key.startsWith('acp/sessions/') ||
      LEGACY_EXACT_KEYS.has(key))
  )
}

/** Complete the cache inventory before importing modules that initialize stores. */
export async function hostStorageReady(): Promise<void> {
  if (
    reloadPending ||
    activeHostId === 'local' ||
    typeof navigator === 'undefined' ||
    !navigator.locks
  )
    return
  let hadFailure = false
  for (const getStorage of [() => window.localStorage, () => window.sessionStorage]) {
    let storage: Storage
    let keys: Array<string | null>
    try {
      storage = getStorage()
      keys = Array.from({ length: storage.length }, (_, i) => storage.key(i))
    } catch {
      hadFailure = true
      continue
    }
    for (const key of keys) {
      if (reloadPending) return
      if (!isLegacyHostKey(key)) continue
      try {
        await migrateHostStorage(storage, key)
      } catch {
        hadFailure = true
      }
    }
  }
  if (hadFailure) {
    void import('./log-api').then(({ logFrontendError }) =>
      logFrontendError({
        level: 'warn',
        source: 'host-context',
        message: 'Host cache migration unavailable; legacy data retained'
      })
    )
  }
}
