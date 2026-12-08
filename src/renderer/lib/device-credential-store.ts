import type { DeviceCredential } from './device-credential'

function openKeys(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open('troupe-remote-v1', 2)
    request.onupgradeneeded = () => {
      const db = request.result
      if (!db.objectStoreNames.contains('hosts')) db.createObjectStore('hosts', { keyPath: 'id' })
      if (!db.objectStoreNames.contains('keys')) db.createObjectStore('keys')
    }
    request.onerror = () => reject(request.error)
    request.onsuccess = () => resolve(request.result)
  })
}

async function transact<T>(
  mode: IDBTransactionMode,
  operation: (store: IDBObjectStore) => IDBRequest<T>
): Promise<T> {
  const db = await openKeys()
  try {
    return await new Promise<T>((resolve, reject) => {
      const transaction = db.transaction('keys', mode)
      const request = operation(transaction.objectStore('keys'))
      transaction.oncomplete = () => resolve(request.result)
      transaction.onabort = () => reject(transaction.error)
      transaction.onerror = () => reject(transaction.error)
    })
  } finally {
    db.close()
  }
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
