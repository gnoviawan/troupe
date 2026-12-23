#!/usr/bin/env bun
/**
 * Compares the two sides of the Android perf gate: the PR's base commit (A) against its head (B),
 * measured on one emulator in one job, legs interleaved ABAB.
 *
 * Why interleave: `android-perf.yml` used to run one side per job, and Q1 saw the same code's cold
 * start move from 602 ms to 925 ms between two runs on different runners
 * (`reports/Q1-perf-harness.md`). Two sides in one job share the runner, the emulator boot and the
 * thermal history, so the ratio between them means something the raw numbers do not.
 *
 * The statistic: `androidx.benchmark` writes one entry per test with per-iteration raw samples in
 * `sampledMetrics.<metric>.runs`. A frame percentile pools every frame of every iteration of a leg,
 * which is how the library computes its own P90 and how Q1 reported its baseline; the side's value
 * is the median across its legs. Open-chat iterations draw about seven frames, one or two of them
 * the 400 ms turn-completion frames, so a P90 taken inside one iteration jumps between those two
 * cases and left the A-against-A ratio noisier than the pooled P90 (see README.md).
 *
 * Usage:
 *   bun tools/perf-android/compare.ts \
 *     --base results/A1.json --base results/A2.json \
 *     --head results/B1.json --head results/B2.json \
 *     --base-sha <sha> --head-sha <sha> [--mode Partial] [--json out.json] \
 *     [--expect-identical --max-spread 7.5]
 *
 * Exit code 1 when a rule fails or a gated metric is missing. The markdown goes to stdout, so the
 * workflow appends it to `$GITHUB_STEP_SUMMARY`.
 */

export type MetricValues = {
  minimum?: number
  maximum?: number
  median?: number
  P50?: number
  P90?: number
  P95?: number
  P99?: number
  /** `number[]` is one flat sample list; `number[][]` is one list per iteration. */
  runs?: number[] | number[][]
}

export type BenchmarkEntry = {
  name: string
  className?: string
  metrics?: Record<string, MetricValues>
  sampledMetrics?: Record<string, MetricValues>
}

export type BenchmarkData = {
  context?: { build?: { brand?: string; model?: string; version?: { sdk?: number } } }
  benchmarks?: BenchmarkEntry[]
}

export type Leg = { label: string; data: BenchmarkData }

export type Stat = 'median' | 'P50' | 'P90' | 'P99' | 'count'

export type Measure = {
  journey: string
  /** A key of `metrics` (startup) or `sampledMetrics` (frames). `frames` counts samples. */
  metric: 'timeToInitialDisplayMs' | 'frameOverrunMs' | 'frameDurationCpuMs' | 'frames'
  stat: Stat
  /** The gated ceiling as a multiplier of the base value. Absent means informational. */
  maxRatio?: number
}

/** Journeys in the order the gate reports them, with the two rules the plan sets. */
export const MEASURES: Measure[] = [
  { journey: 'coldStart', metric: 'timeToInitialDisplayMs', stat: 'median', maxRatio: 1.15 },
  { journey: 'openLongChat', metric: 'frameOverrunMs', stat: 'P50' },
  { journey: 'openLongChat', metric: 'frameOverrunMs', stat: 'P90', maxRatio: 1.15 },
  { journey: 'openLongChat', metric: 'frameOverrunMs', stat: 'P99' },
  { journey: 'openLongChat', metric: 'frameDurationCpuMs', stat: 'P90' },
  { journey: 'openLongChat', metric: 'frames', stat: 'count' },
  { journey: 'scrollLongChat', metric: 'frameOverrunMs', stat: 'P50' },
  { journey: 'scrollLongChat', metric: 'frameOverrunMs', stat: 'P90' },
  { journey: 'scrollLongChat', metric: 'frameOverrunMs', stat: 'P99' },
  { journey: 'scrollLongChat', metric: 'frames', stat: 'count' },
  { journey: 'loadOlderPages', metric: 'frameOverrunMs', stat: 'P50' },
  { journey: 'loadOlderPages', metric: 'frameOverrunMs', stat: 'P90' },
  { journey: 'loadOlderPages', metric: 'frameOverrunMs', stat: 'P99' },
  { journey: 'loadOlderPages', metric: 'frames', stat: 'count' },
  // The slides run with animations on, the other journeys with animations removed.
  ...['slideOpenLongChat', 'slideBackFromLongChat'].flatMap((journey): Measure[] => [
    { journey, metric: 'frameDurationCpuMs', stat: 'P50' },
    { journey, metric: 'frameDurationCpuMs', stat: 'P90' },
    { journey, metric: 'frameDurationCpuMs', stat: 'P99' },
    { journey, metric: 'frameOverrunMs', stat: 'P90' },
    { journey, metric: 'frames', stat: 'count' }
  ])
]

