import { describe, expect, test } from 'bun:test'
import path from 'node:path'
import {
  buildCellMatrix,
  checkBudget,
  DEFAULT_BUDGET_USD,
  estimateCostUsd,
  parseAuditArgs,
  requireModalEnv
} from '../modal/audit'

const AUDIT_CLI = path.resolve(import.meta.dir, '../modal/audit.ts')

describe('Modal audit matrix and budget guard', () => {
  test('buildCellMatrix for --runs 2 produces the literal list of 12 cells', () => {
    const cells = buildCellMatrix({ runs: 2, minutes: 3 })

    expect(cells).toEqual([
      {
        cellId: 'react-desktop-r01',
        client: 'react',
        profile: 'desktop',
        width: 1280,
        height: 800,
        zoom: 1.0,
        minutes: 3,
        runIndex: 0
      },
      {
        cellId: 'react-desktop-r02',
        client: 'react',
        profile: 'desktop',
        width: 1280,
        height: 800,
        zoom: 1.0,
        minutes: 3,
        runIndex: 1
      },
      {
        cellId: 'react-desktop-zoom-r01',
        client: 'react',
        profile: 'desktop-zoom',
        width: 1024,
        height: 768,
        zoom: 1.1,
        minutes: 3,
        runIndex: 0
      },
      {
        cellId: 'react-desktop-zoom-r02',
        client: 'react',
        profile: 'desktop-zoom',
        width: 1024,
        height: 768,
        zoom: 1.1,
        minutes: 3,
        runIndex: 1
      },
      {
        cellId: 'react-phone-r01',
        client: 'react',
        profile: 'phone',
        width: 390,
        height: 844,
        zoom: 1.0,
        minutes: 3,
        runIndex: 0
      },
      {
        cellId: 'react-phone-r02',
        client: 'react',
        profile: 'phone',
        width: 390,
        height: 844,
        zoom: 1.0,
        minutes: 3,
        runIndex: 1
      },
      {
        cellId: 'rune-desktop-r01',
        client: 'rune',
        profile: 'desktop',
        width: 1280,
        height: 800,
        zoom: 1.0,
        minutes: 3,
        runIndex: 0
      },
      {
        cellId: 'rune-desktop-r02',
        client: 'rune',
        profile: 'desktop',
        width: 1280,
        height: 800,
        zoom: 1.0,
        minutes: 3,
        runIndex: 1
      },
      {
        cellId: 'rune-desktop-zoom-r01',
        client: 'rune',
        profile: 'desktop-zoom',
        width: 1024,
        height: 768,
        zoom: 1.1,
        minutes: 3,
        runIndex: 0
      },
      {
        cellId: 'rune-desktop-zoom-r02',
        client: 'rune',
        profile: 'desktop-zoom',
        width: 1024,
        height: 768,
        zoom: 1.1,
        minutes: 3,
        runIndex: 1
      },
      {
        cellId: 'rune-phone-r01',
        client: 'rune',
        profile: 'phone',
        width: 390,
        height: 844,
        zoom: 1.0,
        minutes: 3,
        runIndex: 0
      },
      {
        cellId: 'rune-phone-r02',
        client: 'rune',
        profile: 'phone',
        width: 390,
        height: 844,
        zoom: 1.0,
        minutes: 3,
        runIndex: 1
      }
    ])
  })

  test('estimateCostUsd for 96 cells of 10 minutes is $8.47 within one cent', () => {
    const cells = buildCellMatrix({ runs: 16, minutes: 10 })
    expect(cells).toHaveLength(96)

    const estimate = estimateCostUsd(cells.length, 10)
    expect(Math.abs(estimate - 8.47)).toBeLessThan(0.01)
    expect(estimate.toFixed(2)).toBe('8.47')

    expect(checkBudget(estimate, 15)).toEqual({ ok: true })
    expect(checkBudget(estimate, 5)).toEqual({
      ok: false,
      message: 'estimate $8.47 exceeds budget $5'
    })
  })

  test('audit.ts exits non-zero with refusal message when estimate exceeds --budget-usd 5', async () => {
    const proc = Bun.spawn(
      [
        'bun',
        AUDIT_CLI,
        '--sha',
        'deadbeef',
        '--runs',
        '16',
        '--minutes',
        '10',
        '--budget-usd',
        '5'
      ],
      { stdout: 'pipe', stderr: 'pipe' }
    )
    const [stdout, stderr, exitCode] = await Promise.all([
      new Response(proc.stdout).text(),
      new Response(proc.stderr).text(),
      proc.exited
    ])

    expect(exitCode).not.toBe(0)
    expect(stdout.trim()).toBe('cells 96, estimate $8.47')
    expect(stderr.trim()).toBe('estimate $8.47 exceeds budget $5')
  })

  test('audit.ts defaults --budget-usd to 15 and refuses runs exceeding $15', async () => {
    const defaults = parseAuditArgs(['--sha', 'deadbeef'])
    expect(defaults.budgetUsd).toBe(DEFAULT_BUDGET_USD)
    expect(defaults.budgetUsd).toBe(15)

    const proc = Bun.spawn(
      ['bun', AUDIT_CLI, '--sha', 'deadbeef', '--runs', '30', '--minutes', '10'],
      { stdout: 'pipe', stderr: 'pipe' }
    )
    const [stdout, stderr, exitCode] = await Promise.all([
      new Response(proc.stdout).text(),
      new Response(proc.stderr).text(),
      proc.exited
    ])

    expect(exitCode).not.toBe(0)
    expect(stdout.trim()).toBe('cells 180, estimate $15.88')
    expect(stderr.trim()).toBe('estimate $15.88 exceeds budget $15')
  })

  test('parseAuditArgs validates flags and filters clients and profiles', () => {
    const opts = parseAuditArgs([
      '--sha',
      '3114971b6e3c',
      '--runs',
      '2',
      '--minutes',
      '3',
      '--budget-usd',
      '2',
      '--client',
      'rune',
      '--profile',
      'desktop-zoom,phone'
    ])

    expect(opts.sha).toBe('3114971b6e3c')
    expect(opts.runs).toBe(2)
    expect(opts.minutes).toBe(3)
    expect(opts.budgetUsd).toBe(2)
    expect(opts.clients).toEqual(['rune'])
    expect(opts.profiles.map((p) => p.name)).toEqual(['desktop-zoom', 'phone'])

    const subset = buildCellMatrix({
      runs: opts.runs,
      minutes: opts.minutes,
      clients: opts.clients,
      profiles: opts.profiles
    })
    expect(subset).toHaveLength(4)

    expect(() => parseAuditArgs(['--sha', 'not-a-sha!'])).toThrow(/--sha/)
    expect(() => parseAuditArgs(['--sha', '3114971b6e3c', '--minutes', '60'])).toThrow(/--minutes/)
    expect(() => buildCellMatrix({ runs: 1, minutes: 60 })).toThrow(/minutes/)
  })

  test('requireModalEnv requires MODAL_TOKEN_ID and MODAL_TOKEN_SECRET from environment', () => {
    expect(() => requireModalEnv({})).toThrow(/MODAL_TOKEN_ID/)
    expect(() => requireModalEnv({ MODAL_TOKEN_ID: 'only-id' })).toThrow(/MODAL_TOKEN_SECRET/)
    expect(() =>
      requireModalEnv({ MODAL_TOKEN_ID: 'id-val', MODAL_TOKEN_SECRET: 'sec-val' })
    ).not.toThrow()
  })
})
