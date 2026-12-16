import type { IpcResult, PersistenceKeyChange } from '@shared/types/ipc.types'
import type { SidebarArrangement } from '@shared/types/sidebar-layout.types'
import { describe, expect, it } from 'vitest'
import { applySidebarOp, arrangementFromGroups, emptySidebarLayout } from './sidebar-layout'
import { createSidebarLayoutSync, type SidebarStoreView } from './sidebar-layout-sync'

const KEY = 'sidebar/layout'

/**
 * A host store with one shared/cas key: a write lands only while the value
 * this client last read is still the stored one, as the persistence facade's
 * `casValues` precondition does.
 */
function fakeHost(initial?: unknown) {
  const host = {
    stored: initial as unknown,
    exists: initial !== undefined,
    seen: undefined as unknown,
    reads: 0,
    writes: [] as unknown[],
    readFailures: 0,
    watcher: null as ((change: PersistenceKeyChange) => void) | null,
    /** Another device writes. */
    remoteWrite(value: unknown) {
      host.stored = value
      host.exists = true
      host.watcher?.({ exists: true, data: value })
    }
  }
  const persistence = {
    read: async <T>(key: string): Promise<IpcResult<T>> => {
      expect(key).toBe(KEY)
      host.reads += 1
      if (host.readFailures > 0) {
        host.readFailures -= 1
        return { success: false, error: 'socket closed', code: 'STORE_UNAVAILABLE' }
      }
      host.seen = host.exists ? structuredClone(host.stored) : null
      if (!host.exists) return { success: false, error: 'missing', code: 'KEY_NOT_FOUND' }
      return { success: true, data: structuredClone(host.stored) as T }
    },
    write: async <T>(key: string, data: T): Promise<IpcResult<void>> => {
      expect(key).toBe(KEY)
      const current = host.exists ? host.stored : null
      if (JSON.stringify(current) !== JSON.stringify(host.seen ?? null)) {
        return { success: false, error: 'expected value mismatch', code: 'STORE_CAS_FAILED' }
      }
      host.stored = structuredClone(data)
      host.exists = true
      host.seen = structuredClone(data)
      host.writes.push(structuredClone(data))
      return { success: true, data: undefined }
    },
    watchShared: (key: string, listener: (change: PersistenceKeyChange) => void) => {
      expect(key).toBe(KEY)
      host.watcher = listener
      return () => {
        host.watcher = null
      }
    }
  }
  return { host, persistence }
}

/** A project store holding an arrangement. */
function fakeStore(arrangement: SidebarArrangement, projectIds: string[]) {
  const store = {
    view: { projectIds, arrangement } as SidebarStoreView | null,
    applied: [] as SidebarArrangement[],
    set(next: SidebarArrangement) {
      store.view = { projectIds, arrangement: next }
    }
  }
  return store
}

function setup(initial: unknown, arrangement: SidebarArrangement, projectIds: string[]) {
  const { host, persistence } = fakeHost(initial)
  const store = fakeStore(arrangement, projectIds)
  const logs: string[] = []
  const sync = createSidebarLayoutSync({
    persistence,
    readStore: () => store.view,
    applyToStore: (next) => {
      store.applied.push(next)
      store.set(next)
      // The store's subscription fires while the sync applies: it must not write back.
      sync.storeChanged()
    },
    log: (level, message) => logs.push(`${level}: ${message}`),
    delay: async () => {}
  })
  return { host, store, sync, logs }
}

const groupsAB = arrangementFromGroups(
  [{ id: 'g', name: 'Work', projectIds: ['b'] }],
  ['a', 'b', 'c']
)

