/**
 * soak scenario (CAP-2) — stream-storm load held for a long duration
 * (default 30 min, `--minutes`), with periodic project switches.
 *
 * Phases: warmup → soak window (sampled continuously) → measure.
 *
 * Memory signature (the 2026-09-28 incident): JS heap + renderer private
 * bytes vs time distinguish allocation churn (sawtooth, flat slope) from
 * retained-heap growth (monotonic climb). The process collector samples at
 * its fixed cadence for the whole window; heap slope comes from the linear
 * regression in the report.
 *
 * This scenario is LONG (>15 min default). The CLI requires --yes (or the
 * --minutes override) so unattended scripts don't accidentally pin a dev
 * machine for half an hour.
 *
 * The Rune form (`perf soak --client rune-desktop`, V2 of the 0.8.0 plan) is
 * the desktop soak: a real `troupe-rune` attached to the seeded perf server,
 * driven through the live driver with a light repeating chat + terminal
 * workload, while `troupe-rune` and `troupe-server` RSS is sampled every
 * minute. It passes when the end RSS is within 10% of the hour-1 baseline
 * (half the run for shots under two hours), with no crash, no handoff
 * fallback and a workload that actually ran. `--duration 10m` is the quick
 * smoke.
 */

import type { ScenarioContext, ScenarioDef } from '../runner/scenario-harness.ts'
import type { ProcSample } from '../sampling/proc-sampler.ts'

const sleepMs = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms))

async function drive(ctx: ScenarioContext): Promise<void> {
  const { handle, flags } = ctx
  const page = await handle.page()
  const minutes = Math.max(1, Number(flags.minutes ?? 30))
  const warmupSec = Math.max(0, Number(flags.warmup ?? 10))
  const switchEverySec = Math.max(10, Number(flags['switch-every-sec'] ?? 120))
  const agents = Math.max(1, Math.floor(Number(flags.agents ?? 2)))

  // --- warmup: start the agent chats ---------------------------------------
  const warmup = await ctx.beginPhase('warmup')
  const composer = page.locator('[data-composer-editor="true"]').first()
  if (await composer.count()) {
    await composer.click().catch(() => undefined)
    await composer.type('perf soak warmup', { delay: 3 }).catch(() => undefined)
    await page
      .locator('button[aria-label="Start agent chat"]')
      .first()
      .click()
      .catch(() => undefined)
  }
  await sleepMs(warmupSec * 1000)
  await warmup.end()

  // --- soak window: stream load + periodic switches --------------------------
  const soak = await ctx.beginPhase('soak')
  const deadline = Date.now() + minutes * 60 * 1000
  let nextSwitch = Date.now() + switchEverySec * 1000
  let switchCount = 0
  while (Date.now() < deadline) {
    await sleepMs(1000)
    if (Date.now() >= nextSwitch) {
      // Periodic project switch under sustained load: re-invoke the active
      // project's switch (away-and-return pair happens naturally every other
      // cycle when multiple projects exist; single-project runs still
      // exercise the remount path).
      await ctx.handle
        .evaluate(
          `(async () => {
            const store = window.__termulAcpStore
            if (!store) return 'noop'
            const active = store.getState().activeSessionId
            if (active) await store.getState().setActiveSession(active)
            return 'store'
          })()`
        )
        .catch(() => undefined)
      switchCount++
      nextSwitch = Date.now() + switchEverySec * 1000
    }
  }
  await soak.end()

  // --- measure ----------------------------------------------------------------
  const measure = await ctx.beginPhase('measure')
  await sleepMs(5000)
  await measure.end()

  const soakPhase = ctx.lastPhase()
  if (soakPhase) {
    soakPhase.derived = {
      soakMinutes: minutes,
      switchCount,
      agentChats: agents
    }
  }
}

export const soakScenario: ScenarioDef = {
  name: 'soak',
  defaults: {
    minutes: 30,
    agents: 2,
    rate: 10,
    seed: 42,
    warmup: 10,
    'switch-every-sec': 120
  },
  drive
}

