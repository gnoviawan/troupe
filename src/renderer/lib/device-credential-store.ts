import type { DeviceCredential } from './device-credential'
import { openRemoteDb } from './remote-db'

async function transact<T>(
  mode: IDBTransactionMode,
  operation: (store: IDBObjectStore) => IDBRequest<T>
): Promise<T> {
  const db = await openRemoteDb()
  return await new Promise<T>((resolve, reject) => {
    const transaction = db.transaction('keys', mode)
    const request = operation(transaction.objectStore('keys'))
    transaction.oncomplete = () => resolve(request.result)
    transaction.onabort = () => reject(transaction.error)
    transaction.onerror = () => reject(transaction.error)
  })
}

export function loadDeviceCredential(hostId: string): Promise<DeviceCredential | undefined> {
  return transact('readonly', (store) => store.get(hostId))
}

export async function saveDeviceCredential(
  hostId: string,
  record: DeviceCredential
): Promise<void> {
  await transact('readwrite', (store) => store.put(record, hostId))
}

export async function clearDeviceCredential(hostId: string): Promise<void> {
  await transact('readwrite', (store) => store.delete(hostId))
}

export async function listDeviceCredentialHostIds(): Promise<string[]> {
  const keys = await transact('readonly', (store) => store.getAllKeys())
  return keys.filter((key): key is string => typeof key === 'string' && key.length > 0)
}
