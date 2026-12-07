/**
 * The Escape probe: one exploration action that presses Escape on the open
 * dialog and records what happened, as raw facts. Whether a dialog closes on
 * Escape is a product fact the audit reports and compares across clients; it
 * is not a pass/fail property of the run.
 *
 * Bombadil 0.8.0 takes the next state 5 s after a custom action starts, even
 * while the action still runs (measured), so the probe ends within a 4 s
 * budget and publishes its record on `window` as it goes.
 *
 * Keep this module browser-safe (no Node/Bun-only imports): the Bombadil spec
 * bundles it into the page.
 */

import {
  type EscapeFacts,
  escapeLayers,
  observeEscapeFacts,
  removedEscapeLayers
} from './escape-dom.ts'

/** A press is watched this long for the dialog to close or a layer to go. */
export const ESCAPE_PRESS_LIMIT_MS = 2_000
/** Presses allowed when earlier presses each visibly removed a layer of the dialog. */
export const ESCAPE_MAX_PRESSES = 3
/** The whole probe ends within this, under Bombadil's 5 s custom-action window. */
export const ESCAPE_PROBE_BUDGET_MS = 4_000
const POLL_MS = 50

export const ESCAPE_PROBE_KEY = '__bombadilEscapeProbe'
const ACTIVE_PROBE_KEY = '__bombadilEscapeProbeActive'
/** Session storage keeps the counter across page reloads, so a record left from before is stale. */
export const ESCAPE_SEQ_STORAGE_KEY = 'bombadil.escapeProbeSeq'

/** Where the synthetic Escape went: the page, a same-origin frame, or nowhere (cross-origin frame). */
export type KeyTarget = 'page' | 'frame' | 'none'

export type EscapePress = {
  before: EscapeFacts
  after: EscapeFacts
  elapsedMs: number
  /** Layers of the target dialog this press visibly removed (labels only). */
  removed: string[]
  keyTarget: KeyTarget
}

export type EscapeProbeRecord = {
  /** Counts up per probe within the browser tab. */
  seq: number
  /** The topmost dialog before the first press: the target. */
  dialog: string | null
  stack: string[]
  count: number
  presses: EscapePress[]
  /** The probe finished; false when the state was taken while it still ran. */
  complete: boolean
  /** A press was cut short by the budget before its 2 s were up. */
  truncated: boolean
}

export type EscapeOutcome = 'closed' | 'open' | 'unrecorded'
export type UnrecordedReason =
  | 'missing'
  | 'stale'
  | 'incomplete'
  | 'truncated'
  | 'no-dialog'
  | 'undelivered'

/** The target dialog is gone: its name is absent from the stack and the count dropped. */
export function dialogClosed(
  target: Pick<EscapeProbeRecord, 'dialog' | 'count'>,
  after: Pick<EscapeFacts, 'stack' | 'count'>
): boolean {
  return (
    target.dialog !== null && after.count < target.count && !after.stack.includes(target.dialog)
  )
}

/** The target dialog is still the topmost one and nothing was added or removed. */
function targetOnTop(
  target: Pick<EscapeProbeRecord, 'dialog' | 'count'>,
  after: Pick<EscapeFacts, 'stack' | 'count'>
): boolean {
  return after.stack.at(-1) === target.dialog && after.count === target.count
}

/**
 * `closed` when the last press left the target dialog absent from the stack
 * with fewer dialogs open. `unrecorded` when there is no record, a record from
 * an earlier probe (`seq` not above `lastSeq`), a record the state caught
 * mid-probe, a press the budget cut, or a key that could not be delivered.
 * Anything else (the dialog stayed, was swapped, or more dialogs opened) is
 * `open`.
 */
export function escapeProbeOutcome(
  record: EscapeProbeRecord | null,
  lastSeq: number
): { outcome: EscapeOutcome; reason: UnrecordedReason | null } {
  const unrecorded = (reason: UnrecordedReason) => ({ outcome: 'unrecorded' as const, reason })
  if (!record) return unrecorded('missing')
  if (record.seq <= lastSeq) return unrecorded('stale')
  if (!record.complete) return unrecorded('incomplete')
  if (record.dialog === null) return unrecorded('no-dialog')
  const last = record.presses.at(-1)
  if (!last) return unrecorded('incomplete')
  if (record.presses.some((press) => press.keyTarget === 'none')) return unrecorded('undelivered')
  if (dialogClosed(record, last.after)) return { outcome: 'closed', reason: null }
  if (record.truncated) return unrecorded('truncated')
  return { outcome: 'open', reason: null }
}

/**
 * Escape as a keyboard press on the focused element, as a real key goes: into
 * a focused same-origin frame's own focused element. A real key into a
 * cross-origin frame never reaches the page, and a synthetic one cannot
 * follow it, so nothing is sent.
 */
function dispatchEscape(document: Document, window: Window): KeyTarget {
  let doc = document
  let win = window
  let active = document.activeElement
  let keyTarget: KeyTarget = 'page'
  while (active?.tagName === 'IFRAME') {
    const frame = active as HTMLIFrameElement
    let inner: Document | null = null
    try {
      inner = frame.contentDocument
    } catch {
      inner = null
    }
    if (!inner || !frame.contentWindow) return 'none'
    doc = inner
    win = frame.contentWindow
    active = inner.activeElement
    keyTarget = 'frame'
  }
  const target = active && active !== doc.documentElement ? active : (doc.body ?? doc)
  for (const type of ['keydown', 'keyup']) {
    const event = new (win as Window & typeof globalThis).KeyboardEvent(type, {
      key: 'Escape',
      code: 'Escape',
      bubbles: true,
      cancelable: true,
      composed: true,
      view: win
    })
    Object.defineProperty(event, 'keyCode', { get: () => 27 })
    Object.defineProperty(event, 'which', { get: () => 27 })
    target.dispatchEvent(event)
  }
  return keyTarget
}

