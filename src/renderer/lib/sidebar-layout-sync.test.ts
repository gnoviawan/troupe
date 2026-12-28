import type { IpcResult, PersistenceKeyChange } from '@shared/types/ipc.types'
import type { SidebarArrangement, SidebarLayoutRecord } from '@shared/types/sidebar-layout.types'
import { describe, expect, it } from 'vitest'
import {
  applySidebarOp,
  arrangementFromGroups,
  emptySidebarLayout,
  parseSidebarLayout,
  projectArrangement
} from './sidebar-layout'

const projectArrangementOf = (value: unknown) =>
  projectArrangement(parseSidebarLayout(value), ['a', 'b', 'c'])

import {
  createSidebarLayoutSync,
  isSharedSidebarLayoutActive,
  type SidebarStoreView
} from './sidebar-layout-sync'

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
    /** Runs after a write lands, before its reply: an echo, or another device writing. */
    afterWrite: null as ((written: unknown) => void) | null,
    /** Runs once a read has its snapshot, before the reply: another device writes meanwhile. */
    duringRead: null as (() => void) | null,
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
      const exists = host.exists
      const snapshot = structuredClone(host.stored) as T
      const during = host.duringRead
      host.duringRead = null
      during?.()
      if (!exists) return { success: false, error: 'missing', code: 'KEY_NOT_FOUND' }
      return { success: true, data: snapshot }
    },
    write: async <T>(
      key: string,
      data: T,
      opts?: { expected?: unknown }
    ): Promise<IpcResult<void>> => {
      expect(key).toBe(KEY)
      const current = host.exists ? host.stored : null
      // An explicit `expected` is the precondition; without one, the value last read.
      const expected = opts?.expected !== undefined ? opts.expected : (host.seen ?? null)
      if (JSON.stringify(current) !== JSON.stringify(expected)) {
        return { success: false, error: 'expected value mismatch', code: 'STORE_CAS_FAILED' }
      }
      host.stored = structuredClone(data)
      host.exists = true
      host.seen = structuredClone(data)
      host.writes.push(structuredClone(data))
      host.afterWrite?.(structuredClone(data))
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

function setup(
  initial: unknown,
  arrangement: SidebarArrangement,
  projectIds: string[],
  delay: (ms: number) => Promise<void> = async () => {}
) {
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
    delay
  })
  return { host, store, sync, logs, persistence }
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

  it('shows the other device order when its arrangement landed first, and does not write over it', async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, store, sync, logs } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    // Another device adds a group; this device has not seen it yet (no watch delivery).
    const theirs = applySidebarOp(shared, {
      op: 'addGroup',
      id: 'g9',
      name: 'Theirs',
      after: null,
      before: null
    })
    host.stored = theirs
    store.set({ groups: [], ungrouped: ['c', 'b', 'a'] })
    sync.storeChanged()
    await sync.idle()
    expect(host.writes).toEqual([])
    expect(host.stored).toEqual(theirs)
    expect(store.applied.at(-1)?.groups.map((g) => g.id)).toEqual(['g', 'g9'])
    expect(logs.some((line) => line.includes('changed the project list first'))).toBe(true)
  })

  it('takes the shared arrangement when the project set changes instead of writing', async () => {
    const withNew = arrangementFromGroups(
      [{ id: 'g', name: 'Work', projectIds: ['b', 'n'] }],
      ['a', 'b', 'c', 'n']
    )
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: withNew
    })
    const { host, store, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    // The registry lists `n`, which another device grouped; this store has it ungrouped.
    store.view = {
      projectIds: ['a', 'b', 'c', 'n'],
      arrangement: arrangementFromGroups(
        [{ id: 'g', name: 'Work', projectIds: ['b'] }],
        ['a', 'b', 'c', 'n']
      )
    }
    sync.storeChanged()
    await sync.idle()
    expect(host.writes).toEqual([])
    expect(store.applied.at(-1)?.groups[0]?.projectIds).toEqual(['b', 'n'])
  })

  it('tries a failed first import again on the next edit, reading first', async () => {
    // The timed retry never comes here: the edit is what tries again.
    const { host, store, sync, persistence } = setup(
      undefined,
      groupsAB,
      ['a', 'b', 'c'],
      () => new Promise(() => {})
    )
    const write = persistence.write
    let refuse = true
    persistence.write = async <T>(key: string, data: T) =>
      refuse
        ? { success: false as const, error: 'socket closed', code: 'STORE_WRITE_FAILED' }
        : write(key, data)
    await sync.start()
    await sync.idle()
    expect(sync.current()).toBeNull()
    refuse = false
    store.set(arrangementFromGroups([], ['c', 'b', 'a']))
    sync.storeChanged()
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(sync.current()).not.toBeNull()
  })

  it('stops touching the store once stopped, and gives the shared groups back to device prefs', async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: { groups: [], ungrouped: ['c', 'b', 'a'] }
    })
    const { host, store, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    expect(isSharedSidebarLayoutActive()).toBe(true)
    const applied = store.applied.length
    sync.stop()
    expect(isSharedSidebarLayoutActive()).toBe(false)
    host.remoteWrite(shared)
    expect(store.applied).toHaveLength(applied)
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

  it('reads again after a failed read, and keeps reading past the retry waits', async () => {
    const recovering = setup(undefined, groupsAB, ['a', 'b', 'c'])
    recovering.host.readFailures = 2
    await recovering.sync.start()
    await recovering.sync.idle()
    expect(recovering.host.reads).toBe(3)
    expect(recovering.host.writes).toHaveLength(1)

    const late = setup(undefined, groupsAB, ['a', 'b', 'c'])
    late.host.readFailures = 6
    await late.sync.start()
    await late.sync.idle()
    expect(late.host.reads).toBe(7)
    expect(late.logs.filter((line) => line.includes('stays unreadable'))).toHaveLength(1)
    expect(late.host.writes).toHaveLength(1)
  })

  it("writes against the value a watch frame brought, not the last read's", async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, store, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    const theirs = applySidebarOp(shared, {
      op: 'arrangeProjects',
      arrangement: { groups: [], ungrouped: ['c', 'b', 'a'] }
    })
    host.remoteWrite(theirs)
    await sync.idle()
    store.set({ groups: [], ungrouped: ['b', 'c', 'a'] })
    sync.storeChanged()
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(sync.current()).toEqual(host.stored)
    expect(store.view?.arrangement.ungrouped).toEqual(['b', 'c', 'a'])
  })

  it('waits for the device prefs before importing, then imports their groups', async () => {
    let ready = false
    const { host, persistence } = fakeHost(undefined)
    const store = fakeStore({ groups: [], ungrouped: ['a', 'b', 'c'] }, ['a', 'b', 'c'])
    const sync = createSidebarLayoutSync({
      persistence,
      readStore: () => store.view,
      applyToStore: (next) => store.set(next),
      log: () => {},
      importReady: () => ready,
      delay: async () => {}
    })
    await sync.start()
    await sync.idle()
    expect(host.writes).toEqual([])
    // The prefs recover: their groups join the store, and that change imports.
    ready = true
    store.set(groupsAB)
    sync.storeChanged()
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(sync.current()?.groups).toHaveProperty('g')
  })

  it("keeps an edit made while a write is out when that write's echo comes in", async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, store, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    const second = { groups: [], ungrouped: ['c', 'b', 'a'] }
    host.afterWrite = (written) => {
      host.afterWrite = null
      // The second edit lands in the store while the first write is out, then the echo comes.
      store.set(second)
      sync.storeChanged()
      host.watcher?.({ exists: true, data: written })
    }
    store.set({ groups: [], ungrouped: ['b', 'a', 'c'] })
    sync.storeChanged()
    await sync.idle()
    expect(store.view?.arrangement).toEqual(second)
    expect(host.writes).toHaveLength(2)
    expect(projectArrangementOf(host.stored).ungrouped).toEqual(['c', 'b', 'a'])
  })

  it('reads the host when a newer write came in while this one was out', async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, store, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    const theirs = applySidebarOp(shared, { op: 'setFocusMode', on: false })
    host.afterWrite = () => {
      host.afterWrite = null
      // Another device writes after this write lands and before its reply.
      host.remoteWrite(theirs)
    }
    store.set({ groups: [], ungrouped: ['b', 'a', 'c'] })
    sync.storeChanged()
    await sync.idle()
    expect(sync.current()).toEqual(theirs)
  })

  it('imports again once a deleted record is confirmed gone', async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    expect(isSharedSidebarLayoutActive()).toBe(true)
    host.exists = false
    host.watcher?.({ exists: false })
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(host.exists).toBe(true)
    // A frame that says absent while the record is there changes nothing.
    host.watcher?.({ exists: false })
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    sync.stop()
  })

  it('never writes over a record of a later version', async () => {
    const { host, store, sync } = setup({ version: 2, other: true }, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    store.set({ groups: [], ungrouped: ['c', 'b', 'a'] })
    sync.storeChanged()
    await sync.idle()
    expect(host.writes).toEqual([])
    expect(sync.current()).toBeNull()
    expect(isSharedSidebarLayoutActive()).toBe(false)
  })

  it('keeps reading after a lost write until the host answers, past the retry waits', async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, store, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    const theirs = applySidebarOp(shared, {
      op: 'arrangeProjects',
      arrangement: { groups: [], ungrouped: ['c', 'a', 'b'] }
    })
    host.stored = theirs
    host.readFailures = 6
    const readsBefore = host.reads
    store.set({ groups: [], ungrouped: ['b', 'a', 'c'] })
    sync.storeChanged()
    await sync.idle()
    expect(host.reads - readsBefore).toBe(7)
    expect(store.view?.arrangement.ungrouped).toEqual(['c', 'a', 'b'])
  })

  it("does not write a queued arrangement over another device's arrangement change", async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, store, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    const theirs = { groups: [], ungrouped: ['c', 'a', 'b'] }
    host.afterWrite = () => {
      host.afterWrite = null
      // Another edit waits behind this write; then another device reorders.
      store.set({ groups: [], ungrouped: ['a', 'c', 'b'] })
      sync.storeChanged()
      host.remoteWrite(
        applySidebarOp(host.stored as never, { op: 'arrangeProjects', arrangement: theirs })
      )
    }
    store.set({ groups: [], ungrouped: ['b', 'a', 'c'] })
    sync.storeChanged()
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(projectArrangementOf(host.stored).ungrouped).toEqual(['c', 'a', 'b'])
    expect(store.view?.arrangement.ungrouped).toEqual(['c', 'a', 'b'])
  })

  it('keeps the newer watched record shown while the read after a stale acknowledgement fails', async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, store, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    const theirs = applySidebarOp(shared, { op: 'setFocusMode', on: false })
    let current: unknown
    host.afterWrite = () => {
      host.afterWrite = null
      host.remoteWrite(theirs)
      current = sync.current()
      host.readFailures = 1
    }
    store.set({ groups: [], ungrouped: ['b', 'a', 'c'] })
    sync.storeChanged()
    await sync.idle()
    expect(current).toEqual(theirs)
    expect(sync.current()).toEqual(theirs)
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

  it('logs a write that loses every race and hands only the last loss to the error bus', async () => {
    // A host whose compare never matches (the `archivedAt: …787.0` record Rune once wrote).
    const record = applySidebarOp(emptySidebarLayout(), { op: 'placeProjects', ids: ['a'] })
    const retrying: (boolean | undefined)[] = []
    const logs: string[] = []
    const shown: unknown[] = []
    const sync = createSidebarLayoutSync({
      persistence: {
        read: async () => ({ success: true, data: structuredClone(record) }) as never,
        write: async (_key, _data, opts) => {
          retrying.push(opts?.retrying)
          return { success: false, error: 'value changed concurrently', code: 'STORE_CAS_FAILED' }
        }
      },
      readStore: () => null,
      applyToStore: () => {},
      log: (level, message) => logs.push(`${level}: ${message}`),
      onLayout: (layout) => shown.push(layout?.focusMode)
    })
    await sync.start()
    sync.apply({ op: 'setFocusMode', on: false })
    await sync.idle()
    expect(retrying).toEqual([true, true, false])
    expect(logs).toContain('warn: gave up writing setFocusMode after 3 lost races')
    expect(shown.at(-1)).toBe(true)
    sync.stop()
  })
})

