/**
 * Unit tests for the perf gate's comparison. `bun test tools/perf-android` runs this on its own:
 * it reads the two fixed result files in `__fixtures__` and asserts which row fails.
 *
 * `base.json` is a healthy pair of numbers. `head-open-regression.json` is the same run with every
 * measured open-chat frame 19 percent slower, the signature of a 50 ms sleep added to the
 * transcript fold, and the cold start unchanged.
 */

import { describe, expect, test } from 'bun:test'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import {
  type BenchmarkData,
  evaluate,
  type GateOptions,
  indexLeg,
  journeyOf,
  labelOf,
  legValue,
  MEASURES,
  markdown,
  median,
  percentile
} from './compare'

const FIXTURES = join(import.meta.dir, '__fixtures__')

async function load(name: string): Promise<BenchmarkData> {
  return (await Bun.file(join(FIXTURES, name)).json()) as BenchmarkData
}

function options(
  base: BenchmarkData[],
  head: BenchmarkData[],
  extra: Partial<GateOptions> = {}
): GateOptions {
  return {
    base: base.map((data, index) => ({ label: `A${index + 1}`, data })),
    head: head.map((data, index) => ({ label: `B${index + 1}`, data })),
    mode: 'Partial',
    ...extra
  }
}

const OPEN_P90 = MEASURES.find(
  (measure) =>
    measure.journey === 'openLongChat' &&
    measure.metric === 'frameOverrunMs' &&
    measure.stat === 'P90'
)

describe('leg statistics', () => {
  test('linear-interpolated percentiles match the arithmetic by hand', () => {
    const values = [45, 60, 75, 95, 120, 160, 210]
    expect(percentile(values, 0.5)).toBe(95)
    expect(percentile(values, 0.9)).toBeCloseTo(180, 6)
    expect(median([700, 728, 715, 745])).toBeCloseTo(721.5, 6)
  })

  test('the frame statistic is the percentile over every frame of the leg, not per iteration', () => {
    const data = {
      benchmarks: [
        {
          name: 'openLongChatPartial',
          sampledMetrics: {
            frameOverrunMs: {
              // Two iterations of seven frames. Their own P90s are 116 and 73, whose median is
              // 94.5; the P90 over all fourteen frames, the library's definition, is 88.
              runs: [
                [10, 20, 30, 40, 50, 60, 200],
                [10, 20, 30, 40, 50, 55, 100]
              ]
            }
          }
        }
      ]
    } as BenchmarkData
    const entry = indexLeg(data, 'Partial').get('openLongChat')
    expect(OPEN_P90).toBeDefined()
    expect(legValue(entry, OPEN_P90!)).toBeCloseTo(88, 6)
  })

  test('startup reads the per-iteration values when present and the aggregate otherwise', () => {
    const measure = MEASURES[0]!
    const withRuns = {
      name: 'coldStartPartial',
      metrics: { timeToInitialDisplayMs: { median: 1, runs: [700, 720, 740] } }
    }
    const aggregate = {
      name: 'coldStartPartial',
      metrics: { timeToInitialDisplayMs: { median: 712.5 } }
    }
    expect(legValue(withRuns, measure)).toBeCloseTo(720, 6)
    expect(legValue(aggregate, measure)).toBeCloseTo(712.5, 6)
    expect(legValue(undefined, measure)).toBeNull()
  })

  test('the journey is the benchmark name without its compilation mode', () => {
    expect(journeyOf('openLongChatPartial', 'Partial')).toBe('openLongChat')
    expect(journeyOf('openLongChatNone', 'Partial')).toBeNull()
  })
})

