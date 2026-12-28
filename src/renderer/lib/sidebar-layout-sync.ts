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
 * - a Rail op (a fold, Show more, focus mode) the host refuses because this
 *   connection is view-only stays on this device instead of reverting.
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
  isSupportedSidebarLayout,
  parseSidebarLayout,
  projectArrangement,
  sameArrangement
} from './sidebar-layout'

const KEY = PersistenceKeys.sidebarLayout

/** Writes lost to another device before this one gives up on an op. */
export const WRITE_ATTEMPTS = 3

/** Waits between reads of a record that could not be read; the last one repeats. */
export const READ_RETRY_MS = [1000, 5000, 30000]

/** Reads again after a watch frame overlapped a read, before the watched value is taken. */
const OVERLAP_READS = 3

/**
 * The ops a view-only connection keeps on this device when the host refuses
 * them: how the Rail is folded and viewed, not what it holds (the server lets only a
 * device that can make changes write the shared record).
 */
export function isDeviceOnlyOp(op: SidebarOp): boolean {
  return (
    op.op === 'setCollapsed' ||
    op.op === 'setShowAll' ||
    op.op === 'foldProjects' ||
    op.op === 'setFocusMode' ||
    op.op === 'setView'
  )
}

const retryWait = (attempt: number): number =>
  READ_RETRY_MS[Math.min(attempt, READ_RETRY_MS.length - 1)]!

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
  /**
   * Whether this device's saved groups are known (its `project-prefs` read).
   * Until they are, the first import waits: a groupless import would reach
   * every device. Absent: always ready.
   */
  importReady?: () => boolean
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

type ReadOutcome = 'read' | 'absent' | 'unsupported' | 'failed'

/** A sync on this page holds the shared record: groups come from it, not from device prefs. */
let sharedLayoutActive = false

/**
 * Whether the project store's groups follow the shared sidebar layout now.
 * Prefs recovered late must not add their saved groups then: the shared
 * record owns them, and a group added back would be written to every device.
 */
export function isSharedSidebarLayoutActive(): boolean {
  return sharedLayoutActive
}

