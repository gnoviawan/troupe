/**
 * Keeps the project store's groups and project order in step with the shared
 * `sidebar/layout` record (issue #2957), so every device of a host lists the
 * same order:
 *
 * - once the store has its first project list, the record is read and its
 *   arrangement replaces the store's (a host without a record gets this
 *   device's arrangement, the one-time import from `project-prefs`);
 * - a group or order edit in the store is written as an `arrangeProjects` op
 *   with compare-and-set; when another device wrote first, the record is read
 *   again and the op applied to it, up to {@link WRITE_ATTEMPTS} times;
 * - another device's write, reported by the store watch, replaces the store's
 *   arrangement.
 *
 * The record and the CAS loop live here; the store and the persistence API
 * come in as dependencies so the loop can be tested without either.
 */

import type { IpcResult, PersistenceApi } from '@shared/types/ipc.types'
import { PersistenceKeys } from '@shared/types/persistence.types'
import type {
  SidebarArrangement,
  SidebarLayoutRecord,
  SidebarOp
} from '@shared/types/sidebar-layout.types'
import {
  applySidebarOp,
  emptySidebarLayout,
  parseSidebarLayout,
  projectArrangement,
  sameArrangement
} from './sidebar-layout'

const KEY = PersistenceKeys.sidebarLayout

/** Writes lost to another device before this one gives up on an op. */
export const WRITE_ATTEMPTS = 3

/** Waits between reads of a record that could not be read. */
export const READ_RETRY_MS = [1000, 5000, 30000]

export interface SidebarStoreView {
  /** Every project the store lists, archived ones included, in store order. */
  projectIds: string[]
  arrangement: SidebarArrangement
}

export interface SidebarLayoutSyncDeps {
  persistence: Pick<PersistenceApi, 'read' | 'write' | 'watchShared'>
  /** The store's arrangement, or `null` before its first project list. */
  readStore: () => SidebarStoreView | null
  /** Replace the store's groups and order with `arrangement`. */
  applyToStore: (arrangement: SidebarArrangement) => void
  log: (level: 'info' | 'warn' | 'error', message: string) => void
  /**
   * The record as the Rail should show it changed: the host's, with the ops
   * this client sent and the host has not confirmed yet applied on top.
   */
  onLayout?: (layout: SidebarLayoutRecord | null) => void
  /** Timer for read retries; tests pass a manual one. */
  delay?: (ms: number) => Promise<void>
}

export interface SidebarLayoutSync {
  /** Read the record and start following the store and the watch. */
  start: () => Promise<void>
  /** The store changed: write its arrangement when it differs from the record's. */
  storeChanged: () => void
  /** Every queued write has landed or failed. */
  idle: () => Promise<void>
  stop: () => void
  /** The record as this client last read or wrote it (`null` before the first read). */
  current: () => SidebarLayoutRecord | null
  /**
   * Show `op` at once and write it after the writes before it. Returns
   * `false` when there is no record to apply it to yet (not read, or
   * unreadable): the caller keeps its device-only behaviour.
   */
  apply: (op: SidebarOp) => boolean
}

type ReadOutcome = 'read' | 'absent' | 'failed'

