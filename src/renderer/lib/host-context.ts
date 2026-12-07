function restoredHostId(): string {
  try {
    return window.sessionStorage.getItem('troupe.activeHostId') ?? 'local'
  } catch {
    return 'local'
  }
}
let activeHostId = restoredHostId()
let authenticated = false
let reloadPending = false
let resolveAuthenticated: () => void
let ready = new Promise<void>((resolve) => {
  resolveAuthenticated = resolve
})
export function authenticatedHostReady(): Promise<void> {
  return ready
}
export function activateAuthenticatedHost(id: string): boolean {
  if (reloadPending || (activeHostId !== 'local' && activeHostId !== id)) return false
  if (!authenticated) {
    setActiveHostId(id)
    authenticated = true
    resolveAuthenticated()
  }
  return true
}
export function switchHost(id: string): void {
  if (reloadPending) return
  reloadPending = true
  try {
    window.sessionStorage.setItem('troupe.activeHostId', id)
  } catch {
    /* Reload still isolates live state. */
  }
  window.location.reload()
}
export function __resetHostAuthenticationForTesting(): void {
  authenticated = false
  reloadPending = false
  ready = new Promise<void>((resolve) => {
    resolveAuthenticated = resolve
  })
  setActiveHostId('local')
}
const listeners = new Set<() => void>()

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
  for (const listener of listeners) listener()
}

export function onHostChange(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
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
  if (target !== key) {
    void migrateHostStorage(storage, key).catch(() => {
      void import('./log-api').then(({ logFrontendError }) =>
        logFrontendError({
          level: 'warn',
          source: 'host-context',
          message: 'Host cache migration failed; legacy data retained for retry'
        })
      )
    })
  }
  try {
    if (
      storage.getItem(target) === null &&
      storage.getItem('troupe-legacy-host') === activeHostId &&
      storage.getItem(key) !== null
    )
      return key
  } catch {
    // Callers retain their memory fallback when storage cannot be read.
  }
  return target
}