// ---------------------------------------------------------------------------
// Rune desktop soak (V2): RSS of troupe-rune + troupe-server every minute.
// ---------------------------------------------------------------------------

/** One sample of the two process footprints, in elapsed minutes. */
export interface RssPoint {
  minute: number
  /** RSS of the troupe-rune process tree; 0 when the app was gone. */
  appBytes: number
  /** RSS of the troupe-server process (its own binary, not its agents); 0 when it was gone. */
  serverBytes: number
}

/** What the workload actually did, so a run that never exercised the app cannot pass. */
export interface SoakWorkload {
  prompts: number
  streams: number
  terminal: boolean
}

export interface SoakVerdictInput {
  samples: RssPoint[]
  durationMinutes: number
  /** Defaults to `baselineMinuteFor(durationMinutes)`. */
  baselineMinute?: number
  /** Growth allowed from the baseline, in percent. */
  thresholdPct?: number
  crashed?: boolean
  crashDetail?: string
  /** How troupe-server exited before the run ended, e.g. `with code 101`; absent when it lived. */
  serverExit?: string
  /** The handoff log line that shows a fallback; null when there was none. */
  handoffFallback?: string | null
  /** A setup failure that kept the run from measuring anything. */
  failure?: string
  workload?: SoakWorkload
}

export interface SoakVerdict {
  pass: boolean
  reasons: string[]
  thresholdPct: number
  baselineMinuteRequested: number
  baseline?: RssPoint
  end?: RssPoint
  /** End minus baseline, as a percentage of the baseline; negative means it shrank. */
  changePct?: number
  samples: number
}

/**
 * `3h`, `10m`, `90s`, or a bare number of minutes. Anything else keeps
 * `fallback`, so a typo cannot turn a 3 h gate into a 3 s run.
 */
export function parseDurationMinutes(
  value: string | number | boolean | undefined,
  fallback = 180
): number {
  if (typeof value === 'number') return Number.isFinite(value) && value > 0 ? value : fallback
  if (typeof value !== 'string') return fallback
  const text = value.trim().toLowerCase()
  if (text === '') return fallback
  const match = /^(\d+(?:\.\d+)?)\s*(s|m|h)?$/.exec(text)
  if (!match) return fallback
  const n = Number(match[1])
  const minutes = match[2] === 'h' ? n * 60 : match[2] === 's' ? n / 60 : n
  return minutes > 0 ? minutes : fallback
}

/** Human form of a duration in minutes: `3h`, `10m`, `90s`, `2.5m`. */
export function formatMinutes(minutes: number): string {
  if (minutes >= 60 && minutes % 60 === 0) return `${minutes / 60}h`
  if (minutes >= 1) return `${Math.round(minutes * 10) / 10}m`
  return `${Math.round(minutes * 60)}s`
}

/**
 * The plan's baseline is hour 1 of a 3 h run. A shorter shot cannot wait an
 * hour, so the baseline is half the run (never more than hour 1, never less
 * than a minute), which leaves the other half to show growth.
 */
export function baselineMinuteFor(durationMinutes: number): number {
  return Math.max(1, Math.min(60, durationMinutes / 2))
}

const serverRss = (sample: ProcSample): number =>
  sample.roles.server && sample.roles.server.count > 0 ? sample.roles.server.rss : 0

/**
 * Merges the app's and the server's sampler series into one point per
 * interval bucket. A bucket one sampler skipped carries that side's previous
 * value forward. A sample taken after a process died reads 0, so the death
 * stays visible to the verdict.
 */
