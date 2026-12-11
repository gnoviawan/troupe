import { describe, expect, test } from 'bun:test'
import {
  isCompletedJob,
  isSetupStep,
  percentile,
  runnerMultiplier,
  timeJob,
  timeRun
} from '../audit'

const baseRun = {
  id: 101,
  name: 'PR Validation',
  event: 'pull_request',
  created_at: '2026-12-07T08:00:00Z',
  conclusion: 'success'
}

describe('ci-audit timing helpers', () => {
  test('retains cancelled jobs for runner-usage accounting while filtering them from completion percentiles', () => {
    const cancelled = timeJob(baseRun, {
      name: 'Rust Checks',
      created_at: '2026-12-07T08:00:00Z',
      started_at: '2026-12-07T08:01:00Z',
      completed_at: '2026-12-07T08:03:00Z',
      conclusion: 'cancelled',
      labels: ['ubuntu-22.04'],
      steps: [
        {
          name: 'Cargo test',
          started_at: '2026-12-07T08:01:00Z',
          completed_at: '2026-12-07T08:03:00Z'
        }
      ]
    })
    expect(cancelled).not.toBeNull()
    expect(cancelled?.runningMs).toBe(120_000)
    expect(isCompletedJob(cancelled as NonNullable<typeof cancelled>)).toBe(false)

    expect(
      timeJob(baseRun, {
        name: 'Rust Checks',
        created_at: '2026-12-07T08:00:00Z',
        started_at: '2026-12-07T08:00:01Z',
        completed_at: '2026-12-07T08:00:01Z',
        conclusion: 'skipped',
        labels: ['ubuntu-22.04'],
        steps: []
      })
    ).toBeNull()
  })

  test('splits waiting, setup, and running steps and assigns GitHub billing multipliers', () => {
    expect(runnerMultiplier(['ubuntu-latest'])).toBe(1)
    expect(runnerMultiplier(['windows-latest'])).toBe(2)
    expect(runnerMultiplier(['macos-15'])).toBe(10)

    const timing = timeJob(baseRun, {
      name: 'hello (macos-latest)',
      created_at: '2026-12-07T08:00:00Z',
      started_at: '2026-12-07T08:00:30Z',
      completed_at: '2026-12-07T08:02:00Z',
      conclusion: 'success',
      labels: ['macos-latest'],
      steps: [
        {
          name: 'Checkout',
          started_at: '2026-12-07T08:00:30Z',
          completed_at: '2026-12-07T08:00:40Z'
        },
        {
          name: 'Cache Rust',
          started_at: '2026-12-07T08:00:40Z',
          completed_at: '2026-12-07T08:01:00Z'
        },
        {
          name: 'Test',
          started_at: '2026-12-07T08:01:00Z',
          completed_at: '2026-12-07T08:02:00Z'
        }
      ]
    })

    expect(timing).toEqual({
      run: 101,
      workflow: 'PR Validation',
      job: 'hello (macos-latest)',
      conclusion: 'success',
      waitMs: 30_000,
      setupMs: 30_000,
      runningMs: 60_000,
      multiplier: 10
    })
    expect(isSetupStep('Download dev test timings')).toBe(true)
    expect(isSetupStep('Cargo clippy')).toBe(false)
  })

  test('records non-Rust PR Validation runs that execute Checks and Test shards', () => {
    const noRust = timeRun(baseRun, [
      {
        name: 'Detect Rust changes',
        created_at: '2026-12-07T08:00:00Z',
        started_at: '2026-12-07T08:00:02Z',
        completed_at: '2026-12-07T08:00:10Z',
        conclusion: 'success',
        labels: ['ubuntu-latest']
      },
      {
        name: 'Checks',
        created_at: '2026-12-07T08:00:00Z',
        started_at: '2026-12-07T08:00:05Z',
        completed_at: '2026-12-07T08:00:45Z',
        conclusion: 'success',
        labels: ['ubuntu-latest']
      },
      {
        name: 'Test (1/4)',
        created_at: '2026-12-07T08:00:00Z',
        started_at: '2026-12-07T08:00:05Z',
        completed_at: '2026-12-07T08:01:15Z',
        conclusion: 'success',
        labels: ['ubuntu-latest']
      },
      {
        name: 'Rust Checks',
        created_at: '2026-12-07T08:00:10Z',
        started_at: null,
        completed_at: null,
        conclusion: 'skipped',
        labels: ['ubuntu-22.04']
      }
    ])

    expect(noRust).toEqual({
      run: 101,
      workflow: 'PR Validation',
      rust: false,
      resultMs: 75_000
    })
  })

  test('ignores PR Validation runs where every code job was skipped', () => {
    expect(
      timeRun(baseRun, [
        {
          name: 'Detect Rust changes',
          created_at: '2026-12-07T08:00:00Z',
          started_at: '2026-12-07T08:00:02Z',
          completed_at: '2026-12-07T08:00:10Z',
          conclusion: 'success',
          labels: ['ubuntu-latest']
        }
      ])
    ).toBeNull()
  })

  test('computes p50 and p95 deterministically', () => {
    expect(percentile([], 50)).toBeNaN()
    expect(percentile([10, 20, 30, 40, 50], 50)).toBe(30)
    expect(percentile([10, 20, 30, 40, 50], 95)).toBe(50)
  })
})
