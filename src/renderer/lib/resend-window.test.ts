import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { HARMFUL_TWICE, RESEND_WINDOW_MS } from './resend-window'

const source = (path: string): string => readFileSync(resolve(process.cwd(), path), 'utf8')

const constant = (path: string, name: string): number =>
  Number(source(path).match(new RegExp(`const ${name}: \\w+ = (\\d+);`))?.[1])

describe('the window for sending a command again', () => {
  it('ends before the host forgets the id', () => {
    const retention = constant('src-tauri/src/web/config.rs', 'DEFAULT_RECEIPT_RETENTION_SECS')
    const factor = constant('src-tauri/src/web/command_ledger.rs', 'BARE_HORIZON_FACTOR')
    expect(RESEND_WINDOW_MS + 5 * 60_000).toBeLessThanOrEqual(retention * factor * 1000)
  })

  it('gives up only what the Rune client gives up', () => {
    const rule = source('apps/rune/crates/client/src/ws.rs').split('fn runs_twice_with_harm')[1]
    const kinds = rule.slice(0, rule.indexOf('\n}')).match(/[A-Z]\w+(?=\s*(?:\||=> true))/g) ?? []
    const names = kinds.map((kind) => kind.replace(/(?!^)([A-Z])/g, '_$1').toLowerCase())
    expect(names.length).toBeGreaterThan(10)
    expect([...HARMFUL_TWICE].filter((kind) => !names.includes(kind))).toEqual([])
  })
})