describe('createSidebarLayoutSync: a view-only connection', () => {
  function viewer() {
    const record = applySidebarOp(emptySidebarLayout(), { op: 'placeProjects', ids: ['a'] })
    const host = { stored: record as unknown, canWrite: false, writes: 0, reads: 0 }
    const shown: (SidebarLayoutRecord | null)[] = []
    const sync = createSidebarLayoutSync({
      persistence: {
        read: async () => {
          host.reads += 1
          return { success: true, data: structuredClone(host.stored) } as never
        },
        write: async (_key, data) => {
          host.writes += 1
          if (!host.canWrite) {
            return { success: false, error: 'connection is view-only', code: 'forbidden' }
          }
          host.stored = data
          return { success: true, data: undefined }
        }
      },
      readStore: () => null,
      applyToStore: () => {},
      log: () => {},
      onLayout: (layout) => shown.push(layout)
    })
    return { host, shown, sync }
  }

  it('keeps a fold the host refused on this device', async () => {
    const { host, shown, sync } = viewer()
    await sync.start()
    sync.apply({ op: 'foldProjects', ids: ['a'], collapsed: true })
    sync.apply({ op: 'setShowAll', section: 'a', showAll: true })
    await sync.idle()
    expect(host.writes).toBe(2)
    const last = shown.at(-1)
    expect(last?.projects.a?.collapsed).toBe(true)
    expect(last?.sections.a?.showAll).toBe(true)
    // Nothing reverted it: no read of the host after the refusal.
    expect(host.reads).toBe(1)
  })

  it('still rolls back an edit of what the Rail holds', async () => {
    const { shown, sync } = viewer()
    await sync.start()
    sync.apply({ op: 'setPinned', id: 'chat', pinned: true, lower: null, upper: null })
    await sync.idle()
    expect(shown.at(-1)?.chats.chat).toBeUndefined()
  })

  it('gives the folds kept on this device up once a write of it lands', async () => {
    const { host, shown, sync } = viewer()
    await sync.start()
    sync.apply({ op: 'foldProjects', ids: ['a'], collapsed: true })
    await sync.idle()
    host.canWrite = true
    sync.apply({ op: 'setShowAll', section: 'a', showAll: true })
    await sync.idle()
    const last = shown.at(-1)
    expect(last?.sections.a?.showAll).toBe(true)
    expect(last?.projects.a?.collapsed).toBeUndefined()
  })
})