describe('createSidebarLayoutSync', () => {
  it('imports the device arrangement when the host has no layout yet', async () => {
    const { host, store, sync, logs } = setup(undefined, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(sync.current()).toEqual(host.stored)
    expect(store.applied).toEqual([])
    expect(logs.some((line) => line.includes('importing'))).toBe(true)
  })

  it('shows the shared arrangement in the store and does not write it back', async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: { groups: [], ungrouped: ['c', 'b', 'a'] }
    })
    const { host, store, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    await sync.idle()
    expect(store.applied).toEqual([{ groups: [], ungrouped: ['c', 'b', 'a'] }])
    expect(host.writes).toEqual([])
  })

  it('writes a store edit as arrangeProjects, and nothing when it matches', async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, store, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    sync.storeChanged()
    await sync.idle()
    expect(host.writes).toEqual([])
    const moved = arrangementFromGroups(
      [{ id: 'g', name: 'Work', projectIds: ['b'] }],
      ['c', 'a', 'b']
    )
    store.set(moved)
    sync.storeChanged()
    sync.storeChanged()
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(sync.current()).toEqual(host.stored)
  })

  it('applies the op again on top of another device write that came first', async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, store, sync, logs } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    // Another device pins a chat; this device has not seen it yet (no watch delivery).
    host.stored = applySidebarOp(shared, {
      op: 'setPinned',
      id: 'chat',
      pinned: true,
      lower: null,
      upper: null
    })
    store.set({ groups: [], ungrouped: ['c', 'b', 'a'] })
    sync.storeChanged()
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    const stored = host.stored as typeof shared
    expect(stored.chats.chat).toEqual({ pinKey: 'V' })
    expect(stored.groups).toEqual({})
    expect(logs.some((line) => line.includes('wrote the sidebar layout first'))).toBe(true)
  })

  it('shows the other device import when both imported at once', async () => {
    const { host, store, sync } = setup(undefined, groupsAB, ['a', 'b', 'c'])
    const first = sync.start()
    // The other device lands its import between this read and this write.
    const theirs = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: { groups: [], ungrouped: ['b', 'c', 'a'] }
    })
    host.stored = theirs
    host.exists = true
    await first
    await sync.idle()
    expect(host.writes).toEqual([])
    expect(store.applied).toEqual([{ groups: [], ungrouped: ['b', 'c', 'a'] }])
  })

  it('follows another device through the watch', async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, store, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    host.remoteWrite(
      applySidebarOp(shared, {
        op: 'arrangeProjects',
        arrangement: { groups: [], ungrouped: ['a', 'c', 'b'] }
      })
    )
    await sync.idle()
    expect(store.applied).toEqual([{ groups: [], ungrouped: ['a', 'c', 'b'] }])
    expect(host.writes).toEqual([])
    sync.stop()
    expect(host.watcher).toBeNull()
  })

  it('reads again after a failed read and gives up after the retries', async () => {
    const recovering = setup(undefined, groupsAB, ['a', 'b', 'c'])
    recovering.host.readFailures = 2
    await recovering.sync.start()
    await recovering.sync.idle()
    expect(recovering.host.reads).toBe(3)
    expect(recovering.host.writes).toHaveLength(1)

    const failing = setup(undefined, groupsAB, ['a', 'b', 'c'])
    failing.host.readFailures = 99
    await failing.sync.start()
    expect(failing.host.reads).toBe(4)
    expect(failing.logs.at(-1)).toContain('stayed unreadable')
    failing.sync.storeChanged()
    await failing.sync.idle()
    expect(failing.host.writes).toEqual([])
  })
})

describe('createSidebarLayoutSync: ops from the Rail', () => {
  it('shows an op at once, writes it, and keeps it once the host confirms', async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    const shown: unknown[] = []
    const watched = createSidebarLayoutSync({
      persistence: {
        read: async () => ({ success: true, data: structuredClone(host.stored) }) as never,
        write: async (_key, data) => {
          host.stored = data
          host.writes.push(data)
          return { success: true, data: undefined }
        }
      },
      readStore: () => ({ projectIds: ['a', 'b', 'c'], arrangement: groupsAB }),
      applyToStore: () => {},
      log: () => {},
      onLayout: (layout) => shown.push(layout?.focusMode)
    })
    await watched.start()
    expect(watched.apply({ op: 'setFocusMode', on: false })).toBe(true)
    expect(shown.at(-1)).toBe(false)
    await watched.idle()
    expect((host.stored as typeof shared).focusMode).toBe(false)
    expect(shown.at(-1)).toBe(false)
    sync.stop()
  })

  it('refuses an op before the record is read, and rolls back one the host refused', async () => {
    const refusing = createSidebarLayoutSync({
      persistence: {
        read: async () =>
          ({
            success: true,
            data: applySidebarOp(emptySidebarLayout(), { op: 'placeProjects', ids: ['a'] })
          }) as never,
        write: async () => ({ success: false, error: 'disk full', code: 'STORE_WRITE_FAILED' })
      },
      readStore: () => null,
      applyToStore: () => {},
      log: () => {},
      onLayout: (layout) => shownFocus.push(layout?.focusMode)
    })
    const shownFocus: unknown[] = []
    expect(refusing.apply({ op: 'setFocusMode', on: false })).toBe(false)
    await refusing.start()
    refusing.apply({ op: 'setFocusMode', on: false })
    expect(shownFocus.at(-1)).toBe(false)
    await refusing.idle()
    expect(shownFocus.at(-1)).toBe(true)
  })
})
