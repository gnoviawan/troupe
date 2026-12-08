import { openRemoteDb } from './remote-db'

/** Shared schema so hosts, credentials and chat caches can upgrade in either order. */
export function openRemoteCacheDatabase(): Promise<IDBDatabase> {
  return openRemoteDb()
}
