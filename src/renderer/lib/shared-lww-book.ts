/**
 * What a write of a `shared/lww` record must send so that it changes only what
 * this page changed.
 *
 * The page writes whole records, and the host keeps each field that is newer
 * than the revision a write names. Two cases break that on its own:
 *  - The host merged another device's field into this page's last write. The
 *    page may still hold the record from before, and its next write names the
 *    merged revision, so it would undo that field.
 *  - A write's reply was lost. The host may have taken it, and the next write
 *    over the old revision would lose to this page's own.
 *
 * So the fields this page changed go over what the host holds, and after a
 * failed write the key is read again first. Rune does the same
 * (`apps/rune/crates/app/src/sync_lost_write.rs`).
 *
 * The host takes a list as a whole: when another device changed it, the host
 * keeps its own and says so. A list whose items have an `id` (the agent
 * configs) is merged here by those ids and written again. Any other list is
 * sent as it is.
 */

import { deepEqual, isRecord } from './shared-key-watch'

type Fields = Record<string, unknown>

/** A record as it is, a list of items with an `id` by those ids, or null. */
function fieldsOf(data: unknown): Fields | null {
  if (isRecord(data)) return data
  if (!Array.isArray(data)) return null
  const out: Fields = {}
  for (const item of data) {
    if (!isRecord(item) || typeof item.id !== 'string') return null
    // As stored: the page's items can carry `undefined` fields, which are no change. The
    // prefix keeps ids that look like numbers in the order of the list, and the loader trims ids.
    out[`id:${item.id.trim()}`] = JSON.parse(JSON.stringify(item))
  }
  return out
}

/** `run` over the fields of three records, or of three lists; null for anything else. */
function byField(
  a: unknown,
  b: unknown,
  c: unknown,
  run: (a: Fields, b: Fields, c: Fields) => Fields
): Fields | unknown[] | null {
  const list = Array.isArray(a)
  if (Array.isArray(b) !== list || Array.isArray(c) !== list) return null
  const [x, y, z] = [fieldsOf(a), fieldsOf(b), fieldsOf(c)]
  if (!x || !y || !z) return null
  const out = run(x, y, z)
  return list ? Object.values(out) : out
}

/** `theirs` with what `ours` changed since `from`. */
function merge(from: unknown, theirs: unknown, ours: unknown): Fields | unknown[] | null {
  return byField(from, theirs, ours, mergeFields)
}

function mergeFields(from: Fields, theirs: Fields, ours: Fields): Fields {
  const out: Record<string, unknown> = {}
  for (const [field, value] of Object.entries(theirs)) {
    if (field in ours || !(field in from)) out[field] = value
  }
  for (const [field, value] of Object.entries(ours)) {
    if (!(field in from) || !deepEqual(from[field], value)) out[field] = value
  }
  return out
}

/**
 * `sent` with each field that changed on the host since `held`: that value, or
 * its removal, stands. A field that another device changed and set back looks
 * untouched, so `sent` wins there.
 */
function uncontested(held: Fields, now: Fields, sent: Fields): Fields {
  const out = { ...sent }
  for (const [field, value] of Object.entries(now)) {
    if (!(field in held) || !deepEqual(held[field], value)) out[field] = value
  }
  for (const field of Object.keys(held)) {
    if (!(field in now)) delete out[field]
  }
  return out
}

/**
 * `wanted`, where a field another device changed since `held` keeps its value:
 * the page was told that its own change of it failed. A field that holds what
 * `sent` stored was changed by this page alone.
 */
function unsentOver(held: Fields, now: Fields, sent: Fields, wanted: Fields): Fields {
  const out = { ...wanted }
  for (const [field, value] of Object.entries(now)) {
    if (!deepEqual(held[field], value) && !deepEqual(sent[field], value)) out[field] = value
  }
  return out
}

/** Nothing, as a list when `data` is one. */
function emptyLike(data: unknown): Fields | unknown[] {
  return Array.isArray(data) ? [] : {}
}

/** A write of a record on its way to the host. */
export interface LwwWrite {
  /** The record its changes count from. */
  from: unknown
  /** What it stores: `asked`, and older changes the page no longer shows. */
  data: unknown
  /** What the page asked to store last. */
  asked: unknown
}

export class SharedLwwBook {
  /** The record the page's next write is built from: last read, written or shown. */
  private readonly page = new Map<string, unknown>()
  /** What the host held at the revision the page knows. */
  private readonly held = new Map<string, unknown>()
  /** After a failed write: what was sent, which the host may have, and what it should hold. */
  private readonly owed = new Map<string, { sent: unknown; wanted: unknown }>()