describe('createSidebarLayoutSync review round 3', () => {
  it('imports instead of writing an op on an empty record when its retry finds the record gone', async () => {
    const shared = applySidebarOp(emptySidebarLayout(), {
      op: 'arrangeProjects',
      arrangement: groupsAB
    })
    const { host, sync } = setup(shared, groupsAB, ['a', 'b', 'c'])
    await sync.start()
    // Deleted on the host without a frame reaching this client yet.
    host.exists = false
    expect(sync.apply({ op: 'setFocusMode', on: false })).toBe(true)
    await sync.idle()
    expect(host.exists).toBe(true)
    const record = parseSidebarLayout(host.stored)
    expect(record.focusMode).toBe(true)
    expect(projectArrangement(record, ['a', 'b', 'c'])).toEqual(groupsAB)
  })

  const ordered = (ungrouped: string[]): SidebarArrangement => ({ groups: [], ungrouped })
  const recordOf = (arrangement: SidebarArrangement) =>
    applySidebarOp(emptySidebarLayout(), { op: 'arrangeProjects', arrangement })

  it('writes an edit back to the confirmed order made while the first write is out', async () => {
    const abc = ordered(['a', 'b', 'c'])
    const { host, store, sync } = setup(recordOf(abc), abc, ['a', 'b', 'c'])
    await sync.start()
    host.afterWrite = () => {
      host.afterWrite = null
      // Back to where it was, while the first write's reply is still on its way.
      store.set(abc)
      sync.storeChanged()
    }
    store.set(ordered(['b', 'a', 'c']))
    sync.storeChanged()
    await sync.idle()
    expect(projectArrangementOf(host.stored)).toEqual(abc)
    expect(store.view?.arrangement).toEqual(abc)
  })

  it('does not write a stale arrangement on a store change that leaves it as it is', async () => {
    const work = arrangementFromGroups(
      [{ id: 'g', name: 'Work', projectIds: ['b'] }],
      ['a', 'b', 'c']
    )
    const { host, store, sync } = setup(recordOf(work), work, ['a', 'b', 'c'])
    await sync.start()
    const reordered = arrangementFromGroups(
      [{ id: 'g', name: 'Work', projectIds: ['b'] }],
      ['c', 'a', 'b']
    )
    host.afterWrite = (written) => {
      host.afterWrite = null
      // Another device renames the group right after this write lands, and this device then
      // changes something that is not the arrangement (a selection).
      host.remoteWrite(
        applySidebarOp(parseSidebarLayout(written), { op: 'updateGroup', id: 'g', name: 'Home' })
      )
      sync.storeChanged()
    }
    store.set(reordered)
    sync.storeChanged()
    await sync.idle()
    expect(parseSidebarLayout(host.stored).groups.g?.name).toBe('Home')
    expect(store.view?.arrangement.groups[0]?.name).toBe('Home')
  })

  it('leaves a project listed after a queued reorder in the group the record gives it', async () => {
    const record = recordOf(
      arrangementFromGroups([{ id: 'g', name: 'Work', projectIds: ['c'] }], ['a', 'b', 'd', 'c'])
    )
    const { host, store, sync } = setup(record, ordered(['a', 'b', 'd']), ['a', 'b', 'd'])
    await sync.start()
    const shown = store.view!.arrangement
    host.afterWrite = () => {
      host.afterWrite = null
      // The registry lists c meanwhile; the store has not placed it yet.
      store.view = {
        projectIds: ['a', 'b', 'd', 'c'],
        arrangement: { ...shown, ungrouped: ['d', 'b', 'a', 'c'] }
      }
    }
    store.set({ ...shown, ungrouped: ['b', 'a', 'd'] })
    sync.storeChanged()
    store.set({ ...shown, ungrouped: ['d', 'b', 'a'] })
    sync.storeChanged()
    await sync.idle()
    const written = parseSidebarLayout(host.stored)
    expect(written.projects.c?.groupId).toBe('g')
    expect(projectArrangement(written, ['a', 'b', 'd']).ungrouped).toEqual(['d', 'b', 'a'])
  })

  it('confirms the deletion of a record it could not read, then imports', async () => {
    const { host, sync } = setup({ version: 2 }, ordered(['a', 'b', 'c']), ['a', 'b', 'c'])
    await sync.start()
    expect(host.writes).toHaveLength(0)
    host.exists = false
    host.watcher?.({ exists: false })
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(sync.current()).not.toBeNull()
  })

  it('keeps reading when the read that confirms a deletion fails', async () => {
    const { host, sync } = setup(recordOf(ordered(['a', 'b', 'c'])), ordered(['a', 'b', 'c']), [
      'a',
      'b',
      'c'
    ])
    await sync.start()
    host.exists = false
    host.readFailures = 2
    host.watcher?.({ exists: false })
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(host.exists).toBe(true)
  })

  it('keeps a watched value that came while a read was out over the read', async () => {
    const { host, store, sync } = setup(
      recordOf(ordered(['a', 'b', 'c'])),
      ordered(['a', 'b', 'c']),
      ['a', 'b', 'c']
    )
    await sync.start()
    // Another device writes without this client seeing it, so the next write loses its race.
    host.stored = recordOf(ordered(['c', 'b', 'a']))
    const newer = recordOf(ordered(['b', 'c', 'a']))
    host.duringRead = () => host.remoteWrite(newer)
    store.set(ordered(['a', 'c', 'b']))
    sync.storeChanged()
    await sync.idle()
    expect(sync.current()).toEqual(newer)
    expect(store.view?.arrangement).toEqual(ordered(['b', 'c', 'a']))
  })
})

