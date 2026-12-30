/**
 * Single source of truth for the stored Troupe Connect session.
 *
 * Zero runtime imports: `active-remote-route.ts` (a leaf below `ipc/http.ts`)
 * and `web-auth-gate.ts` read it as well as `client.ts`, so every reader sees
 * the same session even when localStorage refuses the write (private
 * browsing, quota) and the session lives only in memory.
 */

export const CONNECT_SESSION_STORAGE_KEY = 'troupe.connect.session.v1'

/** Raw stored shape; `client.ts` normalizes it into `ConnectPersistedSession`. */
export interface StoredConnectSession {
  connectUrl?: unknown
  sessionToken: string
  issuerPublicSpki?: unknown
  user?: unknown
}

let memorySession: StoredConnectSession | null = null

/** The stored session with a non-empty token, from memory first, then localStorage. */
export function readStoredConnectSession(): StoredConnectSession | null {
  if (memorySession) return memorySession
  try {
    const raw = globalThis.localStorage?.getItem(CONNECT_SESSION_STORAGE_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<StoredConnectSession> | null
    if (!parsed || typeof parsed.sessionToken !== 'string' || !parsed.sessionToken) return null
    return parsed as StoredConnectSession
  } catch {
    return null
  }
}

/**
 * Store (or clear, with `null`) the session. When localStorage refuses the
 * write the session is held in memory and any previous stored value is
 * removed, so no reader can pick up an older account's session.
 */
export function writeStoredConnectSession(session: StoredConnectSession | null): void {
  memorySession = null
  if (!session) {
    try {
      globalThis.localStorage?.removeItem(CONNECT_SESSION_STORAGE_KEY)
    } catch {
      // Nothing stored we could read back either.
    }
    return
  }
  // Every `localStorage` access stays inside the guard: the getter itself
  // throws in some sandboxed contexts, and an OAuth return calls this from
  // module scope, so an escape here would stop app start-up.
  let storage: Storage | undefined
  try {
    storage = globalThis.localStorage
  } catch {
    storage = undefined
  }
  if (!storage) {
    memorySession = session
    return
  }
  try {
    storage.setItem(CONNECT_SESSION_STORAGE_KEY, JSON.stringify(session))
  } catch {
    memorySession = session
    try {
      storage.removeItem(CONNECT_SESSION_STORAGE_KEY)
    } catch {
      // Memory copy still wins over whatever stays in storage.
    }
  }
}
