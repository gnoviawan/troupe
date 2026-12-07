/**
 * Convert a Bombadil `trace.jsonl` (from `bombadil trace --json <trace.bin>`)
 * into `states.jsonl`, with one normalized `UiState` and the action that led
 * to it per line.
 *
 * CLI usage:
 *   bun tools/bombadil/states.ts <trace.jsonl|run-dir> [states.jsonl]
 *   bun tools/bombadil/states.ts <trace.jsonl> --out -   # write to stdout
 */

import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import {
  type EscapeOutcome,
  type EscapeProbeRecord,
  escapeProbeOutcome,
  isEscapeProbeRecord,
  type UnrecordedReason
} from './escape-probe'
import { type ClickFingerprint, fingerprintControl } from './snapshot'
import { fingerprint, isUiState, type UiClient, type UiState } from './ui-state'

export type StateRecord = UiState & {
  index: number
  timestamp: number | null
  fingerprint: string
  action: string | null
  violations: string[]
  /** The Escape probe record, on the state the probe action produced, when it is this probe's. */
  escapeProbe?: EscapeProbeRecord
}

const KEY_NAMES: Record<number, string> = {
  8: 'Backspace',
  9: 'Tab',
  13: 'Enter',
  27: 'Escape',
  32: 'Space',
  37: 'ArrowLeft',
  38: 'ArrowUp',
  39: 'ArrowRight',
  40: 'ArrowDown',
  46: 'Delete'
}

function formatClickLike(kind: string, payload: unknown): string {
  if (typeof payload !== 'object' || payload === null) return kind
  const obj = payload as { fingerprint?: ClickFingerprint; point?: { x?: number; y?: number } }
  if (obj.fingerprint) {
    const { role, name } = fingerprintControl(obj.fingerprint)
    if (name) return `${kind}(${role}, ${JSON.stringify(name)})`
  }
  if (obj.point && typeof obj.point.x === 'number' && typeof obj.point.y === 'number') {
    return `${kind}(${Math.round(obj.point.x)}, ${Math.round(obj.point.y)})`
  }
  return kind
}

export function formatAction(action: unknown): string | null {
  if (action === null || action === undefined) return null
  if (typeof action === 'string') return action
  if (typeof action !== 'object') return String(action)
  const record = action as Record<string, unknown>
  const [kind] = Object.keys(record)
  if (!kind) return null
  const payload = record[kind]

  if (kind === 'Custom' && typeof payload === 'object' && payload !== null) {
    const custom = payload as { name?: string; arguments?: unknown[]; args?: unknown[] }
    const name = custom.name ?? 'custom'
    const args = Array.isArray(custom.arguments)
      ? custom.arguments
      : Array.isArray(custom.args)
        ? custom.args
        : []
    if (name === 'pressByName' && args.length >= 2 && typeof args[0] === 'string') {
      return `pressByName(${args[0]}, ${JSON.stringify(args[1])})`
    }
    return `${name}(${args.map((a) => JSON.stringify(a)).join(', ')})`
  }
  if (kind === 'Click' || kind === 'DoubleClick') {
    return formatClickLike(kind, payload)
  }
  if (kind === 'TypeText' && typeof payload === 'object' && payload !== null) {
    const text = (payload as { text?: unknown }).text
    return `TypeText(${JSON.stringify(typeof text === 'string' ? text : '')})`
  }
  if (kind === 'PressKey' && typeof payload === 'object' && payload !== null) {
    const code = (payload as { code?: unknown }).code
    if (typeof code === 'number') {
      return `PressKey(${KEY_NAMES[code] ?? code})`
    }
  }
  if (
    (kind === 'ScrollUp' || kind === 'ScrollDown') &&
    typeof payload === 'object' &&
    payload !== null
  ) {
    const distance = (payload as { distance?: unknown }).distance
    if (typeof distance === 'number') return `${kind}(${Math.round(distance)})`
  }
  return `${kind}(${JSON.stringify(payload)})`
}