export function createSidebarLayoutSync(deps: SidebarLayoutSyncDeps): SidebarLayoutSync {
  const delay = deps.delay ?? ((ms: number) => new Promise<void>((r) => setTimeout(r, ms)))
  /** The record as the host last confirmed it. */
  let layout: SidebarLayoutRecord | null = null
  /** Ops shown but not confirmed yet, oldest first. */
  const pending: SidebarOp[] = []
  let stopped = false
  let applying = false
  let unwatch: (() => void) | undefined
  let queue: Promise<void> = Promise.resolve()

  const enqueue = (task: () => Promise<void>): void => {
    queue = queue.then(task).catch((error: unknown) => {
      deps.log('error', `sidebar layout task threw: ${describe(error)}`)
    })
  }

  function notify(): void {
    deps.onLayout?.(layout && pending.reduce(applySidebarOp, layout))
  }

  function setLayout(next: SidebarLayoutRecord | null): void {
    layout = next
    notify()
  }

  async function read(): Promise<ReadOutcome> {
    const result = await deps.persistence.read<unknown>(KEY)
    if (result.success) {
      setLayout(parseSidebarLayout(result.data))
      return 'read'
    }
    if (result.code === 'KEY_NOT_FOUND') {
      setLayout(null)
      return 'absent'
    }
    deps.log(
      'warn',
      `reading the sidebar layout failed: ${result.error ?? result.code ?? 'unknown'}`
    )
    return 'failed'
  }

  /** Show the record's arrangement in the store, unless the store already has it. */
  function push(): void {
    const store = deps.readStore()
    if (!layout || !store) return
    const wanted = projectArrangement(layout, store.projectIds)
    if (sameArrangement(wanted, store.arrangement)) return
    applying = true
    try {
      deps.applyToStore(wanted)
    } finally {
      applying = false
    }
  }

  /** Apply `op` to the record and write it; a lost race reads again and retries. */
  async function commit(op: SidebarOp, base: SidebarLayoutRecord): Promise<void> {
    let current = base
    for (let attempt = 0; attempt < WRITE_ATTEMPTS && !stopped; attempt++) {
      const next = applySidebarOp(current, op)
      const written: IpcResult<void> = await deps.persistence.write(KEY, next, {
        // Only the last lost race reaches the user's error bus.
        retrying: attempt < WRITE_ATTEMPTS - 1
      })
      if (written.success) {
        setLayout(next)
        return
      }
      if (written.code !== 'STORE_CAS_FAILED') {
        deps.log(
          'warn',
          `writing the sidebar layout failed: ${written.error ?? written.code ?? 'unknown'}`
        )
        return
      }
      deps.log('info', `another device wrote the sidebar layout first; applying ${op.op} again`)
      const outcome = await read()
      if (outcome === 'failed') return
      current = layout ?? emptySidebarLayout()
    }
    deps.log('warn', `gave up writing ${op.op} after ${WRITE_ATTEMPTS} lost races`)
    // Show what the host holds rather than an arrangement it refused.
    push()
  }

  /**
   * The first record of a host, from this device's arrangement. Another
   * device that imported first wins: its record is read and shown instead.
   */
  async function importArrangement(arrangement: SidebarArrangement): Promise<void> {
    const next = applySidebarOp(emptySidebarLayout(), { op: 'arrangeProjects', arrangement })
    const written = await deps.persistence.write(KEY, next, { retrying: true })
    if (written.success) {
      setLayout(next)
      return
    }
    if (written.code !== 'STORE_CAS_FAILED') {
      deps.log(
        'warn',
        `importing the sidebar layout failed: ${written.error ?? written.code ?? 'unknown'}`
      )
      return
    }
    deps.log('info', 'another device imported the sidebar layout first; showing its order')
    if ((await read()) === 'read') push()
  }

  function storeChanged(): void {
    if (applying || stopped || !layout) return
    const store = deps.readStore()
    if (!store) return
    if (sameArrangement(projectArrangement(layout, store.projectIds), store.arrangement)) return
    enqueue(async () => {
      // An earlier queued write may have landed this arrangement already.
      const now = deps.readStore()
      if (!layout || !now) return
      if (sameArrangement(projectArrangement(layout, now.projectIds), now.arrangement)) return
      await commit({ op: 'arrangeProjects', arrangement: now.arrangement }, layout)
    })
  }

  async function start(): Promise<void> {
    let outcome = await read()
    for (const wait of READ_RETRY_MS) {
      if (outcome !== 'failed' || stopped) break
      await delay(wait)
      if (stopped) return
      outcome = await read()
    }
    if (stopped) return
    if (outcome === 'failed') {
      deps.log(
        'error',
        'the sidebar layout stayed unreadable; group and order edits stay on this device'
      )
      return
    }
    unwatch = deps.persistence.watchShared?.(KEY, (change) => {
      if (stopped || !change.exists) return
      setLayout(parseSidebarLayout(change.data))
      push()
    })
    if (outcome === 'absent') {
      const store = deps.readStore()
      if (!store) return
      deps.log(
        'info',
        `no shared sidebar layout yet; importing this device's ${store.projectIds.length} projects`
      )
      enqueue(() => importArrangement(store.arrangement))
      return
    }
    push()
  }

  function apply(op: SidebarOp): boolean {
    if (!layout || stopped) return false
    pending.push(op)
    notify()
    enqueue(async () => {
      try {
        if (layout) await commit(op, layout)
      } finally {
        // Confirmed or refused: either way the host's record shows now.
        pending.shift()
        notify()
      }
    })
    return true
  }

  return {
    start,
    storeChanged,
    apply,
    idle: () => queue,
    stop: () => {
      stopped = true
      unwatch?.()
    },
    current: () => layout
  }
}

function describe(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}