describe('createSidebarLayoutSync review round 4', () => {
  const ordered = (ungrouped: string[]): SidebarArrangement => ({ groups: [], ungrouped })
  const recordOf = (arrangement: SidebarArrangement) =>
    applySidebarOp(emptySidebarLayout(), { op: 'arrangeProjects', arrangement })
  const abc = ['a', 'b', 'c']

  it('reads again when a frame overlapped a read, and shows the newer read', async () => {
    const { host, store, sync } = setup(recordOf(ordered(abc)), ordered(abc), abc)
    await sync.start()
    host.stored = recordOf(ordered(['c', 'b', 'a']))
    const watched = recordOf(ordered(['b', 'c', 'a']))
    const newest = recordOf(ordered(['c', 'a', 'b']))
    host.duringRead = () => {
      host.remoteWrite(watched)
      // Another device commits again; its frame is not out yet when the next read answers.
      host.stored = newest
    }
    store.set(ordered(['a', 'c', 'b']))
    sync.storeChanged()
    await sync.idle()
    expect(sync.current()).toEqual(newest)
  })

  it('does not take an absent read that a frame overlapped', async () => {
    const { host, sync } = setup(recordOf(ordered(abc)), ordered(abc), abc)
    await sync.start()
    host.exists = false
    const theirs = recordOf(ordered(['b', 'a', 'c']))
    host.duringRead = () => host.remoteWrite(theirs)
    // An absent frame's confirming read overlaps another device's new record.
    host.watcher?.({ exists: false })
    await sync.idle()
    expect(sync.current()).toEqual(theirs)
    expect(host.writes).toHaveLength(0)
  })

  it('keeps reading when the import read after a confirmed deletion fails', async () => {
    const { host, sync } = setup(recordOf(ordered(abc)), ordered(abc), abc)
    await sync.start()
    host.exists = false
    host.duringRead = () => {
      host.readFailures = 2
    }
    host.watcher?.({ exists: false })
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(host.exists).toBe(true)
  })

  it('writes a move of a project listed while a reorder was queued', async () => {
    const record = recordOf(
      arrangementFromGroups([{ id: 'g', name: 'Work', projectIds: ['c'] }], ['a', 'b', 'd', 'c'])
    )
    const { host, store, sync } = setup(record, ordered(['a', 'b', 'd']), ['a', 'b', 'd'])
    await sync.start()
    const shown = store.view!.arrangement
    host.afterWrite = () => {
      host.afterWrite = null
      // The registry lists c (passive), then the user moves c out of its group to the top.
      store.view = {
        projectIds: ['a', 'b', 'd', 'c'],
        arrangement: { ...shown, ungrouped: ['b', 'a', 'd'] }
      }
      sync.storeChanged()
      store.view = {
        projectIds: ['a', 'b', 'd', 'c'],
        arrangement: {
          groups: [{ ...shown.groups[0]!, projectIds: [] }],
          ungrouped: ['c', 'b', 'a', 'd']
        }
      }
      sync.storeChanged()
    }
    store.set({ ...shown, ungrouped: ['b', 'a', 'd'] })
    sync.storeChanged()
    await sync.idle()
    const written = parseSidebarLayout(host.stored)
    expect(written.projects.c?.groupId).toBeNull()
    expect(projectArrangement(written, ['a', 'b', 'd', 'c']).ungrouped).toEqual([
      'c',
      'b',
      'a',
      'd'
    ])
  })

  it('drops an edit made on an arrangement a newer remote one had replaced', async () => {
    const work = arrangementFromGroups([{ id: 'g', name: 'Work', projectIds: ['b'] }], abc)
    const { host, store, sync } = setup(recordOf(work), work, abc)
    await sync.start()
    host.afterWrite = (written) => {
      host.afterWrite = null
      // Another device renames the group; its push waits on the queue, and the user edits the
      // arrangement still shown (the old name) meanwhile.
      host.remoteWrite(
        applySidebarOp(parseSidebarLayout(written), { op: 'updateGroup', id: 'g', name: 'Home' })
      )
      store.set(
        arrangementFromGroups([{ id: 'g', name: 'Work', projectIds: ['b'] }], ['a', 'c', 'b'])
      )
      sync.storeChanged()
    }
    store.set(
      arrangementFromGroups([{ id: 'g', name: 'Work', projectIds: ['b'] }], ['c', 'a', 'b'])
    )
    sync.storeChanged()
    await sync.idle()
    expect(parseSidebarLayout(host.stored).groups.g?.name).toBe('Home')
  })
})