function formatViolation(entry: unknown): string {
  if (typeof entry === 'string') return entry
  if (typeof entry !== 'object' || entry === null) return String(entry)
  const v = entry as Record<string, unknown>
  if (typeof v.property === 'string') return v.property
  if (typeof v.name === 'string') return v.name
  const keys = Object.keys(v)
  if (keys.length === 1) {
    const key = keys[0]!
    const inner = v[key]
    if (typeof inner === 'object' && inner !== null) {
      const innerObj = inner as Record<string, unknown>
      if (typeof innerObj.name === 'string') return innerObj.name
      if (typeof innerObj.message === 'string') return `${key}: ${innerObj.message}`
    }
    return key
  }
  return JSON.stringify(entry)
}

const KNOWN_CONSOLE_MESSAGES: readonly RegExp[] = [
  /^Failed to load terminal layout: Key not found: terminals\/[^\s]+$/,
  /^Failed to fetch (branches|stashes): Error: fatal: not a git repository \(or any of the parent directories\): \.git$/
]

/**
 * Match only the pre-existing messages documented in README.md. Every captured
 * console entry must carry a string message that matches; an entry of any
 * other shape makes the whole violation unknown.
 */
export function isKnownConsoleViolation(entry: unknown): boolean {
  if (
    !entry ||
    typeof entry !== 'object' ||
    (entry as { name?: string }).name !== 'noConsoleErrors'
  )
    return false
  const messages: string[] = []
  let malformed = false
  const visit = (value: unknown): void => {
    if (!value || typeof value !== 'object') return
    if (Array.isArray(value)) {
      value.forEach(visit)
      return
    }
    const obj = value as Record<string, unknown>
    if (obj.name === 'consoleErrors') {
      if (!Array.isArray(obj.value)) {
        malformed = true
        return
      }
      for (const error of obj.value as unknown[]) {
        const message = (error as { message?: unknown } | null)?.message
        if (typeof message === 'string') messages.push(message)
        else malformed = true
      }
      return
    }
    Object.values(obj).forEach(visit)
  }
  visit(entry)
  return (
    !malformed &&
    messages.length > 0 &&
    messages.every((message) => KNOWN_CONSOLE_MESSAGES.some((known) => known.test(message)))
  )
}

/** Only console errors can be known; every other violation is unknown. */
export function isKnownViolation(entry: unknown): boolean {
  return isKnownConsoleViolation(entry)
}

/** One line of `escape-observations.jsonl`: what one Escape probe saw. */
export type EscapeObservation = {
  index: number
  seq: number | null
  client: UiClient | null
  /** The target dialog: the record's, or for an unrecorded probe the dialog on the state before it. */
  dialog: string | null
  outcome: EscapeOutcome
  reason: UnrecordedReason | null
  presses: number
  focusTag: string | null
  focusRole: string | null
  focusName: string | null
  elapsedMs: number[]
  removed: string[][]
}

interface RawTraceLine {
  index?: number
  metadata?: {
    timestamp?: number | { secs?: number; nanos?: number }
    action?: unknown
    snapshots?: Array<{ name?: string; value?: unknown }>
    violations?: unknown[]
  }
}

function parseTimestamp(raw: unknown): number | null {
  if (typeof raw === 'number' && Number.isFinite(raw)) return raw
  if (typeof raw === 'object' && raw !== null) {
    const ts = raw as { secs?: number; nanos?: number }
    if (typeof ts.secs === 'number') {
      return ts.secs * 1000 + Math.floor((ts.nanos ?? 0) / 1_000_000)
    }
  }
  return null
}

function isEscapeProbeAction(action: unknown): boolean {
  if (typeof action !== 'object' || action === null || !('Custom' in action)) return false
  const custom = (action as { Custom?: { name?: unknown } }).Custom
  return custom?.name === 'escapeProbe'
}

export function parseTraceLine(line: string): StateRecord | null {
  return parseTraceRow(JSON.parse(line) as RawTraceLine)
}

function parseTraceRow(row: RawTraceLine): StateRecord | null {
  const md = row.metadata
  if (!md || !Array.isArray(md.snapshots)) return null
  const snap = md.snapshots.find((s) => s.name === 'uiState')
  if (!snap || !isUiState(snap.value)) return null

  const state: UiState = snap.value
  const violations = Array.isArray(md.violations) ? md.violations.map(formatViolation) : []
  const record: StateRecord = {
    ...state,
    index: typeof row.index === 'number' ? row.index : 0,
    timestamp: parseTimestamp(md.timestamp),
    fingerprint: fingerprint(state),
    action: formatAction(md.action),
    violations
  }
  if (isEscapeProbeAction(md.action)) {
    const probe = md.snapshots.find((s) => s.name === 'escapeProbe')?.value
    if (isEscapeProbeRecord(probe)) record.escapeProbe = probe
  }
  return record
}

