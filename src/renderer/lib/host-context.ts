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

export function hostStorageKey(_storage: Storage, key: string): string {
  return hostKey(key)
}

/** Complete the cache inventory before importing modules that initialize stores. */
export async function hostStorageReady(): Promise<void> {
  if (activeHostId === 'local' || typeof navigator === 'undefined' || !navigator.locks) return
  for (const storage of [window.localStorage, window.sessionStorage]) {
    const keys = Array.from({ length: storage.length }, (_, i) => storage.key(i))
    for (const key of keys) {
      if (
        key &&
        (key.startsWith('termul-store:') ||
          key.startsWith('acp/sessions/') ||
          [
            'termul.commandJournal',
            'termul.web.focusedSessionId',
            'termul.changes-seen',
            'termul.automation-suggestion-snoozes',
            'termul.favoriteModels.v1'
          ].includes(key))
      )
        await migrateHostStorage(storage, key)
    }
  }
}