export function mergeRssSamples(
  appSamples: ProcSample[],
  serverSamples: ProcSample[],
  startedAtMs: number,
  intervalMs: number
): RssPoint[] {
  if (intervalMs <= 0) throw new Error('intervalMs must be positive')
  const bucketOf = (t: number) => Math.round((t - startedAtMs) / intervalMs)
  const app = new Map<number, number>()
  for (const sample of appSamples) {
    if (sample.t >= startedAtMs) app.set(bucketOf(sample.t), sample.total.rss)
  }
  const server = new Map<number, number>()
  for (const sample of serverSamples) {
    if (sample.t >= startedAtMs) server.set(bucketOf(sample.t), serverRss(sample))
  }
  const buckets = [...new Set([...app.keys(), ...server.keys()])]
    .filter((bucket) => bucket >= 0)
    .sort((a, b) => a - b)
  let lastApp = 0
  let lastServer = 0
  return buckets.map((bucket) => {
    lastApp = app.get(bucket) ?? lastApp
    lastServer = server.get(bucket) ?? lastServer
    return {
      minute: (bucket * intervalMs) / 60_000,
      appBytes: lastApp,
      serverBytes: lastServer
    }
  })
}

/**
 * The pass rule: RSS at the end within `thresholdPct` (10%) of the baseline,
 * both processes in every sample from the baseline on, no crash, no server
 * exit, no handoff fallback, and a workload that kept streaming (every chat
 * turn but one) and started a terminal.
 */
export function soakVerdict(input: SoakVerdictInput): SoakVerdict {
  const thresholdPct = input.thresholdPct ?? 10
  const wanted = input.baselineMinute ?? baselineMinuteFor(input.durationMinutes)
  const samples = [...input.samples].sort((a, b) => a.minute - b.minute)
  const reasons: string[] = []
  if (input.failure) reasons.push(`the soak failed: ${input.failure}`)
  if (input.crashed) {
    reasons.push(`the app crashed${input.crashDetail ? `: ${input.crashDetail}` : ''}`)
  }
  if (input.serverExit) reasons.push(`troupe-server exited ${input.serverExit}`)
  if (input.handoffFallback) {
    reasons.push(`the handoff fell back to classic: ${input.handoffFallback}`)
  }
  if (input.workload) {
    const { prompts, streams } = input.workload
    if (streams < Math.max(1, prompts - 1)) {
      reasons.push(`only ${streams} of ${prompts} chat turns streamed (one miss allowed)`)
    }
    if (!input.workload.terminal) {
      reasons.push('the terminal never started')
    }
  }

  let baseline: RssPoint | undefined
  let end: RssPoint | undefined
  let changePct: number | undefined
  if (samples.length < 2) {
    reasons.push(`fewer than two RSS samples (${samples.length})`)
  } else {
    baseline = samples.find((sample) => sample.minute >= wanted) ?? samples[samples.length - 1]
    end = samples[samples.length - 1]
    const from = baseline.minute
    const noApp = samples.find((sample) => sample.minute >= from && sample.appBytes <= 0)
    if (noApp) reasons.push(`troupe-rune is missing from the minute ${noApp.minute} sample`)
    const noServer = samples.find((sample) => sample.minute >= from && sample.serverBytes <= 0)
    if (noServer) {
      reasons.push(`troupe-server is missing from the minute ${noServer.minute} sample`)
    }
    const measured = end.minute - baseline.minute
    const needed = Math.max(1, wanted / 2)
    if (measured <= 0) {
      reasons.push(`no RSS sample after the ${formatMinutes(wanted)} baseline`)
    } else if (measured < needed) {
      reasons.push(
        `only ${formatMinutes(measured)} between the baseline and the end (need ${formatMinutes(needed)})`
      )
    }
    const baselineBytes = baseline.appBytes + baseline.serverBytes
    const endBytes = end.appBytes + end.serverBytes
    if (baselineBytes <= 0) {
      reasons.push('the baseline RSS is zero')
    } else {
      changePct = Math.round(((endBytes - baselineBytes) / baselineBytes) * 1000) / 10
      if (Math.abs(changePct) > thresholdPct) {
        reasons.push(
          `RSS changed ${changePct}% from the ${formatMinutes(baseline.minute)} baseline (limit ±${thresholdPct}%)`
        )
      }
    }
  }

  return {
    pass: reasons.length === 0,
    reasons,
    thresholdPct,
    baselineMinuteRequested: wanted,
    baseline,
    end,
    changePct,
    samples: samples.length
  }
}

