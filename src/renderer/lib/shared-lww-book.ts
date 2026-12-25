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
 * (`apps/rune/crates/app/src/sync_lost_write.rs`). A list has no fields to
 * merge and is sent as it is.
 */

import { deepEqual, isRecord } from './shared-key-watch'

/** `theirs` with what `ours` changed since `from`. */
function merge(from: unknown, theirs: unknown, ours: unknown): Record<string, unknown> | null {
  if (!isRecord(from) || !isRecord(theirs) || !isRecord(ours)) return null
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
function uncontested(held: Record<string, unknown>, now: unknown, sent: unknown): unknown {
  if (!isRecord(now) || !isRecord(sent)) return sent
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
function unsentOver(
  held: Record<string, unknown>,
  now: unknown,
  sent: unknown,
  wanted: unknown
): unknown {
  if (!isRecord(now) || !isRecord(sent) || !isRecord(wanted)) return wanted
  const out = { ...wanted }
  for (const [field, value] of Object.entries(now)) {
    if (!deepEqual(held[field], value) && !deepEqual(sent[field], value)) out[field] = value
  }
  return out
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
    const records = isRecord(now) && isRecord(sent)
    if (now !== undefined && !records && !deepEqual(now, sent)) return false
    const held = this.held.get(key)
    const agreed = isRecord(held) ? held : {}
    // First what the failed write changed, then the changes after it that could not be sent.
    const withSent = merge(agreed, now, uncontested(agreed, now, sent)) ?? sent
    const under = merge(sent, withSent, unsentOver(agreed, now, sent, wanted)) ?? wanted
    this.owed.set(key, { sent: now ?? under, wanted: under })
    this.set(this.held, key, now)
    return true
  }

  /** What to send for `data`, which the page built from `from`. */
  toSend(key: string, from: unknown, data: unknown): unknown {
    const under = this.owed.get(key)?.wanted ?? this.held.get(key)
    return merge(from, under, data) ?? data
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