/** `openLongChatPartial` in mode Partial; the benchmark name carries the compilation mode. */
export function journeyOf(name: string, mode: string): string | null {
  return name.endsWith(mode) ? name.slice(0, -mode.length) : null
}

export function indexLeg(data: BenchmarkData, mode: string): Map<string, BenchmarkEntry> {
  const byJourney = new Map<string, BenchmarkEntry>()
  for (const entry of data.benchmarks ?? []) {
    const journey = journeyOf(entry.name, mode)
    if (journey !== null) byJourney.set(journey, entry)
  }
  return byJourney
}

/** Linear interpolation between the closest ranks, the same rule on every value we compare. */
export function percentile(values: number[], p: number): number {
  if (values.length === 0) return Number.NaN
  const sorted = [...values].sort((a, b) => a - b)
  if (sorted.length === 1) return sorted[0]
  const rank = (sorted.length - 1) * p
  const lo = Math.floor(rank)
  const hi = Math.ceil(rank)
  return sorted[lo] + (sorted[hi] - sorted[lo]) * (rank - lo)
}

export function median(values: number[]): number {
  return percentile(values, 0.5)
}

function iterationsOf(values: MetricValues | undefined): number[][] | null {
  const runs = values?.runs
  if (!Array.isArray(runs) || runs.length === 0) return null
  if (!Array.isArray(runs[0])) return null
  return (runs as number[][]).filter((run) => Array.isArray(run) && run.length > 0)
}

function flatSamples(values: MetricValues | undefined): number[] | null {
  const runs = values?.runs
  if (!Array.isArray(runs) || runs.length === 0) return null
  if (Array.isArray(runs[0])) return null
  return runs as number[]
}

/**
 * One leg's value for one measure.
 *
 * Frame metrics: the percentile over every frame of every iteration. Startup:
 * the median across the per-iteration values when the JSON keeps them, otherwise the aggregate
 * median the benchmark already computed. `frames` is the number of samples the leg measured.
 */
export function legValue(entry: BenchmarkEntry | undefined, measure: Measure): number | null {
  if (entry === undefined) return null
  const startup = measure.metric === 'timeToInitialDisplayMs'
  // `frames` counts the samples behind the frame metrics; it is not a metric of its own.
  const key = measure.metric === 'frames' ? 'frameOverrunMs' : measure.metric
  const bucket = startup ? entry.metrics : entry.sampledMetrics
  const values = bucket?.[key]
  if (values === undefined) return null

  const iterations = iterationsOf(values)
  if (measure.metric === 'frames') {
    const flat = flatSamples(values)
    if (flat !== null) return flat.length
    if (iterations !== null) return iterations.reduce((sum, run) => sum + run.length, 0)
    return null
  }

  if (startup) {
    const samples = iterations !== null ? iterations.map((run) => median(run)) : flatSamples(values)
    if (samples !== null && samples.length > 0) return median(samples)
    return values.median ?? null
  }

  const p = measure.stat === 'median' ? 0.5 : Number(measure.stat.slice(1)) / 100
  if (iterations !== null) return percentile(iterations.flat(), p)
  const flat = flatSamples(values)
  if (flat !== null) return percentile(flat, p)
  return values[measure.stat] ?? null
}

export type Row = {
  measure: Measure
  label: string
  /** One value per leg, in the order the legs were given (A1, A2, B1, B2). */
  baseLegs: (number | null)[]
  headLegs: (number | null)[]
  base: number | null
  head: number | null
  /** head / base. 0.05 is a 5 percent regression. */
  ratio: number | null
  /** (max - min) / min within each side's legs, as a fraction: the noise band that side. */
  baseSpread: number | null
  headSpread: number | null
  ruleBreached: boolean
}

