import { describe, expect, it } from 'vitest'
import type { ProcSample } from '../sampling/proc-sampler.ts'
import {
  baselineMinuteFor,
  formatSoakReport,
  handoffFallbackLine,
  mergeRssSamples,
  parseDurationMinutes,
  type RssPoint,
  soakVerdict
} from '../scenarios/soak.ts'

const MB = 1024 * 1024

/** An app sampler tick: one role, `rss` bytes. */
function appSample(t: number, rss: number): ProcSample {
  return {
    t,
    roles: { app: { rss, pss: rss, cpu: 0, count: 1 } },
    total: { rss, pss: rss, cpu: 0, count: 1 },
    pids: {}
  }
}

/** A server sampler tick: the server role, with an agent child in `total`. */
function serverSample(t: number, rss: number): ProcSample {
  const agent = 10 * MB
  return {
    t,
    roles: {
      server: { rss, pss: rss, cpu: 0, count: 1 },
      agent: { rss: agent, pss: agent, cpu: 0, count: 1 }
    },
    total: { rss: rss + agent, pss: rss + agent, cpu: 0, count: 2 },
    pids: {}
  }
}

const steady = (endGrowth: number): RssPoint[] => {
  const samples: RssPoint[] = []
  for (let minute = 1; minute <= 180; minute++) {
    const scale = minute <= 60 ? 1 : 1 + endGrowth / 100
    samples.push({ minute, appBytes: 100 * MB * scale, serverBytes: 50 * MB * scale })
  }
  return samples
}

const workload = { prompts: 3, streams: 3, terminal: true }

describe('parseDurationMinutes', () => {
  it('reads hours, minutes, seconds and bare minutes', () => {
    expect(parseDurationMinutes('3h')).toBe(180)
    expect(parseDurationMinutes('10m')).toBe(10)
    expect(parseDurationMinutes('90s')).toBe(1.5)
    expect(parseDurationMinutes('45')).toBe(45)
    expect(parseDurationMinutes(15)).toBe(15)
  })

  it('keeps the fallback for a typo or an empty flag', () => {
    expect(parseDurationMinutes(undefined)).toBe(180)
    expect(parseDurationMinutes('')).toBe(180)
    expect(parseDurationMinutes('ten minutes')).toBe(180)
    expect(parseDurationMinutes('0')).toBe(180)
    expect(parseDurationMinutes(true, 42)).toBe(42)
  })
})

describe('baselineMinuteFor', () => {
  it('is hour 1 for a 3 h run and half the run under two hours', () => {
    expect(baselineMinuteFor(180)).toBe(60)
    expect(baselineMinuteFor(120)).toBe(60)
    expect(baselineMinuteFor(10)).toBe(5)
    expect(baselineMinuteFor(2)).toBe(1)
  })
})

describe('mergeRssSamples', () => {
  const t0 = 1_700_000_000_000
  const minute = 60_000

  it('pairs the app and server series per bucket and carries a missing side forward', () => {
    const points = mergeRssSamples(
      [appSample(t0 + minute, 100 * MB), appSample(t0 + 2 * minute, 105 * MB)],
      [serverSample(t0 + minute, 50 * MB), serverSample(t0 + 3 * minute, 55 * MB)],
      t0,
      minute
    )
    expect(points).toEqual([
      { minute: 1, appBytes: 100 * MB, serverBytes: 50 * MB },
      { minute: 2, appBytes: 105 * MB, serverBytes: 50 * MB },
      { minute: 3, appBytes: 105 * MB, serverBytes: 55 * MB }
    ])
  })

  it('reads only the server role, never its agent children', () => {
    const [point] = mergeRssSamples([], [serverSample(t0 + minute, 60 * MB)], t0, minute)
    expect(point.serverBytes).toBe(60 * MB)
    expect(point.appBytes).toBe(0)
  })

  it('reads a sample without the server role as a dead server, not as the agents left behind', () => {
    const orphanedAgent: ProcSample = {
      t: t0 + minute,
      roles: { agent: { rss: 10 * MB, pss: 10 * MB, cpu: 0, count: 1 } },
      total: { rss: 10 * MB, pss: 10 * MB, cpu: 0, count: 1 },
      pids: {}
    }
    const [point] = mergeRssSamples([], [orphanedAgent], t0, minute)
    expect(point.serverBytes).toBe(0)
  })

  it('drops samples stamped before the start', () => {
    const points = mergeRssSamples(
      [appSample(t0 - 5_000, 100 * MB), appSample(t0 + minute, 101 * MB)],
      [],
      t0,
      minute
    )
    expect(points.map((point) => point.minute)).toEqual([1])
  })
})