export function createSidebarLayoutSync(deps: SidebarLayoutSyncDeps): SidebarLayoutSync {
  const delay = deps.delay ?? ((ms: number) => new Promise<void>((r) => setTimeout(r, ms)))
  const importReady = deps.importReady ?? (() => true)
  /** The record as the host last confirmed it. */
  let layout: SidebarLayoutRecord | null = null
  /** Ops shown but not confirmed yet, oldest first. */
  const pending: SidebarOp[] = []
  /**
   * Folds the host refused because this connection is view-only: they stay on
   * this device, shown over the record, until a write of this device lands
   * (it may change the shared record then, which every device follows).
   */
  const deviceOnly: SidebarOp[] = []
  /**
   * The value the host holds, as this client last saw it (a read, its own
   * write or a watch frame): every write's compare-and-set precondition.
   * `null`: the key is absent. The persistence facade's own cache misses
   * watch frames, so a write after another device's would carry a stale one.
   */
  let hostValue: unknown = null
  /** The store's project ids (sorted) when the arrangement last settled. */
  let knownIds = ''
  /** The first import did not land: an edit or a reconnect tries again. */
  let importNeeded = false
  let stopped = false
  let applying = false
  /** The host holds a record this build cannot read: nothing is written over it. */
  let unsupported = false
  /** Tasks queued or running: while any is, the store keeps its edits (see {@link push}). */
  let tasks = 0
  /** A push was held back while tasks ran: it runs once the queue drains. */
  let pushOwed = false
  /** Bumped by every watch frame, with the value it brought. */
  let watchSeq = 0
  let lastWatched: unknown
  /** What this client is writing now: a watch frame bringing it is its echo, not another device. */
  let inFlight: SidebarLayoutRecord | null = null
  /**
   * Bumped when another device's record changes the project arrangement. An
   * arrangement edit queued before that is not written over it: the host's
   * arrangement shows instead (Rune drops it the same way).
   */
  let remoteArrangementSeq = 0
  /**
   * The store's arrangement as this sync last saw or showed it: a store change
   * that leaves it as it is (a selection, a field) is no arrangement edit.
   */
  let observed: SidebarArrangement | null = null
  /** {@link remoteArrangementSeq} as of the arrangement the store last showed. */
  let shownRemoteSeq = 0
  /**
   * Projects the registry listed while a task ran: the record's place for them shows once the
   * queue drains, so until then an edit leaves them out (a group rename would otherwise write
   * the store's placeholder place over the record's), unless the user moved them.
   */
  const arrivals = new Set<string>()
  /** Failed first imports in a row, for the wait before the next try. */
  let importRetries = 0
  /** A timed import retry is waiting. */
  let importTimer = false
  let unwatch: (() => void) | undefined
  let queue: Promise<void> = Promise.resolve()

  const enqueue = (task: () => Promise<void>): void => {
    tasks += 1
    queue = queue
      .then(task)
      .catch((error: unknown) => {
        deps.log('error', `sidebar layout task threw: ${describe(error)}`)
      })
      .finally(() => {
        tasks -= 1
        if (tasks === 0 && pushOwed) {
          pushOwed = false
          push()
        }
      })
  }

  const idsOf = (projectIds: readonly string[]): string => JSON.stringify([...projectIds].sort())

  function notify(): void {
    if (stopped) return
    deps.onLayout?.(layout && [...deviceOnly, ...pending].reduce(applySidebarOp, layout))
  }

  function setLayout(next: SidebarLayoutRecord | null): void {
    layout = next
    if (!stopped) sharedLayoutActive = next !== null
    notify()
  }

  /** Hold `value` (the host's, present) as the record, unless this build cannot read it. */
  function holdHostValue(value: unknown): 'read' | 'unsupported' {
    const before = layout
    hostValue = value
    if (!isSupportedSidebarLayout(value)) {
      if (!unsupported) {
        deps.log(
          'warn',
          'the shared sidebar layout is a version this build cannot read; leaving it alone'
        )
      }
      unsupported = true
      // Edits made on the record it replaces are not written over whatever comes after it.
      if (before) remoteArrangementSeq += 1
      setLayout(null)
      return 'unsupported'
    }
    unsupported = false
    const next = parseSidebarLayout(value)
    setLayout(next)
    const store = deps.readStore()
    const echo = inFlight !== null && JSON.stringify(inFlight) === JSON.stringify(next)
    // A record taken where none was held (another device's import or replacement) is a remote
    // arrangement too: an edit made before it, on a record now gone, is not written over it.
    if (
      !echo &&
      (before === null ||
        (store &&
          !sameArrangement(
            projectArrangement(before, store.projectIds),
            projectArrangement(next, store.projectIds)
          )))
    ) {
      remoteArrangementSeq += 1
    }
    return 'read'
  }

  async function read(): Promise<ReadOutcome> {
    let seq = watchSeq
    let result = await deps.persistence.read<unknown>(KEY)
    // A watch frame that came while the read was out may be newer than its snapshot, and the
    // read may be newer than that frame (whose own later frame the facade then drops): read
    // again, keeping the watched value shown, until a read no frame overlapped. A host that
    // keeps writing gets the watched value after a few tries.
    const settled = (r: IpcResult<unknown>): boolean => r.success || r.code === 'KEY_NOT_FOUND'
    for (let again = 0; !stopped && watchSeq !== seq && settled(result); again++) {
      if (again === OVERLAP_READS) return holdHostValue(lastWatched)
      seq = watchSeq
      result = await deps.persistence.read<unknown>(KEY)
    }
    if (stopped) return 'failed'
    if (result.success) return holdHostValue(result.data)
    if (result.code === 'KEY_NOT_FOUND') {
      hostValue = null
      unsupported = false
      // The record is gone: an edit queued on it is stale, whatever record replaces it.
      if (layout) remoteArrangementSeq += 1
      setLayout(null)
      return 'absent'
    }
    deps.log(
      'warn',
      `reading the sidebar layout failed: ${result.error ?? result.code ?? 'unknown'}`
    )
    return 'failed'
  }

  /**
   * Show the record's arrangement in the store, unless the store already has
   * it. While a task is queued or running, the store holds an edit not
   * written yet: the push waits for the queue to drain, so a watch frame (this
   * device's own write echoed, or another device's) cannot put an older
   * arrangement over it.
   */
  function push(): void {
    if (tasks > 0) {
      pushOwed = true
      return
    }
    const store = deps.readStore()
    if (stopped || !layout || !store) return
    knownIds = idsOf(store.projectIds)
    arrivals.clear()
    const wanted = projectArrangement(layout, store.projectIds)
    observed = wanted
    shownRemoteSeq = remoteArrangementSeq
    if (sameArrangement(wanted, store.arrangement)) return
    applying = true
    try {
      deps.applyToStore(wanted)
    } finally {
      applying = false
    }
  }

  /**
   * Read until it lands (a lost connection keeps the key unhydrated, and only
   * a read hydrates it again), then show what the host holds. It keeps trying
   * every {@link READ_RETRY_MS} last wait until the sync stops.
   */
  async function reconcile(): Promise<void> {
    for (let attempt = 0; !stopped; attempt++) {
      const outcome = await read()
      if (outcome === 'read') return push()
      if (outcome === 'unsupported') return
      if (outcome === 'absent') {
        importNeeded = true
        return
      }
      if (attempt === READ_RETRY_MS.length) {
        deps.log('error', 'the sidebar layout stays unreadable after a lost write; still trying')
      }
      await delay(retryWait(attempt))
    }
  }

  /**
   * Apply `op` to the record and write it. A lost race reads again: an op on
   * one entry is applied again to what the host holds, up to
   * {@link WRITE_ATTEMPTS} times. A whole arrangement goes again only when
   * the other device's write left the project arrangement as it was (a chat
   * edit); applied over a group or order edit it would undo that, so the
   * host's order shows instead.
   */
  async function commit(op: SidebarOp, base: SidebarLayoutRecord): Promise<void> {
    let current = base
    for (let attempt = 0; attempt < WRITE_ATTEMPTS && !stopped; attempt++) {
      const next = applySidebarOp(current, op)
      const seq = watchSeq
      inFlight = next
      const written: IpcResult<void> = await deps.persistence.write(KEY, next, {
        expected: hostValue,
        // Only the last lost race reaches the user's error bus.
        retrying: attempt < WRITE_ATTEMPTS - 1
      })
      inFlight = null
      if (stopped) return
      if (written.success) {
        // This device can change the shared record: the folds it kept to itself give way to it.
        deviceOnly.length = 0
        return landed(next, seq)
      }
      if (written.code === 'forbidden' && isDeviceOnlyOp(op)) {
        // A view-only connection: the fold holds on this device instead of reverting.
        deps.log('info', `this device is view-only; keeping ${op.op} on this device`)
        deviceOnly.push(op)
        return
      }
      if (written.code !== 'STORE_CAS_FAILED') {
        deps.log(
          'warn',
          `writing the sidebar layout failed: ${written.error ?? written.code ?? 'unknown'}`
        )
        return reconcile()
      }
      const outcome = await read()
      if (stopped || outcome === 'unsupported') return
      if (outcome === 'failed') return reconcile()
      if (outcome === 'absent') {
        // The record is gone: written again on an empty record, this edit would recreate it
        // without this device's arrangement. That is the import's decision (it reads first).
        deps.log('info', `the shared sidebar layout is gone; importing instead of ${op.op}`)
        return retryImport()
      }
      if (op.op === 'arrangeProjects' && changedArrangement(current)) {
        // A whole arrangement applied again would undo the other device's group or order edit:
        // the host's order shows instead. A race lost to a chat edit alone goes again.
        deps.log('warn', 'another device changed the project list first; showing its order')
        return push()
      }
      deps.log('info', `another device wrote the sidebar layout first; applying ${op.op} again`)
      // The store shows what was read (a group renamed meanwhile) once the queue drains.
      push()
      current = layout ?? emptySidebarLayout()
    }
    if (stopped) return
    deps.log('warn', `gave up writing ${op.op} after ${WRITE_ATTEMPTS} lost races`)
    // Show what the host holds now rather than the record read before the last race.
    return reconcile()
  }

  /** The record read now arranges the store's projects otherwise than `basis` did. */
  function changedArrangement(basis: SidebarLayoutRecord): boolean {
    const ids = deps.readStore()?.projectIds ?? []
    return (
      !layout || !sameArrangement(projectArrangement(basis, ids), projectArrangement(layout, ids))
    )
  }

  /**
   * A first import that failed without a record made (the host down) is tried again after the
   * {@link READ_RETRY_MS} waits, not only on the next edit: chat actions make none, and need
   * the record.
   */
  function scheduleImportRetry(): void {
    if (importTimer || stopped) return
    importTimer = true
    const wait = retryWait(importRetries)
    importRetries += 1
    void delay(wait).then(() => {
      importTimer = false
      if (stopped || layout || unsupported || !importNeeded) return
      importNeeded = false
      deps.log('info', 'trying the sidebar layout import again')
      enqueue(retryImport)
    })
  }

  /**
   * The first record of a host, from this device's arrangement. Another
   * device that imported first wins: its record is read and shown instead.
   */
  async function importArrangement(arrangement: SidebarArrangement): Promise<void> {
    if (stopped) return
    if (!importReady()) {
      // The store's groups are not this device's saved ones yet: wait for the prefs.
      deps.log(
        'warn',
        "no shared sidebar layout, and this device's prefs are unread: not importing yet"
      )
      importNeeded = true
      return
    }
    importNeeded = false
    const next = applySidebarOp(emptySidebarLayout(), { op: 'arrangeProjects', arrangement })
    const seq = watchSeq
    // Its echo is this device's own record, not another device's.
    inFlight = next
    const written = await deps.persistence.write(KEY, next, { expected: null, retrying: true })
    inFlight = null
    if (stopped) return
    if (written.success) {
      deviceOnly.length = 0
      importRetries = 0
      await landed(next, seq)
      const store = deps.readStore()
      if (!store) return
      knownIds = idsOf(store.projectIds)
      // Only an edit made while the import was out goes now: the store still showing the
      // imported arrangement is no edit, and another device's record read meanwhile shows.
      observed = arrangement
      if (!sameArrangement(store.arrangement, arrangement)) storeChanged()
      return
    }
    if (written.code !== 'STORE_CAS_FAILED') {
      deps.log(
        'warn',
        `importing the sidebar layout failed: ${written.error ?? written.code ?? 'unknown'}; trying again`
      )
      importNeeded = true
      scheduleImportRetry()
      return
    }
    deps.log('info', 'another device imported the sidebar layout first; showing its order')
    await reconcile()
  }

  /**
   * A write of `next` landed. A watch frame that came while it was out and
   * brought another value may be newer than this write: the host is read
   * then, instead of showing `next` over it.
   */
  async function landed(next: SidebarLayoutRecord, seq: number): Promise<void> {
    if (watchSeq !== seq && JSON.stringify(lastWatched) !== JSON.stringify(next)) {
      // The watched value stays shown (it may be newer) until the read says what the host holds.
      await reconcile()
      return
    }
    hostValue = next
    setLayout(next)
  }

  /** The record may be gone (or the host failed to read it for the watch): a read tells which. */
  async function confirmGone(): Promise<void> {
    let outcome = await read()
    // A failed read leaves the key unhydrated, and frames alone do not hydrate it: read
    // again with the usual waits until it lands.
    for (let attempt = 0; outcome === 'failed' && !stopped; attempt++) {
      await delay(retryWait(attempt))
      if (stopped) return
      outcome = await read()
    }
    if (stopped || outcome !== 'absent') {
      if (outcome === 'read') push()
      return
    }
    deps.log('info', "the shared sidebar layout is gone; importing this device's order")
    await retryImport()
  }

  /** The import that did not land, tried again: read first, so a record made meanwhile wins. */
  async function retryImport(): Promise<void> {
    if (!importReady()) {
      importNeeded = true
      return
    }
    let outcome = await read()
    // A failed read leaves the key unhydrated: read again with the usual waits.
    for (let attempt = 0; outcome === 'failed' && !stopped; attempt++) {
      await delay(retryWait(attempt))
      if (stopped) return
      outcome = await read()
    }
    if (stopped || outcome === 'unsupported') return
    if (outcome === 'read') return push()
    const store = deps.readStore()
    if (store) await importArrangement(store.arrangement)
  }

  function storeChanged(): void {
    if (applying || stopped || unsupported) return
    if (!layout) {
      if (importNeeded) {
        importNeeded = false
        enqueue(retryImport)
      }
      return
    }
    const store = deps.readStore()
    if (!store) return
    // The project set changed (a registry list, an add or a delete): take the
    // record's arrangement, so a project another device grouped keeps its group.
    if (idsOf(store.projectIds) !== knownIds) {
      // A registry arrival is not an edit. Taken as seen now, so a move the user then makes
      // of a project listed meanwhile queues as an edit of its own (with that project).
      const known = new Set<string>(knownIds ? (JSON.parse(knownIds) as string[]) : [])
      for (const id of store.projectIds) if (!known.has(id)) arrivals.add(id)
      knownIds = idsOf(store.projectIds)
      observed = store.arrangement
      push()
      return
    }
    // Only a change of the store's arrangement is an edit: a selection or a field change
    // must not write an arrangement the store shows while a newer one waits to show.
    const before = observed
    observed = store.arrangement
    if (before && sameArrangement(before, store.arrangement)) return
    // A project listed meanwhile that this edit moved is the user's to place from now on.
    if (before) {
      // Two neighbours that swap both look moved alone: when a project already listed did, it
      // is the one the user moved, and an arrival it passed keeps the record's place.
      const knownMoved = store.projectIds.some(
        (id) => !arrivals.has(id) && movedAlone(before, store.arrangement, id)
      )
      for (const id of arrivals) {
        const moved = knownMoved
          ? placeOf(before, id).container !== placeOf(store.arrangement, id).container
          : movedAlone(before, store.arrangement, id)
        if (moved) arrivals.delete(id)
      }
    }
    // With a write out, an edit back to the confirmed arrangement still goes: the write
    // in flight would otherwise leave the host on the arrangement in between.
    if (
      tasks === 0 &&
      sameArrangement(projectArrangement(layout, store.projectIds), store.arrangement)
    ) {
      return
    }
    // An edit is made on what the store shows: a remote arrangement that came after that (its
    // push waiting on the queue) makes the edit stale, even if it came before this change.
    const remoteSeq = shownRemoteSeq
    const editIds = new Set(store.projectIds.filter((id) => !arrivals.has(id)))
    enqueue(async () => {
      // An earlier queued write may have landed this arrangement already.
      const now = deps.readStore()
      if (!layout || !now) return
      if (sameArrangement(projectArrangement(layout, now.projectIds), now.arrangement)) return
      if (remoteArrangementSeq !== remoteSeq) {
        // Another device changed the arrangement after this edit was made: written now it would
        // undo that change, so the host's arrangement shows instead (once the queue drains).
        deps.log('warn', 'another device changed the project list first; showing its order')
        push()
        return
      }
      // Projects listed since the edit, or listed meanwhile and not moved by the user (a
      // registry arrival), are not part of it: their place stays the record's, which shows
      // once the queue drains.
      await commit(
        { op: 'arrangeProjects', arrangement: restrictTo(now.arrangement, editIds) },
        layout
      )
    })
  }

  async function start(): Promise<void> {
    let outcome = await read()
    for (let attempt = 0; outcome === 'failed' && !stopped; attempt++) {
      if (attempt === READ_RETRY_MS.length) {
        deps.log(
          'error',
          'the sidebar layout stays unreadable; group and order edits stay on this device meanwhile'
        )
      }
      await delay(retryWait(attempt))
      if (stopped) return
      outcome = await read()
    }
    if (stopped) return
    unwatch = deps.persistence.watchShared?.(KEY, (change) => {
      if (stopped) return
      if (!change.exists) {
        // An unreadable (later version) record going away is a deletion to confirm too.
        if (layout || unsupported) enqueue(confirmGone)
        return
      }
      watchSeq += 1
      lastWatched = change.data
      if (holdHostValue(change.data) === 'read') push()
    })
    if (outcome === 'unsupported') return
    if (outcome === 'absent') {
      const store = deps.readStore()
      if (!store) return
      deps.log(
        'info',
        `no shared sidebar layout yet; importing this device's ${store.projectIds.length} projects`
      )
      // The store is read when the import runs: prefs recovered meanwhile bring their groups.
      enqueue(async () => {
        const now = deps.readStore()
        if (now) await importArrangement(now.arrangement)
      })
      return
    }
    const store = deps.readStore()
    if (store) knownIds = idsOf(store.projectIds)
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
    idle: async () => {
      // A task can queue another (an edit made while a write was out): wait for all of them.
      while (tasks > 0) await queue
    },
    stop: () => {
      stopped = true
      sharedLayoutActive = false
      unwatch?.()
    },
    current: () => layout
  }
}