export type Failure = { kind: 'rule' | 'missing' | 'spread'; message: string }

export type GateOptions = {
  base: Leg[]
  head: Leg[]
  mode: string
  /**
   * A-against-A only: each gated head/base ratio must stay within this fraction of 1 (0.075 =
   * 7.5%). The legs of one side are reported but not gated: ABAB cancels the drift they show.
   */
  maxSpread?: number
  /** Fails when the two side SHAs differ, so an A-against-A run cannot pass by accident. */
  expectIdentical?: boolean
  baseSha?: string
  headSha?: string
}

export type GateResult = {
  rows: Row[]
  failures: Failure[]
  ok: boolean
  mode: string
}

function spreadOf(values: (number | null)[]): number | null {
  const present = values.filter((value): value is number => value !== null && value > 0)
  if (present.length < 2) return null
  const min = Math.min(...present)
  const max = Math.max(...present)
  return (max - min) / min
}

export function evaluate(options: GateOptions): GateResult {
  const baseIndexed = options.base.map((leg) => indexLeg(leg.data, options.mode))
  const headIndexed = options.head.map((leg) => indexLeg(leg.data, options.mode))
  const failures: Failure[] = []

  const rows: Row[] = MEASURES.map((measure) => {
    const baseLegs = baseIndexed.map((leg) => legValue(leg.get(measure.journey), measure))
    const headLegs = headIndexed.map((leg) => legValue(leg.get(measure.journey), measure))
    const baseValues = baseLegs.filter((value): value is number => value !== null)
    const headValues = headLegs.filter((value): value is number => value !== null)
    const base = baseValues.length > 0 ? median(baseValues) : null
    const head = headValues.length > 0 ? median(headValues) : null
    const ratio = base !== null && head !== null && base > 0 ? head / base : null
    const ruleBreached =
      measure.maxRatio !== undefined && ratio !== null && ratio > measure.maxRatio

    if (measure.maxRatio !== undefined && (base === null || head === null)) {
      failures.push({
        kind: 'missing',
        message: `${measure.journey} ${labelOf(measure)} has no result on ${base === null ? 'base' : 'head'}, so the gate cannot be read`
      })
    } else if (measure.maxRatio !== undefined && ratio === null) {
      // A frame overrun can be negative (the frame beat its deadline). A ratio against a base at or
      // below zero means nothing, so the rule cannot be read rather than passing.
      failures.push({
        kind: 'missing',
        message: `${measure.journey} ${labelOf(measure)} has a base of ${num(base)}, so no ratio can be read against it`
      })
    } else if (ruleBreached) {
      failures.push({
        kind: 'rule',
        message: `${measure.journey} ${labelOf(measure)} is ${percent(ratio)} against base, over the ${percent(measure.maxRatio)} limit`
      })
    }

    return {
      measure,
      label: labelOf(measure),
      baseLegs,
      headLegs,
      base,
      head,
      ratio,
      baseSpread: spreadOf(baseLegs),
      headSpread: spreadOf(headLegs),
      ruleBreached
    }
  })

  if (options.baseSha !== undefined && options.headSha !== undefined) {
    if (options.expectIdentical && options.baseSha !== options.headSha) {
      failures.push({
        kind: 'spread',
        message: `--expect-identical was set but base ${shortSha(options.baseSha)} is not head ${shortSha(options.headSha)}`
      })
    }
  }

  if (options.maxSpread !== undefined) {
    for (const row of rows) {
      if (row.measure.maxRatio === undefined || row.ratio === null) continue
      if ([...row.baseLegs, ...row.headLegs].some((value) => value !== null && value <= 0)) {
        failures.push({
          kind: 'spread',
          message: `${row.measure.journey} ${row.label} has a leg at or below zero, so its A-against-A spread cannot be read`
        })
        continue
      }
      // Both sides are the same code, so the ratio the gate reads is pure noise. It must stay
      // inside the limit too, or an unrelated change would trip the rule.
      if (Math.abs(row.ratio - 1) > options.maxSpread) {
        failures.push({
          kind: 'spread',
          message: `${row.measure.journey} ${row.label} reads ${percent(row.ratio)} head against base on identical code, over the ${percentOf(options.maxSpread)} A-against-A limit`
        })
      }
    }
  }

  return { rows, failures, ok: failures.length === 0, mode: options.mode }
}

