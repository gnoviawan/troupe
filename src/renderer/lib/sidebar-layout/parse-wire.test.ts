import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { parseSidebarLayout } from './parse'

/**
 * The record on the wire. The Rune model's `a_record_written_by_rune_is_the_value_react_sends_back`
 * serializes its parse of the same file and requires the identical JSON value: the host compares
 * a `shared/cas` write's `expected` with what it stores, so both clients must write one shape.
 */
const FIXTURE = join(
  __dirname,
  '../../../../tools/parity/fixtures/sidebar-layout/archived-record.json'
)

describe('parseSidebarLayout: the shared record on the wire', () => {
  const text = readFileSync(FIXTURE, 'utf8')
  const stored: unknown = JSON.parse(text)

  it('round-trips the record both clients write', () => {
    const parsed = parseSidebarLayout(stored)
    expect(JSON.parse(JSON.stringify(parsed))).toEqual(stored)
  })

  it('sends an epoch-ms archivedAt back as an integer, the way Rune now writes it', () => {
    const sent = JSON.stringify(parseSidebarLayout(stored))
    expect(sent).toContain('"archivedAt":1797780454787}')
    // The same record as an older Rune build wrote it (`…787.0`) parses to the same number, so
    // React's `expected` is `…787`; the host compares numbers by value (`cas_compare.rs`).
    const legacy = text.replace('1797780454787', '1797780454787.0')
    expect(JSON.stringify(parseSidebarLayout(JSON.parse(legacy)))).toBe(sent)
  })
})