/** The first handoff log line that shows classic opened instead of Rune. */
export function handoffFallbackLine(log: string): string | null {
  const markers = [/opening the classic app/i, /failed at start/i, /cannot start Rune/i]
  for (const raw of log.split('\n')) {
    const line = raw.trim()
    if (line !== '' && markers.some((marker) => marker.test(line))) return line
  }
  return null
}

const mib = (bytes: number): string => `${Math.round((bytes / 1024 / 1024) * 10) / 10} MB`

export interface SoakReportInput {
  verdict: SoakVerdict
  samplesForReport: RssPoint[]
  bin: string
  serverBin: string
  durationMinutes: number
  intervalSeconds: number
  workloadEverySeconds: number
  workload: SoakWorkload
  startedAt: string
  finishedAt: string
  outDir: string
  handoffLog: string | null
  notes: string[]
}

/** The written report: what ran, the verdict, and the per-minute series. */
export function formatSoakReport(input: SoakReportInput): string {
  const { verdict } = input
  const lines = [
    '# Rune desktop soak',
    '',
    `- verdict: **${verdict.pass ? 'PASS' : 'FAIL'}**`,
    `- troupe-rune: \`${input.bin}\``,
    `- troupe-server: \`${input.serverBin}\``,
    `- duration: ${formatMinutes(input.durationMinutes)} (sample every ${input.intervalSeconds}s)`,
    `- chat workload: every ${input.workloadEverySeconds}s`,
    `- chat turns streamed: ${input.workload.streams} of ${input.workload.prompts} prompts`,
    `- terminal: ${input.workload.terminal ? 'started' : 'never started'}`,
    `- samples: ${verdict.samples}`,
    `- handoff log: ${input.handoffLog ?? 'not applicable (troupe-rune launched directly)'}`,
    `- started: ${input.startedAt}`,
    `- finished: ${input.finishedAt}`,
    `- results: \`${input.outDir}\``,
    ''
  ]
  if (verdict.reasons.length > 0) {
    lines.push('## Why it failed', '')
    for (const reason of verdict.reasons) lines.push(`- ${reason}`)
    lines.push('')
  }
  if (verdict.baseline && verdict.end) {
    const baseBytes = verdict.baseline.appBytes + verdict.baseline.serverBytes
    const endBytes = verdict.end.appBytes + verdict.end.serverBytes
    lines.push(
      '## Baseline and end',
      '',
      '| | minute | troupe-rune | troupe-server | total |',
      '|---|---|---|---|---|',
      `| baseline | ${verdict.baseline.minute} | ${mib(verdict.baseline.appBytes)} | ${mib(verdict.baseline.serverBytes)} | ${mib(baseBytes)} |`,
      `| end | ${verdict.end.minute} | ${mib(verdict.end.appBytes)} | ${mib(verdict.end.serverBytes)} | ${mib(endBytes)} |`,
      '',
      `RSS change: ${verdict.changePct ?? 'n/a'}% (limit ±${verdict.thresholdPct}%, baseline asked at ${formatMinutes(verdict.baselineMinuteRequested)}).`,
      ''
    )
  }
  if (input.notes.length > 0) {
    lines.push('## Notes', '')
    for (const note of input.notes) lines.push(`- ${note}`)
    lines.push('')
  }
  lines.push(
    '## Samples',
    '',
    '| minute | troupe-rune | troupe-server | total |',
    '|---|---|---|---|'
  )
  for (const point of input.samplesForReport) {
    lines.push(
      `| ${point.minute} | ${mib(point.appBytes)} | ${mib(point.serverBytes)} | ${mib(point.appBytes + point.serverBytes)} |`
    )
  }
  return `${lines.join('\n')}\n`
}
