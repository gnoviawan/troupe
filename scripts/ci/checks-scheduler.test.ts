import { describe, expect, it } from 'vitest'
import { type CheckResult, runChecksWithLimit } from './checks-scheduler'

const CHECKS = {
  rebrand: 'bun run rebrand --check',
  biome: 'bun run ci',
  'tsc:web': 'bun run typecheck:web'
}
const NAMES = Object.keys(CHECKS)

/**
 * A deferred promise. The project's TypeScript lib is ES2022, which predates
 * `Promise.withResolvers`, so the executor form is used here.
 */
function deferred(): { promise: Promise<void>; resolve: () => void } {
  let resolve!: () => void
  const promise = new Promise<void>((res) => {
    resolve = res
  })
  return { promise, resolve }
}

function result(name: string, ok = true): CheckResult {
  return { name, ok, ms: 1, output: `${name} output` }
}

describe('runChecksWithLimit', () => {
  it('never runs more than the limit at once', async () => {
    let inFlight = 0
    let peak = 0
    const firstStarted = deferred()
    const release = deferred()
    const runner = async (name: string): Promise<CheckResult> => {
      inFlight += 1
      peak = Math.max(peak, inFlight)
      firstStarted.resolve()
      await release.promise
      inFlight -= 1
      return result(name)
    }

    const done = runChecksWithLimit(CHECKS, NAMES, 1, runner)
    await firstStarted.promise
    expect(peak).toBe(1)

    release.resolve()
    const results = await done
    expect(results).toHaveLength(3)
    expect(peak).toBe(1)
  })

  it('runs up to the limit at once', async () => {
    let inFlight = 0
    let peak = 0
    const secondStarted = deferred()
    const release = deferred()
    const runner = async (name: string): Promise<CheckResult> => {
      inFlight += 1
      peak = Math.max(peak, inFlight)
      if (inFlight === 2) secondStarted.resolve()
      await release.promise
      inFlight -= 1
      return result(name)
    }

    const done = runChecksWithLimit(CHECKS, NAMES, 2, runner)
    await secondStarted.promise
    expect(peak).toBe(2)

    release.resolve()
    await done
  })

  it('keeps the results in the requested order, whatever order they finish in', async () => {
    const gates = new Map(NAMES.map((name) => [name, deferred()]))
    const allStarted = deferred()
    let started = 0
    const completed: string[] = []
    const runner = async (name: string): Promise<CheckResult> => {
      started += 1
      if (started === NAMES.length) allStarted.resolve()
      await gates.get(name)?.promise
      completed.push(name)
      return result(name)
    }

    const done = runChecksWithLimit(CHECKS, NAMES, 3, runner)
    await allStarted.promise
    // Finish them in the reverse of the requested order.
    for (const name of [...NAMES].reverse()) gates.get(name)?.resolve()

    const results = await done
    expect(completed).toEqual([...NAMES].reverse())
    expect(results.map((entry) => entry.name)).toEqual(NAMES)
  })

  it('runs every check even when one fails', async () => {
    const started: string[] = []
    const runner = async (name: string): Promise<CheckResult> => {
      started.push(name)
      return result(name, name !== 'biome')
    }

    const results = await runChecksWithLimit(CHECKS, NAMES, 2, runner)

    expect([...started].sort()).toEqual([...NAMES].sort())
    expect(results.filter((entry) => !entry.ok)).toHaveLength(1)
  })

  it('treats a limit below one as one', async () => {
    let inFlight = 0
    let peak = 0
    const firstStarted = deferred()
    const release = deferred()
    const runner = async (name: string): Promise<CheckResult> => {
      inFlight += 1
      peak = Math.max(peak, inFlight)
      firstStarted.resolve()
      await release.promise
      inFlight -= 1
      return result(name)
    }

    const done = runChecksWithLimit(CHECKS, NAMES, 0, runner)
    await firstStarted.promise
    expect(peak).toBe(1)

    release.resolve()
    await done
  })
})