export type ViolationTally = { total: number; known: number }

export interface ConvertResult {
  written: number
  skipped: number
  /** Lines that were not JSON; their violations, if any, cannot be read. */
  malformed: number
  violations: number
  known: number
  unknown: number
  byKind: Record<string, ViolationTally>
  records: StateRecord[]
  observations: EscapeObservation[]
}

export function convertTraceJsonl(text: string, sourceLabel = '<input>'): ConvertResult {
  const lines = text.split(/\r?\n/)
  const records: StateRecord[] = []
  const observations: EscapeObservation[] = []
  let lastSeq = 0
  const byKind: Record<string, ViolationTally> = {}
  let skipped = 0
  let malformed = 0
  let violations = 0
  let known = 0

  for (let i = 0; i < lines.length; i++) {
    const raw = lines[i]?.trim()
    if (!raw) continue
    let row: RawTraceLine
    try {
      row = JSON.parse(raw) as RawTraceLine
    } catch {
      skipped++
      malformed++
      console.error(`[bombadil:states] skipping malformed line ${i + 1} in ${sourceLabel}`)
      continue
    }
    const record = parseTraceRow(row)
    const previous = records.at(-1) ?? null
    if (record) records.push(record)
    else skipped++
    if (isEscapeProbeAction(row.metadata?.action)) {
      const probe = record?.escapeProbe ?? null
      const { outcome, reason } = escapeProbeOutcome(probe, lastSeq)
      const fresh = probe !== null && reason !== 'stale'
      if (fresh) lastSeq = probe.seq
      // A record left from an earlier probe never rides on this state.
      else if (record) delete record.escapeProbe
      const first = fresh ? probe.presses[0]?.before : undefined
      observations.push({
        index: typeof row.index === 'number' ? row.index : i,
        seq: fresh ? probe.seq : null,
        client: record?.client ?? previous?.client ?? null,
        dialog: fresh ? probe.dialog : (previous?.dialog ?? null),
        outcome,
        reason,
        presses: fresh ? probe.presses.length : 0,
        focusTag: first?.focusTag ?? null,
        focusRole: first?.focusRole ?? null,
        focusName: first?.focusName ?? null,
        elapsedMs: fresh ? probe.presses.map((press) => press.elapsedMs) : [],
        removed: fresh ? probe.presses.map((press) => press.removed) : []
      })
    }
    // A violation on a row without a UiState is still counted, as unknown.
    const entries = Array.isArray(row.metadata?.violations) ? row.metadata.violations : []
    for (const entry of entries) {
      const kind = formatViolation(entry)
      const tally = byKind[kind] ?? { total: 0, known: 0 }
      byKind[kind] = tally
      tally.total++
      violations++
      if (record && isKnownViolation(entry)) {
        tally.known++
        known++
      }
    }
  }

  return {
    written: records.length,
    skipped,
    malformed,
    violations,
    known,
    unknown: violations - known,
    byKind,
    records,
    observations
  }
}

/** `K violations (J known, U unknown; kind known/total, ...)` for run summaries. */
export function formatViolationSummary(
  result: Pick<ConvertResult, 'violations' | 'known' | 'unknown' | 'byKind'>
): string {
  const kinds = Object.keys(result.byKind)
    .sort()
    .map((kind) => `${kind} ${result.byKind[kind]!.known}/${result.byKind[kind]!.total} known`)
  const detail = kinds.length > 0 ? `; ${kinds.join(', ')}` : ''
  return `${result.violations} violations (${result.known} known, ${result.unknown} unknown${detail})`
}

/**
 * `escape: <dialog> C closed/O open/U unrecorded; ...` per target dialog, for
 * run summaries. Escape outcomes are observations, not violations.
 */
