import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, test } from 'vitest'
import { parse } from 'yaml'

// GitHub finds a cache by its key and by a hash of its path list. rust-cache
// builds that list from `workspaces`, so two jobs with one `shared-key` and
// different `workspaces` never see each other's cache: the restore logs "No cache
// found" and the job builds cold without failing.

type Step = { uses?: string; with?: Record<string, unknown> }
type Workflow = { jobs?: Record<string, { steps?: Step[] }> }
type Use = { where: string; workspaces: string; saves: boolean }

const WORKFLOWS = fileURLToPath(new URL('../../.github/workflows', import.meta.url))

function cachesByKey(): Map<string, Use[]> {
  const byKey = new Map<string, Use[]>()
  for (const file of readdirSync(WORKFLOWS).filter((name) => name.endsWith('.yml'))) {
    const workflow = parse(readFileSync(join(WORKFLOWS, file), 'utf8')) as Workflow
    for (const [job, { steps = [] }] of Object.entries(workflow.jobs ?? {})) {
      for (const step of steps) {
        const key = step.with?.['shared-key']
        if (!step.uses?.toLowerCase().startsWith('swatinem/rust-cache@') || !key) continue
        const use = {
          where: `${file} ${job}`,
          workspaces: String(step.with?.workspaces ?? '.').trim(),
          saves: step.with?.['save-if'] !== false
        }
        byKey.set(String(key), [...(byKey.get(String(key)) ?? []), use])
      }
    }
  }
  return byKey
}

describe('Rust caches with a shared key', () => {
  const byKey = cachesByKey()

  test('the workflows still share the caches this test covers', () => {
    expect([...byKey.keys()]).toEqual(
      expect.arrayContaining(['rust-checks', 'rust-windows-check', 'native', 'wasm'])
    )
  })

  for (const [key, uses] of byKey) {
    test(`${key}: every job that restores it lists the paths its saver lists`, () => {
      const savers = uses.filter((use) => use.saves)
      expect(savers.map((use) => use.where)).toHaveLength(1)
      const mismatched = uses.filter((use) => use.workspaces !== savers[0].workspaces)
      expect(mismatched.map((use) => use.where)).toEqual([])
    })
  }
})
