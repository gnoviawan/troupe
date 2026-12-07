function restoredHostId(): string {
  try {
    return window.sessionStorage.getItem('troupe.activeHostId') ?? 'local'
  } catch {
    return 'local'
  }
}
let activeHostId = restoredHostId()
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
  if (id !== 'local' && typeof window !== 'undefined') {
    for (const kind of ['localStorage', 'sessionStorage'] as const) {
      try {
        const storage = window[kind]
        if (storage.getItem('troupe-legacy-host') === null)
          storage.setItem('troupe-legacy-host', id)
      } catch {
        /* Storage may be disabled; memory namespaces remain available. */
      }
    }
  }
  for (const listener of listeners) listener()
}

export function onHostChange(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

/** Claim legacy data before copying: a failed copy can only be retried by its owner. */
export function hostStorageKey(storage: Storage, key: string): string {
  const target = hostKey(key)
  if (target === key) return key
  const claim = 'troupe-legacy-host'
  try {
    const owner = storage.getItem(claim)
    if (owner !== null && owner !== activeHostId) return target
    storage.setItem(claim, activeHostId)
    const legacy = storage.getItem(key)
    if (legacy !== null) {
      if (storage.getItem(target) === null) storage.setItem(target, legacy)
      storage.removeItem(key)
    }
  } catch {
    void import('./log-api').then(({ logFrontendError }) =>
      logFrontendError({
        level: 'warn',
        source: 'host-context',
        message: 'Host cache migration failed; legacy data retained for retry'
      })
    )
  }
  return target
}