export function formatEscapeSummary(observations: readonly EscapeObservation[]): string {
  if (observations.length === 0) return 'escape: no probes'
  const byDialog = new Map<string, Record<EscapeOutcome, number>>()
  for (const line of observations) {
    const key = line.dialog ?? '(no dialog)'
    const tally = byDialog.get(key) ?? { closed: 0, open: 0, unrecorded: 0 }
    tally[line.outcome]++
    byDialog.set(key, tally)
  }
  const parts = [...byDialog.keys()].sort().map((key) => {
    const t = byDialog.get(key)!
    return `${key} ${t.closed} closed/${t.open} open/${t.unrecorded} unrecorded`
  })
  return `escape: ${parts.join('; ')}`
}

/** `states.jsonl` -> `escape-observations.jsonl`, `react.states.jsonl` -> `react.escape-observations.jsonl`. */
export function escapeObservationsPath(statesPath: string): string {
  const base = path.basename(statesPath)
  const stem = base === 'states.jsonl' ? '' : base.replace(/(\.states)?\.jsonl$/, '.')
  return path.join(path.dirname(statesPath), `${stem}escape-observations.jsonl`)
}

function jsonLines(rows: readonly unknown[]): string {
  return rows.map((row) => `${JSON.stringify(row)}\n`).join('')
}

export function convertTraceJsonlFile(inputPath: string, outputPath: string | '-'): ConvertResult {
  const text = readFileSync(inputPath, 'utf8')
  const result = convertTraceJsonl(text, inputPath)
  const content = jsonLines(result.records)
  if (outputPath === '-') {
    process.stdout.write(content)
  } else {
    mkdirSync(path.dirname(outputPath), { recursive: true })
    const write = (file: string, body: string) =>
      writeFileSync(file, body, { encoding: 'utf8', mode: 0o600, flag: 'wx' })
    write(outputPath, content)
    write(escapeObservationsPath(outputPath), jsonLines(result.observations))
  }
  return result
}

function resolvePaths(argv: string[]): { inputPath: string; outputPath: string | '-' } {
  const positional: string[] = []
  let outFlag: string | undefined

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]!
    if (arg === '--help' || arg === '-h') {
      console.log(
        'Usage: bun tools/bombadil/states.ts <trace.jsonl|run-dir> [states.jsonl] [--out <path|->] [--stdout]'
      )
      process.exit(0)
    }
    if (arg === '--out' || arg === '-o') {
      const value = argv[++i]
      if (!value) throw new Error(`missing value for ${arg}`)
      outFlag = value
    } else if (arg === '--stdout') {
      outFlag = '-'
    } else {
      positional.push(arg)
    }
  }

  if (positional.length === 0) {
    throw new Error('input path (<trace.jsonl> or run directory) is required')
  }
  let inputPath = path.resolve(positional[0]!)
  if (!existsSync(inputPath)) {
    throw new Error(`input not found: ${inputPath}`)
  }
  if (statSync(inputPath).isDirectory()) {
    inputPath = path.join(inputPath, 'trace.jsonl')
    if (!existsSync(inputPath)) {
      throw new Error(`no trace.jsonl in directory: ${path.dirname(inputPath)}`)
    }
  }
  if (inputPath.endsWith('.bin')) {
    throw new Error(
      `expected trace.jsonl, got binary trace ${inputPath} (run "bombadil trace --json" first)`
    )
  }

  const outArg = outFlag ?? positional[1]
  if (outArg === '-') {
    return { inputPath, outputPath: '-' }
  }
  if (outArg) {
    return { inputPath, outputPath: path.resolve(outArg) }
  }
  const base = path.basename(inputPath)
  const defaultOut =
    base === 'trace.jsonl'
      ? path.join(path.dirname(inputPath), 'states.jsonl')
      : path.join(path.dirname(inputPath), `${base.replace(/\.jsonl$/, '')}.states.jsonl`)
  return { inputPath, outputPath: defaultOut }
}

if (import.meta.main) {
  try {
    const { inputPath, outputPath } = resolvePaths(process.argv.slice(2))
    const res = convertTraceJsonlFile(inputPath, outputPath)
    if (outputPath !== '-') {
      console.log(
        `wrote ${res.written} states (${res.skipped} skipped, ${formatViolationSummary(res)}; ${formatEscapeSummary(res.observations)}) -> ${outputPath}`
      )
    }
  } catch (error) {
    console.error(`[bombadil:states] ${error instanceof Error ? error.message : String(error)}`)
    process.exit(1)
  }
}