function sleep(window: Window, ms: number): Promise<void> {
  return new Promise((resolve) => window.setTimeout(resolve, ms))
}

type ProbeWindow = Window & {
  [ESCAPE_PROBE_KEY]?: EscapeProbeRecord
  [ACTIVE_PROBE_KEY]?: number
}

function nextSeq(window: ProbeWindow): number {
  let previous = window[ESCAPE_PROBE_KEY]?.seq ?? 0
  try {
    const stored = Number(window.sessionStorage.getItem(ESCAPE_SEQ_STORAGE_KEY) ?? 0)
    if (Number.isFinite(stored)) previous = Math.max(previous, stored)
  } catch {
    // No session storage: the window record alone counts.
  }
  const seq = previous + 1
  try {
    window.sessionStorage.setItem(ESCAPE_SEQ_STORAGE_KEY, String(seq))
  } catch {
    // See above.
  }
  return seq
}

/**
 * Press Escape on the topmost dialog once, and again (at most three presses)
 * only while each press visibly removed a layer of that dialog and left it on
 * top. A newer probe supersedes this one: it stops pressing and publishing.
 */
export async function runEscapeProbe(
  document: Document,
  window: Window,
  budgetMs = ESCAPE_PROBE_BUDGET_MS
): Promise<EscapeProbeRecord> {
  const probeWindow = window as ProbeWindow
  const now = () => window.performance.now()
  const startedAt = now()
  const seq = nextSeq(probeWindow)
  probeWindow[ACTIVE_PROBE_KEY] = seq
  const current = () => probeWindow[ACTIVE_PROBE_KEY] === seq
  const start = observeEscapeFacts(document, window)
  const record: EscapeProbeRecord = {
    seq,
    dialog: start.stack.at(-1) ?? null,
    stack: start.stack,
    count: start.count,
    presses: [],
    complete: false,
    truncated: false
  }
  const publish = () => {
    if (current()) probeWindow[ESCAPE_PROBE_KEY] = structuredClone(record)
  }
  publish()

  let before = start
  for (let press = 0; record.dialog !== null && press < ESCAPE_MAX_PRESSES; press++) {
    const layers = escapeLayers(document, window)
    const pressedAt = now()
    const waitUntil = Math.min(pressedAt + ESCAPE_PRESS_LIMIT_MS, startedAt + budgetMs)
    const keyTarget = dispatchEscape(document, window)
    let after = observeEscapeFacts(document, window)
    let closed = false
    let removed: string[] = []
    const look = () => {
      after = observeEscapeFacts(document, window)
      closed = dialogClosed(record, after)
      removed =
        !closed && targetOnTop(record, after) ? removedEscapeLayers(layers, document, window) : []
    }
    look()
    while (!closed && removed.length === 0 && now() < waitUntil) {
      await sleep(window, POLL_MS)
      if (!current()) return record
      look()
    }
    const elapsedMs = Math.round(now() - pressedAt)
    record.presses.push({ before, after, elapsedMs, removed, keyTarget })
    if (closed) break
    if (removed.length > 0 && press + 1 < ESCAPE_MAX_PRESSES) {
      publish()
      before = after
      continue
    }
    if (removed.length === 0 && elapsedMs < ESCAPE_PRESS_LIMIT_MS) record.truncated = true
    break
  }
  record.complete = true
  publish()
  return record
}

function isFacts(value: unknown): value is EscapeFacts {
  if (typeof value !== 'object' || value === null) return false
  const v = value as Record<string, unknown>
  return (
    Array.isArray(v.stack) &&
    v.stack.every((name) => typeof name === 'string') &&
    typeof v.count === 'number' &&
    typeof v.focusInside === 'boolean' &&
    (v.focusRole === null || typeof v.focusRole === 'string') &&
    typeof v.focusTag === 'string' &&
    (v.focusName === null || typeof v.focusName === 'string')
  )
}

const KEY_TARGETS: ReadonlySet<unknown> = new Set(['page', 'frame', 'none'])

/** Runtime guard for a probe record read back from a trace. */
export function isEscapeProbeRecord(value: unknown): value is EscapeProbeRecord {
  if (typeof value !== 'object' || value === null) return false
  const v = value as Record<string, unknown>
  return (
    typeof v.seq === 'number' &&
    (v.dialog === null || typeof v.dialog === 'string') &&
    Array.isArray(v.stack) &&
    v.stack.every((name) => typeof name === 'string') &&
    typeof v.count === 'number' &&
    typeof v.complete === 'boolean' &&
    typeof v.truncated === 'boolean' &&
    Array.isArray(v.presses) &&
    v.presses.every((press: unknown) => {
      if (typeof press !== 'object' || press === null) return false
      const p = press as Record<string, unknown>
      return (
        isFacts(p.before) &&
        isFacts(p.after) &&
        typeof p.elapsedMs === 'number' &&
        Array.isArray(p.removed) &&
        p.removed.every((label) => typeof label === 'string') &&
        KEY_TARGETS.has(p.keyTarget)
      )
    })
  )
}