describe('createSidebarLayoutSync review round 5', () => {
  const ordered = (ungrouped: string[]): SidebarArrangement => ({ groups: [], ungrouped })
  const recordOf = (arrangement: SidebarArrangement) =>
    applySidebarOp(emptySidebarLayout(), { op: 'arrangeProjects', arrangement })
  const abc = ['a', 'b', 'c']

  it('keeps a project listed during a write in its shared group when a group is renamed', async () => {
    const record = recordOf(
      arrangementFromGroups([{ id: 'g', name: 'Work', projectIds: ['c'] }], abc)
    )
    const { host, store, sync } = setup(record, ordered(['a', 'b']), ['a', 'b'])
    await sync.start()
    const shown = store.view!.arrangement
    host.afterWrite = () => {
      host.afterWrite = null
      // The registry lists c (the store has it ungrouped until the record's place shows),
      // then the user renames the group.
      store.view = {
        projectIds: ['a', 'b', 'c'],
        arrangement: { ...shown, ungrouped: ['b', 'a', 'c'] }
      }
      sync.storeChanged()
      store.view = {
        projectIds: ['a', 'b', 'c'],
        arrangement: {
          groups: [{ ...shown.groups[0]!, name: 'Home' }],
          ungrouped: ['b', 'a', 'c']
        }
      }
      sync.storeChanged()
    }
    store.set({ ...shown, ungrouped: ['b', 'a'] })
    sync.storeChanged()
    await sync.idle()
    const written = parseSidebarLayout(host.stored)
    expect(written.groups.g?.name).toBe('Home')
    expect(written.projects.c?.groupId).toBe('g')
  })

  it('keeps a project listed during a write in its shared group when another project moves past it', async () => {
    const record = recordOf(
      arrangementFromGroups([{ id: 'g', name: 'Work', projectIds: ['c'] }], abc)
    )
    const { host, store, sync } = setup(record, ordered(['a', 'b']), ['a', 'b'])
    await sync.start()
    const shown = store.view!.arrangement
    host.afterWrite = () => {
      host.afterWrite = null
      // The registry lists c (ungrouped in the store until the record's place shows), then the
      // user moves a past it: [b, a, c] -> [b, c, a]. c shifts, but a is what moved.
      store.view = {
        projectIds: ['a', 'b', 'c'],
        arrangement: { ...shown, ungrouped: ['b', 'a', 'c'] }
      }
      sync.storeChanged()
      store.view = {
        projectIds: ['a', 'b', 'c'],
        arrangement: { ...shown, ungrouped: ['b', 'c', 'a'] }
      }
      sync.storeChanged()
    }
    store.set({ ...shown, ungrouped: ['b', 'a'] })
    sync.storeChanged()
    await sync.idle()
    const written = parseSidebarLayout(host.stored)
    expect(written.projects.c?.groupId).toBe('g')
    expect(written.projects.a?.groupId ?? null).toBeNull()
  })

  it("does not write an edit made on a deleted record over another device's replacement", async () => {
    const { host, store, sync } = setup(recordOf(ordered(abc)), ordered(abc), abc)
    await sync.start()
    const replacement = recordOf(
      arrangementFromGroups([{ id: 'g2', name: 'Theirs', projectIds: ['a'] }], ['c', 'b', 'a'])
    )
    host.afterWrite = () => {
      host.afterWrite = null
      // The record is deleted while this write is out; the user edits again, and another
      // device writes its replacement right after the read that confirms the deletion.
      host.exists = false
      host.watcher?.({ exists: false })
      store.set(ordered(['c', 'a', 'b']))
      sync.storeChanged()
      host.duringRead = () => {
        host.stored = replacement
        host.exists = true
      }
    }
    store.set(ordered(['b', 'a', 'c']))
    sync.storeChanged()
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(host.stored).toEqual(replacement)
    expect(store.view?.arrangement.groups.map((g) => g.id)).toEqual(['g2'])
  })

  it("does not write the imported order over another device's record that came before the import's reply", async () => {
    const { host, store, sync } = setup(undefined, ordered(abc), abc)
    const theirs = recordOf(ordered(['b', 'a', 'c']))
    host.afterWrite = () => {
      host.afterWrite = null
      // Another device reorders right after the import lands; its frame comes first.
      host.remoteWrite(theirs)
    }
    await sync.start()
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(host.stored).toEqual(theirs)
    expect(store.view?.arrangement).toEqual(ordered(['b', 'a', 'c']))
  })

  it('writes a reorder again when the race it lost changed no project', async () => {
    const shared = recordOf(ordered(abc))
    const { host, store, sync } = setup(shared, ordered(abc), abc)
    await sync.start()
    // Another device pins a chat; this device has not seen it yet.
    host.stored = applySidebarOp(shared, {
      op: 'setPinned',
      id: 'chat-1',
      pinned: true,
      lower: null,
      upper: null
    })
    store.set(ordered(['b', 'a', 'c']))
    sync.storeChanged()
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(projectArrangementOf(host.stored).ungrouped).toEqual(['b', 'a', 'c'])
    expect(parseSidebarLayout(host.stored).chats['chat-1']?.pinKey).toBeDefined()
    expect(store.view?.arrangement.ungrouped).toEqual(['b', 'a', 'c'])
  })

  it('tries a failed first import again after a wait, without an edit', async () => {
    const waits: Array<() => void> = []
    const { host, sync, persistence } = setup(undefined, ordered(abc), abc, (ms) => {
      expect(ms).toBe(1000)
      return new Promise((resolve) => waits.push(resolve))
    })
    const write = persistence.write
    let refuse = true
    persistence.write = async <T>(key: string, data: T, opts?: { expected?: unknown }) =>
      refuse
        ? { success: false as const, error: 'socket closed', code: 'STORE_WRITE_FAILED' }
        : write(key, data, opts)
    await sync.start()
    await sync.idle()
    expect(sync.current()).toBeNull()
    expect(waits).toHaveLength(1)
    refuse = false
    waits.shift()!()
    await Promise.resolve()
    await sync.idle()
    expect(host.writes).toHaveLength(1)
    expect(sync.current()).not.toBeNull()
  })
})