  /** The key was read (`undefined`: it is absent), and the page shows that. */
  read(key: string, data: unknown): void {
    this.owed.delete(key)
    this.set(this.held, key, data)
    this.set(this.page, key, data)
  }

  /** The page shows a change another device made. */
  shown(key: string, data: unknown): void {
    this.set(this.page, key, data)
  }

  /** The page asks to store `data`. Returns the record it was built from. */
  take(key: string, data: unknown): unknown {
    const from = this.page.get(key)
    this.page.set(key, data)
    return from
  }

  /**
   * The page asks to store `data` while its debounced write `waiting` has not
   * gone out. Returns the one write that stores the changes of both.
   */
  takeOver(key: string, waiting: LwwWrite, data: unknown): LwwWrite {
    const shown = this.take(key, data)
    if (shown === waiting.asked) {
      // Built on what the page asked for last; the write may hold older changes as well.
      const both = merge(waiting.asked, waiting.data, data) ?? data
      return { from: waiting.from, data: both, asked: data }
    }
    // Another device's change was shown in between: each counts from its own record.
    const both = merge(shown, merge(waiting.from, shown, waiting.data), data) ?? data
    return { from: shown, data: both, asked: data }
  }

  /** The host never stores this write: the next one doesn't build on it. */
  refused(key: string, write: LwwWrite): void {
    if (this.page.get(key) === write.asked) this.set(this.page, key, write.from)
  }

  /** The last write failed, so the key must be read before the next one. */
  mustReread(key: string): boolean {
    return this.owed.has(key)
  }

  /**
   * The key was read again after a failed write. Returns whether its revision
   * may be used: not for a list that holds something else than this page sent,
   * where the host decides between the two.
   */
  reread(key: string, now: unknown): boolean {
    const owed = this.owed.get(key)
    if (!owed) return true
    const { sent, wanted } = owed
    const held = this.held.get(key)
    const agreed =
      fieldsOf(held) && Array.isArray(held) === Array.isArray(sent) ? held : emptyLike(sent)
    // First what the failed write changed, then the changes after it that could not be sent.
    const withSent = merge(agreed, now, byField(agreed, now, sent, uncontested))
    if (now !== undefined && !withSent && !deepEqual(now, sent)) return false
    const late = byField(now, sent, wanted, (now, sent, wanted) =>
      unsentOver(fieldsOf(agreed) ?? {}, now, sent, wanted)
    )
    const under = merge(sent, withSent ?? sent, late ?? wanted) ?? wanted
    this.owed.set(key, { sent: now ?? under, wanted: under })
    this.set(this.held, key, now)
    return true
  }

  /** What to send for `data`, which the page built from `from`. */
  toSend(key: string, from: unknown, data: unknown): unknown {
    const under = this.owed.get(key)?.wanted ?? this.held.get(key)
    return merge(from, under, data) ?? data
  }

  /**
   * For a write of the list `sent`: what to write next when the host answered
   * with `stored`, another device's list without this page's changes. They
   * count from the list the page showed and from what the host held before, so
   * each round starts from the same two.
   */
  listAgain(key: string, write: LwwWrite, sent: unknown): (stored: unknown) => unknown {
    const held = this.held.get(key) ?? []
    return (stored) => {
      if (!Array.isArray(sent)) return undefined
      const under = merge(held, stored, sent)
      const next = under && merge(write.from ?? [], under, write.data)
      return next && !deepEqual(next, stored) ? next : undefined
    }
  }

  /** The host answered a write; it holds `stored` now. */
  stored(key: string, stored: unknown): void {
    this.owed.delete(key)
    this.held.set(key, stored)
  }

  /** A write of `data` failed, or its reply was lost. */
  failed(key: string, data: unknown): void {
    this.owed.set(key, { sent: data, wanted: data })
  }

  /** `data` could not be sent: the next write stores its changes too. */
  unsent(key: string, data: unknown): void {
    this.owed.set(key, { sent: this.owed.get(key)?.sent ?? this.held.get(key), wanted: data })
  }

  /** The key was deleted. */
  deleted(key: string): void {
    for (const book of [this.page, this.held, this.owed]) book.delete(key)
  }

  private set(book: Map<string, unknown>, key: string, data: unknown): void {
    if (data === undefined) book.delete(key)
    else book.set(key, data)
  }
}