describe('soakVerdict', () => {
  it('passes a flat 3 h run', () => {
    const verdict = soakVerdict({
      samples: steady(0),
      durationMinutes: 180,
      workload
    })
    expect(verdict.pass).toBe(true)
    expect(verdict.baseline?.minute).toBe(60)
    expect(verdict.end?.minute).toBe(180)
    expect(verdict.changePct).toBe(0)
  })

  it('passes growth under 10% and fails growth over it', () => {
    expect(soakVerdict({ samples: steady(9.9), durationMinutes: 180, workload }).pass).toBe(true)
    const over = soakVerdict({ samples: steady(10.1), durationMinutes: 180, workload })
    expect(over.pass).toBe(false)
    expect(over.reasons.join(' ')).toContain('RSS changed 10.1%')
  })

  it('treats a run whose RSS shrank far from the baseline as unstable too', () => {
    const stable = soakVerdict({ samples: steady(-3), durationMinutes: 180, workload })
    expect(stable.pass).toBe(true)
    expect(stable.changePct).toBe(-3)

    const shrunk = soakVerdict({ samples: steady(-20), durationMinutes: 180, workload })
    expect(shrunk.pass).toBe(false)
    expect(shrunk.changePct).toBe(-20)
    expect(shrunk.reasons.join(' ')).toContain('RSS changed -20%')
  })

  it('uses half the run as the baseline for a short shot', () => {
    const samples: RssPoint[] = Array.from({ length: 10 }, (_, i) => ({
      minute: i + 1,
      appBytes: 100 * MB,
      serverBytes: 50 * MB
    }))
    const verdict = soakVerdict({ samples, durationMinutes: 10, workload })
    expect(verdict.pass).toBe(true)
    expect(verdict.baseline?.minute).toBe(5)
  })

  it('fails on a crash, a handoff fallback or a setup failure', () => {
    const crashed = soakVerdict({
      samples: steady(0),
      durationMinutes: 180,
      crashed: true,
      crashDetail: 'exit 1',
      workload
    })
    expect(crashed.pass).toBe(false)
    expect(crashed.reasons.join(' ')).toContain('app crashed: exit 1')

    const fallback = soakVerdict({
      samples: steady(0),
      durationMinutes: 180,
      handoffFallback: '123 pid 9 Rune 0.8.0 failed at start (2 in a row)',
      workload
    })
    expect(fallback.pass).toBe(false)
    expect(fallback.reasons.join(' ')).toContain('fell back to classic')

    const failed = soakVerdict({
      samples: steady(0),
      durationMinutes: 180,
      failure: 'the window never painted',
      workload
    })
    expect(failed.pass).toBe(false)
    expect(failed.reasons.join(' ')).toContain('the soak failed')
  })

  it('fails when troupe-server exited mid-run', () => {
    const verdict = soakVerdict({
      samples: steady(0),
      durationMinutes: 180,
      serverExit: 'with code 101',
      workload
    })
    expect(verdict.pass).toBe(false)
    expect(verdict.reasons).toContain('troupe-server exited with code 101')
  })

  it('fails a run whose server died even when the app alone stays inside the band', () => {
    const t0 = 1_700_000_000_000
    const appSamples: ProcSample[] = []
    const serverSamples: ProcSample[] = []
    for (let m = 1; m <= 180; m++) {
      appSamples.push(appSample(t0 + m * 60_000, 1000 * MB))
      serverSamples.push(
        m < 100
          ? serverSample(t0 + m * 60_000, 50 * MB)
          : {
              t: t0 + m * 60_000,
              roles: {},
              total: { rss: 0, pss: 0, cpu: 0, count: 0 },
              pids: {}
            }
      )
    }
    const verdict = soakVerdict({
      samples: mergeRssSamples(appSamples, serverSamples, t0, 60_000),
      durationMinutes: 180,
      workload
    })
    expect(verdict.pass).toBe(false)
    expect(verdict.reasons).toContain('troupe-server is missing from the minute 100 sample')
  })

  it('fails when troupe-rune drops out of a sample after the baseline', () => {
    const samples = steady(0).map((point) =>
      point.minute === 120 ? { ...point, appBytes: 0 } : point
    )
    const verdict = soakVerdict({ samples, durationMinutes: 180, workload })
    expect(verdict.pass).toBe(false)
    expect(verdict.reasons).toEqual(['troupe-rune is missing from the minute 120 sample'])
  })

  it('fails when the chat stops streaming after the first turns, allowing one miss', () => {
    const wedged = soakVerdict({
      samples: steady(0),
      durationMinutes: 180,
      workload: { prompts: 90, streams: 1, terminal: true }
    })
    expect(wedged.pass).toBe(false)
    expect(wedged.reasons).toEqual(['only 1 of 90 chat turns streamed (one miss allowed)'])

    const oneMiss = soakVerdict({
      samples: steady(0),
      durationMinutes: 180,
      workload: { prompts: 90, streams: 89, terminal: true }
    })
    expect(oneMiss.pass).toBe(true)

    const twoMisses = soakVerdict({
      samples: steady(0),
      durationMinutes: 180,
      workload: { prompts: 90, streams: 88, terminal: true }
    })
    expect(twoMisses.pass).toBe(false)
  })

  it('fails when the workload never exercised the app', () => {
    const noStream = soakVerdict({
      samples: steady(0),
      durationMinutes: 180,
      workload: { prompts: 1, streams: 0, terminal: true }
    })
    expect(noStream.pass).toBe(false)
    expect(noStream.reasons.join(' ')).toContain('only 0 of 1 chat turns streamed')

    const noTerminal = soakVerdict({
      samples: steady(0),
      durationMinutes: 180,
      workload: { prompts: 2, streams: 2, terminal: false }
    })
    expect(noTerminal.pass).toBe(false)
    expect(noTerminal.reasons.join(' ')).toContain('terminal never started')
  })

  it('fails without two samples, without a post-baseline sample, or with a zero baseline', () => {
    const one = soakVerdict({ samples: steady(0).slice(0, 1), durationMinutes: 180, workload })
    expect(one.pass).toBe(false)
    expect(one.reasons.join(' ')).toContain('fewer than two RSS samples')

    const early = soakVerdict({ samples: steady(0).slice(0, 2), durationMinutes: 180, workload })
    expect(early.pass).toBe(false)
    expect(early.reasons.join(' ')).toContain('baseline')

    const zero = soakVerdict({
      samples: [
        { minute: 1, appBytes: 0, serverBytes: 0 },
        { minute: 180, appBytes: 0, serverBytes: 0 }
      ],
      durationMinutes: 180,
      workload
    })
    expect(zero.pass).toBe(false)
    expect(zero.reasons.join(' ')).toContain('baseline RSS is zero')
  })

  it('fails when the measured window is too short to say anything', () => {
    const samples: RssPoint[] = [59, 60, 61].map((minute) => ({
      minute,
      appBytes: 100 * MB,
      serverBytes: 50 * MB
    }))
    const verdict = soakVerdict({ samples, durationMinutes: 180, workload })
    expect(verdict.pass).toBe(false)
    expect(verdict.reasons.join(' ')).toContain('only 1m between the baseline and the end')
  })
})