/** `frameOverrunMs P90`, `timeToInitialDisplayMs median`, `frames`. */
export function labelOf(measure: Measure): string {
  if (measure.metric === 'frames') return 'frames'
  return `${measure.metric} ${measure.stat}`
}

function percent(fraction: number | null): string {
  if (fraction === null) return '–'
  const value = (fraction - 1) * 100
  const sign = value >= 0 ? '+' : ''
  return `${sign}${value.toFixed(1)}%`
}

function percentOf(value: number | null): string {
  if (value === null) return '–'
  return `${(value * 100).toFixed(1)}%`
}

function num(value: number | null): string {
  if (value === null || Number.isNaN(value)) return '–'
  return value.toFixed(1)
}

export function shortSha(sha: string): string {
  return sha.slice(0, 7)
}

function legCell(row: Row, leg: number): string {
  const value =
    leg < row.baseLegs.length ? row.baseLegs[leg] : row.headLegs[leg - row.baseLegs.length]
  return num(value ?? null)
}

/** The markdown the workflow appends to the job summary. */
export function markdown(result: GateResult, options: GateOptions): string {
  const lines: string[] = []
  const baseSha = options.baseSha ? shortSha(options.baseSha) : 'base'
  const headSha = options.headSha ? shortSha(options.headSha) : 'head'
  const baseLabels = options.base.map((leg) => leg.label)
  const headLabels = options.head.map((leg) => leg.label)
  const legs = [...baseLabels, ...headLabels]

  lines.push('## Perf gate: base against head')
  lines.push('')
  lines.push(
    `Base \`${baseSha}\` (${baseLabels.join(', ')}) against head \`${headSha}\` (${headLabels.join(', ')}).` +
      ` One emulator in one job, legs interleaved ABAB, \`CompilationMode.${result.mode}(BaselineProfileMode.Require)\`.`
  )
  lines.push('')
  lines.push(
    'A leg cell is the percentile over every frame of every iteration (cold start: the median of its' +
      ' starts); Base and Head are the median across the legs of that side. Emulator numbers are' +
      ' relative baselines: read the ratio, not the milliseconds.'
  )
  lines.push('')
  lines.push(
    `| Journey | Metric | ${legs.join(' | ')} | Base | Head | Head/Base | A spread | B spread | Rule | Gate |`
  )
  lines.push(
    `| --- | --- | ${legs.map(() => '---:').join(' | ')} | ---: | ---: | ---: | ---: | ---: | --- | --- |`
  )
  for (const row of result.rows) {
    const cells = legs.map((_, leg) => legCell(row, leg))
    const rule = row.measure.maxRatio === undefined ? '–' : `≤ ${percent(row.measure.maxRatio)}`
    const gate =
      row.measure.maxRatio === undefined
        ? '–'
        : row.ruleBreached
          ? '🟥 FAIL'
          : row.ratio === null
            ? '🟥 no result'
            : '✅ pass'
    const journey = row.ruleBreached ? `🟥 ${row.measure.journey}` : row.measure.journey
    lines.push(
      `| ${journey} | ${row.label} | ${cells.join(' | ')} | ${num(row.base)} | ${num(row.head)} |` +
        ` ${percent(row.ratio)} | ${percentOf(row.baseSpread)} | ${percentOf(row.headSpread)} | ${rule} | ${gate} |`
    )
  }
  lines.push('')

  const gated = result.rows.filter((row) => row.measure.maxRatio !== undefined)
  const spreads = gated
    .flatMap((row) => [row.baseSpread, row.headSpread])
    .filter((spread): spread is number => spread !== null)
  const widestSpread = spreads.length > 0 ? Math.max(...spreads) : null

  lines.push('## Verdict')
  lines.push('')
  if (result.ok) {
    lines.push(`**Gate: pass.** ${gated.length} rules hold.`)
  } else {
    lines.push(
      `**Gate: fail.** ${result.failures.length} rule${result.failures.length === 1 ? '' : 's'} did not hold:`
    )
    lines.push('')
    for (const failure of result.failures) lines.push(`- 🟥 ${failure.message}`)
  }
  lines.push('')
  for (const row of gated) {
    lines.push(
      `- ${row.measure.journey} ${row.label}: ${num(row.base)} to ${num(row.head)} (${percent(row.ratio)}), limit ${percent(row.measure.maxRatio)}`
    )
  }
  if (options.maxSpread !== undefined && widestSpread !== null) {
    const widestRatio = Math.max(
      ...gated.map((row) => (row.ratio === null ? 0 : Math.abs(row.ratio - 1)))
    )
    lines.push('')
    lines.push(
      `A-against-A: widest gated ratio off 1 by ${percentOf(widestRatio)} (limit ${percentOf(options.maxSpread)}); widest within-side spread ${percentOf(widestSpread)} (reported, not gated).` +
        ' This is the noise the gate has to see through: a wider spread flaps.'
    )
  }
  lines.push('')
  return `${lines.join('\n')}\n`
}

