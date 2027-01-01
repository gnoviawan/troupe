/**
 * Markdown tables for docs/quality/perf-baselines.md from one or more run directories of `perf run`:
 *
 *   node tools/perf/baseline-table.ts <dir> [<dir> ...]
 *
 * p50 and p95 are over the runs, one value a run; latencies are over every single one of them. A
 * run that other programs or the machine's host disturbed in some phase (`FOREIGN_MAX_PCT`,
 * `STEAL_MAX_PCT`) is left out and named.
 */
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import path from 'node:path'
import type { RunRecord } from './run.ts'
import { percentile } from './types.ts'

/** Other programs' CPU, in percent of one core. The X server and the samplers alone reach 110. */
const FOREIGN_MAX_PCT = 125
/** CPU the host of a virtual machine kept for others, in percent of one core. */
const STEAL_MAX_PCT = 20

const ROWS: Array<[pattern: RegExp, label: string]> = [
  [/^firstStartMs$/, 'first start, to the project list on screen, ms'],
  [/^laterStartMs$/, 'later start, to the project list on screen, ms'],
  [/^chat\.firstStartMs$/, 'start the first chat, ms'],
  [/^chat\.startUnderLoadP50Ms$/, 'start one more chat under load, ms (median of a run)'],
  [/^probe\.burstTotalMs$/, 'burst: all lines parsed and answered, ms'],
  [/^probe\.burstMBps$/, 'burst: MB/s'],
  [/^(\S+)\.appCpuPct$/, 'app without the software GPU, CPU % of a core'],
  [/^(\S+)\.gpuCpuPct$/, 'software GPU, CPU % of a core'],
  [/^(\S+)\.server\.cpuMeanPct$/, 'server with its agents and shells, CPU % of a core'],
  [/^(\S+)\.serverOnly\.cpuMeanPct$/, 'server alone, CPU % of a core'],
  [/^(\S+)\.screen\.fps$/, 'frames a second'],
  [/^(\S+)\.screen\.gapP95Ms$/, 'gap between frames, p95 of a run, ms'],
  [/^(\S+)\.proc\.app\.pssMedianMB$/, 'app memory, MB'],
  [/^(\S+)\.serverOnly\.pssMedianMB$/, 'server memory, MB'],
  [/^(\S+)\.bytesDownKBps$/, 'received, KB/s']
]
/** The phases worth a row; the others only lead up to them. */
const PHASES = ['measure', 'sustained-stream', 'flood', 'switch-cycles', 'soak']

interface ThreadRow {
  thread: string
  cpuPct: number
}

/** The run's metrics, with the app's CPU split by thread and the server's own process apart. */
function numbers(run: RunRecord): Record<string, number> {
  const out = { ...run.metrics }
  if (typeof run.notes.firstStart === 'boolean')
    out[run.notes.firstStart ? 'firstStartMs' : 'laterStartMs'] = out['startup.projectListMs']
  const threads = (run.notes.threads ?? {}) as Record<string, ThreadRow[]>
  for (const [phase, rows] of Object.entries(threads)) {
    const sum = (gpu: boolean) =>
      rows
        .filter((row) => row.thread.includes('llvmpipe') === gpu)
        .reduce((total, row) => total + row.cpuPct, 0)
    out[`${phase}.appCpuPct`] = sum(false)
    out[`${phase}.gpuCpuPct`] = sum(true)
  }
  const server = (run.notes.serverProc ?? {}) as Record<string, Record<string, number>>
  for (const [phase, values] of Object.entries(server)) {
    out[`${phase}.serverOnly.cpuMeanPct`] = values['server.server.cpuMeanPct']
    out[`${phase}.serverOnly.pssMedianMB`] = values['server.server.pssMedianMB']
  }
  return out
}

const show = (value: number) => (Math.abs(value) >= 100 ? value.toFixed(0) : value.toFixed(1))
const row = (label: string, values: number[]) =>
  `| ${label} | ${show(percentile(values, 0.5))} | ${show(percentile(values, 0.95))} | ${show(Math.min(...values))} to ${show(Math.max(...values))} | ${values.length} |`

const runs = new Map<string, RunRecord[]>()
for (const dir of process.argv.slice(2)) {
  if (!existsSync(dir)) throw new Error(`no run directory ${dir}`)
  for (const file of readdirSync(dir).filter((name) => /-run\d+\.json$/.test(name))) {
    const run = JSON.parse(readFileSync(path.join(dir, file), 'utf8')) as RunRecord
    const most = (metric: string) =>
      Math.max(
        0,
        ...Object.entries(run.metrics)
          .filter(([key]) => key.endsWith(metric))
          .map(([, value]) => value)
      )
    const foreign = most('.machine.foreignCpuPct')
    const steal = most('.machine.stealPct')
    const why =
      run.meta.status !== 'ok'
        ? (run.errors[0] ?? 'failed').split('\n')[0]
        : foreign > FOREIGN_MAX_PCT
          ? `other programs used ${foreign} % of a core`
          : steal > STEAL_MAX_PCT
            ? `the host took ${steal} % of a core away`
            : null
    if (why) console.log(`left out ${path.join(path.basename(dir), file)}: ${why}`)
    else {
      for (const error of run.errors) console.log(`in ${file}: ${error.split('\n')[0]}`)
      runs.set(run.meta.scenario, [...(runs.get(run.meta.scenario) ?? []), run])
    }
  }
}

for (const [scenario, list] of runs) {
  const all = list.map(numbers)
  console.log(`\n## ${scenario}\n\n| Metric | p50 | p95 | Range | n |\n|---|---|---|---|---|`)
  for (const name of ['project.switch', 'chat.switch']) {
    const pooled = list.flatMap(
      (run) => ((run.notes.latencies ?? {}) as Record<string, number[]>)[name] ?? []
    )
    if (pooled.length) console.log(row(`${name.replace('.', ' ')}, ms (each one)`, pooled))
  }
  const rtts = list.flatMap((run) =>
    ((run.notes.paced ?? []) as Array<{ rttMs: Array<number | null> }>)
      .flatMap((probe) => probe.rttMs)
      .filter((ms): ms is number => ms !== null)
  )
  if (rtts.length) console.log(row('terminal answers under the flood, ms (each one)', rtts))
  for (const [pattern, label] of ROWS) {
    const keys = [...new Set(all.flatMap(Object.keys))].filter((key) => pattern.test(key)).sort()
    for (const key of keys) {
      const phase = pattern.exec(key)?.[1]
      if (phase !== undefined && !PHASES.includes(phase)) continue
      const values = all.map((run) => run[key]).filter((value) => Number.isFinite(value))
      if (values.length) console.log(row(phase ? `${phase}: ${label}` : label, values))
    }
  }
}