describe('handoffFallbackLine', () => {
  it('finds the lines that show classic opened instead of Rune', () => {
    expect(handoffFallbackLine('1 pid 2 no Rune install; opening the classic app')).toContain(
      'opening the classic app'
    )
    expect(handoffFallbackLine('1 pid 2 Rune 0.8.0 failed at start (2 in a row)')).toContain(
      'failed at start'
    )
    expect(handoffFallbackLine('1 pid 2 cannot start Rune 0.8.0: NotFound')).toContain(
      'cannot start Rune'
    )
  })

  it('is null on a healthy handoff or an empty log', () => {
    expect(handoffFallbackLine('')).toBeNull()
    expect(handoffFallbackLine('1 pid 2 Rune 0.8.0 runs after 420 ms')).toBeNull()
  })
})

describe('formatSoakReport', () => {
  it('names the verdict, the growth and the per-minute series', () => {
    const verdict = soakVerdict({ samples: steady(3), durationMinutes: 180, workload })
    const report = formatSoakReport({
      verdict,
      samplesForReport: steady(3),
      bin: '/tmp/archive/troupe-rune',
      serverBin: '/tmp/archive/troupe-server',
      durationMinutes: 180,
      intervalSeconds: 60,
      workloadEverySeconds: 120,
      workload,
      startedAt: '2026-12-12T00:00:00.000Z',
      finishedAt: '2026-12-12T03:00:00.000Z',
      outDir: '/tmp/out',
      handoffLog: null,
      notes: []
    })
    expect(report).toContain('verdict: **PASS**')
    expect(report).toContain('RSS change: 3%')
    expect(report).toContain('| 180 |')
    expect(report).toContain('not applicable (troupe-rune launched directly)')
  })
})