/** Where `arrangement` lists `id`: its group (`''` ungrouped), and that list. */
function placeOf(
  arrangement: SidebarArrangement,
  id: string
): { container: string | undefined; list: string[] } {
  if (arrangement.ungrouped.includes(id)) return { container: '', list: arrangement.ungrouped }
  const group = arrangement.groups.find((g) => g.projectIds.includes(id))
  return group
    ? { container: group.id, list: group.projectIds }
    : { container: undefined, list: [] }
}

/**
 * `id` moved from `before` to `after` by itself: another group, or another place in its list
 * while the rest of that list kept its order (a project moved past it shifts it, but is not it).
 */
function movedAlone(before: SidebarArrangement, after: SidebarArrangement, id: string): boolean {
  const was = placeOf(before, id)
  const now = placeOf(after, id)
  if (was.container !== now.container) return true
  if (was.container === undefined || was.list.indexOf(id) === now.list.indexOf(id)) return false
  const others = (list: string[]) => JSON.stringify(list.filter((other) => other !== id))
  return others(was.list) === others(now.list)
}

/** `arrangement` with only the projects in `ids` (the rest keep their entries when written). */
function restrictTo(arrangement: SidebarArrangement, ids: ReadonlySet<string>): SidebarArrangement {
  return {
    groups: arrangement.groups.map((group) => ({
      ...group,
      projectIds: group.projectIds.filter((id) => ids.has(id))
    })),
    ungrouped: arrangement.ungrouped.filter((id) => ids.has(id))
  }
}

function describe(error: unknown): string {
  return error instanceof Error ? error.message : String(error)
}