describe('the gate', () => {
  test("fails the row when head's openLongChat frameOverrunMs P90 is 19 percent worse", async () => {
    const result = evaluate(
      options([await load('base.json')], [await load('head-open-regression.json')])
    )

    expect(result.ok).toBe(false)
    expect(result.failures).toHaveLength(1)
    expect(result.failures[0]!.message).toContain('openLongChat frameOverrunMs P90')
    expect(result.failures[0]!.message).toContain('+19.0%')
    expect(result.failures[0]!.message).toContain('15.0% limit')

    const failing = result.rows.filter((row) => row.ruleBreached)
    expect(failing.map((row) => labelOf(row.measure))).toEqual(['frameOverrunMs P90'])
    expect(failing[0]!.ratio).toBeCloseTo(1.19, 3)
    // Cold start is untouched by the injected sleep and stays inside its own rule.
    const cold = result.rows.find((row) => row.measure.journey === 'coldStart')!
    expect(cold.ratio).toBeCloseTo(1, 6)
  })

  test('renders a red row and a fail verdict for the same pair', async () => {
    const pair = options([await load('base.json')], [await load('head-open-regression.json')])
    const text = markdown(evaluate(pair), pair)

    expect(text).toContain('## Perf gate: base against head')
    expect(text).toContain(
      '| Journey | Metric | A1 | B1 | Base | Head | Head/Base | A spread | B spread | Rule | Gate |'
    )
    expect(text).toContain('| 🟥 openLongChat | frameOverrunMs P90 |')
    expect(text).toContain('🟥 FAIL')
    expect(text).toContain('**Gate: fail.**')
    expect(text).toContain('✅ pass')
  })

  test('passes when base is compared with itself, at a ratio of 1', async () => {
    const data = await load('base.json')
    const result = evaluate(options([data], [data]))
    expect(result.ok).toBe(true)
    for (const row of result.rows) {
      if (row.ratio === null) continue
      expect(row.ratio).toBeCloseTo(1, 6)
    }
    const pair = options([data], [data])
    expect(markdown(evaluate(pair), pair)).toContain('**Gate: pass.**')
  })

  test('fails when a gated metric has no result at all', async () => {
    const base = await load('base.json')
    const head = {
      ...base,
      benchmarks: base.benchmarks?.filter((entry) => entry.name !== 'openLongChatPartial')
    }
    const pair = options([base], [head])
    const result = evaluate(pair)
    expect(result.ok).toBe(false)
    expect(result.failures[0]!.kind).toBe('missing')
    expect(markdown(result, pair)).toContain('| openLongChat | frameOverrunMs P90 |')
    expect(markdown(result, pair)).toContain('🟥 no result')
  })

  test('fails, not passes, when a gated base is at or below zero', () => {
    const leg = (p90: number): BenchmarkData => ({
      benchmarks: [
        { name: 'coldStartPartial', metrics: { timeToInitialDisplayMs: { runs: [600, 610] } } },
        { name: 'openLongChatPartial', sampledMetrics: { frameOverrunMs: { runs: [[p90]] } } }
      ]
    })
    const result = evaluate(options([leg(-1)], [leg(100)]))
    expect(result.ok).toBe(false)
    expect(
      result.failures.some((failure) => failure.message.includes('no ratio can be read'))
    ).toBe(true)

    const aa = evaluate(options([leg(-1), leg(3)], [leg(-1), leg(3)], { maxSpread: 0.05 }))
    expect(aa.ok).toBe(false)
    expect(aa.failures.some((failure) => failure.message.includes('cannot be read'))).toBe(true)
  })

  test('--max-spread fails an A-against-A pair whose legs move more than its limit', async () => {
    const data = await load('base.json')
    const shifted = await load('base.json')
    for (const entry of shifted.benchmarks ?? []) {
      for (const metric of Object.values(entry.sampledMetrics ?? {})) {
        metric.runs = (metric.runs as number[][]).map((run) => run.map((value) => value * 1.06))
      }
    }
    const path = join(tmpdir(), `perf-android-spread-${process.pid}.json`)
    await Bun.write(path, JSON.stringify(shifted))
    const shiftedLeg = (await Bun.file(path).json()) as BenchmarkData

    const wide = evaluate(options([data, shiftedLeg], [data, shiftedLeg], { maxSpread: 0.05 }))
    expect(wide.ok).toBe(false)
    expect(wide.failures.some((failure) => failure.kind === 'spread')).toBe(true)
    expect(wide.failures.some((failure) => failure.message.includes('A-against-A limit'))).toBe(
      true
    )

    expect(
      wide.failures.some((failure) =>
        failure.message.includes('moves 6.0% between the two A (base) legs, over the 5.0%')
      )
    ).toBe(true)

    const narrow = evaluate(options([data, data], [data, data], { maxSpread: 0.05 }))
    expect(narrow.ok).toBe(true)
  })

  test('--max-spread fails an A-against-A pair whose two sides read more than its limit apart', async () => {
    const data = await load('base.json')
    const slower = (await load('base.json')) as BenchmarkData
    for (const entry of slower.benchmarks ?? []) {
      for (const metric of Object.values(entry.sampledMetrics ?? {})) {
        metric.runs = (metric.runs as number[][]).map((run) => run.map((value) => value * 1.06))
      }
    }

    const result = evaluate(options([data, data], [slower, slower], { maxSpread: 0.05 }))
    expect(result.ok).toBe(false)
    const messages = result.failures.map((failure) => failure.message)
    expect(
      messages.some((message) => message.includes('openLongChat frameOverrunMs P90 reads +6.0%'))
    ).toBe(true)
    // Each side is steady, so only the ratio rule fires.
    expect(messages.some((message) => message.includes('between the two'))).toBe(false)
  })

  test('--expect-identical refuses an A-against-A run whose two commits differ', async () => {
    const data = await load('base.json')
    const result = evaluate(
      options([data], [data], {
        maxSpread: 0.05,
        expectIdentical: true,
        baseSha: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
        headSha: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb'
      })
    )
    expect(result.ok).toBe(false)
    expect(result.failures.some((failure) => failure.message.includes('is not head'))).toBe(true)
  })
})
