/** Shared schema so hosts, credentials and chat caches can upgrade in either order. */
export function openRemoteCacheDatabase(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open('troupe-remote-v1', 2)
    request.onupgradeneeded = () => {
      const db = request.result
      if (!db.objectStoreNames.contains('hosts')) db.createObjectStore('hosts', { keyPath: 'id' })
      if (!db.objectStoreNames.contains('chats'))
        db.createObjectStore('chats', { keyPath: ['hostId', 'chatId'] })
    }
    request.onerror = () => reject(request.error)
    request.onblocked = () => reject(new Error('Remote cache upgrade blocked'))
    request.onsuccess = () => {
      request.result.onversionchange = () => request.result.close()
      resolve(request.result)
    }
  })
}
