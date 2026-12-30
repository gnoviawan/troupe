import { useSyncExternalStore } from 'react'

/**
 * Saved computers that refused this device's key for good (revoked, rejected,
 * unknown key) after the transport dropped it (#2983). Nothing retries them, so
 * the picker reads "Needs you" and the offline screen offers Pair again. Kept in
 * session storage: switching hosts reloads the page.
 */
const STORAGE_KEY = 'troupe.hostsNeedingPairing'

const listeners = new Set<() => void>()
let snapshot: readonly string[] = read()

function read(): readonly string[] {
  try {
    const raw = globalThis.sessionStorage?.getItem(STORAGE_KEY)
    const parsed: unknown = raw ? JSON.parse(raw) : []
    return Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === 'string') : []
  } catch {
    return []
  }
}

function write(next: readonly string[]): void {
  snapshot = next
  try {
    if (next.length > 0) globalThis.sessionStorage?.setItem(STORAGE_KEY, JSON.stringify(next))
    else globalThis.sessionStorage?.removeItem(STORAGE_KEY)
  } catch {
    /* storage unavailable: the in-memory list still drives this page */
  }
  for (const listener of listeners) listener()
}

export function markHostNeedsPairing(hostId: string | null | undefined): void {
  if (!hostId || snapshot.includes(hostId)) return
  write([...snapshot, hostId])
}

export function clearHostNeedsPairing(hostId: string | null | undefined): void {
  if (!hostId || !snapshot.includes(hostId)) return
  write(snapshot.filter((id) => id !== hostId))
}

export function hostNeedsPairing(hostId: string): boolean {
  return snapshot.includes(hostId)
}

export function getHostsNeedingPairing(): readonly string[] {
  return snapshot
}

export function subscribeHostsNeedingPairing(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

export function useHostsNeedingPairing(): readonly string[] {
  return useSyncExternalStore(
    subscribeHostsNeedingPairing,
    getHostsNeedingPairing,
    getHostsNeedingPairing
  )
}

export function __resetHostsNeedingPairingForTesting(): void {
  write([])
}