export function report(result: GateResult, options: GateOptions): Record<string, unknown> {
  return {
    mode: result.mode,
    ok: result.ok,
    baseSha: options.baseSha ?? null,
    headSha: options.headSha ?? null,
    maxSpread: options.maxSpread ?? null,
    legs: {
      base: options.base.map((leg) => leg.label),
      head: options.head.map((leg) => leg.label)
    },
    rows: result.rows.map((row) => ({
      journey: row.measure.journey,
      metric: row.measure.metric,
      stat: row.measure.stat,
      base: row.base,
      head: row.head,
      ratio: row.ratio,
      baseSpread: row.baseSpread,
      headSpread: row.headSpread,
      maxRatio: row.measure.maxRatio ?? null,
      breached: row.ruleBreached
    })),
    failures: result.failures
  }
}

type Args = {
  base: string[]
  head: string[]
  mode: string
  baseSha?: string
  headSha?: string
  json?: string
  maxSpread?: number
  expectIdentical: boolean
}

function parseArgs(argv: string[]): Args {
  const args: Args = { base: [], head: [], mode: 'Partial', expectIdentical: false }
  for (let i = 0; i < argv.length; i += 1) {
    const flag = argv[i]
    const value = argv[i + 1]
    switch (flag) {
      case '--base':
        args.base.push(value)
        i += 1
        break
      case '--head':
        args.head.push(value)
        i += 1
        break
      case '--mode':
        args.mode = value
        i += 1
        break
      case '--base-sha':
        args.baseSha = value
        i += 1
        break
      case '--head-sha':
        args.headSha = value
        i += 1
        break
      case '--json':
        args.json = value
        i += 1
        break
      case '--max-spread':
        args.maxSpread = Number(value) / 100
        i += 1
        break
      case '--expect-identical':
        args.expectIdentical = true
        break
      default:
        throw new Error(`unknown argument ${flag}`)
    }
  }
  if (args.base.length === 0 || args.head.length === 0) {
    throw new Error('pass at least one --base and one --head result file')
  }
  return args
}

async function main(argv: string[]): Promise<number> {
  const args = parseArgs(argv)
  const load = async (path: string, label: string): Promise<Leg> => ({
    label,
    data: (await Bun.file(path).json()) as BenchmarkData
  })
  const base: Leg[] = []
  for (const [index, path] of args.base.entries()) base.push(await load(path, `A${index + 1}`))
  const head: Leg[] = []
  for (const [index, path] of args.head.entries()) head.push(await load(path, `B${index + 1}`))

  const options: GateOptions = {
    base,
    head,
    mode: args.mode,
    maxSpread: args.maxSpread,
    expectIdentical: args.expectIdentical,
    baseSha: args.baseSha,
    headSha: args.headSha
  }
  const result = evaluate(options)
  const text = markdown(result, options)
  await Bun.write(Bun.stdout, text)
  if (args.json !== undefined) {
    await Bun.write(args.json, `${JSON.stringify(report(result, options), null, 2)}\n`)
  }
  if (!result.ok) {
    await Bun.write(Bun.stderr, `${result.failures.map((failure) => failure.message).join('\n')}\n`)
    return 1
  }
  return 0
}

if (import.meta.main) {
  process.exit(await main(process.argv.slice(2)))
}
