import { describe, expect, test } from 'bun:test'
import { type Box, compareBounds, pixelScore } from '../compare'
import { rankScreens, renderReport, renderSummary } from '../report.html'
import { KNOWN_NITS, SCREENS } from '../screens'

const box = (tag: string, x: number, y: number, index = 0): Box => ({
  tag,
  index,
  x,
  y,
  width: 100,
  height: 44
})

describe('compareBounds', () => {
  test('two boxes 3 dp apart are one bounds failure', () => {
    const rows = compareBounds([box('drawer-search', 8, 158)], [box('drawer-search', 8, 161)])
    expect(rows.filter((row) => row.status === 'fail')).toHaveLength(1)
    expect(rows[0].delta).toBe(3)
  })

  test('a 2 dp shift is inside the tolerance', () => {
    const rows = compareBounds([box('chat-row', 8, 247)], [box('chat-row', 10, 247)])
    expect(rows.map((row) => row.status)).toEqual(['ok'])
  })

  test('pairs repeated tags by occurrence and reports one-sided tags', () => {
    const rows = compareBounds(
      [box('chat-row', 8, 247, 0), box('chat-row', 8, 293, 1), box('plan-bar', 20, 64)],
      [box('chat-row', 8, 247, 0), box('chat-row', 8, 301, 1), box('rail', 340, 128)]
    )
    expect(rows.map((row) => `${row.tag}#${row.index}:${row.status}`)).toEqual([
      'chat-row#0:ok',
      'chat-row#1:fail',
      'plan-bar#0:missing-android',
      'rail#0:missing-pwa'
    ])
  })
})

describe('pixelScore', () => {
  const image = (width: number, height: number, grey: number) => {
    const data = new Uint8Array(width * height * 4).fill(grey)
    for (let i = 3; i < data.length; i += 4) data[i] = 255
    return { width, height, data }
  }

  test('identical frames score 100', () => {
    expect(pixelScore(image(8, 8, 200), image(8, 8, 200)).score.score).toBe(100)
  })

  test('a frame of another colour scores 0, and a size mismatch is noted', () => {
    const { score } = pixelScore(image(8, 8, 255), image(8, 10, 0))
    expect(score.score).toBe(0)
    expect(score.compared).toBe(64)
    expect(score.sizeNote).toContain('8x10')
  })
})

describe('report', () => {
  const result = (name: string, score: number | null, boundsFailures = 0) => ({
    name,
    title: name,
    theme: 'dark',
    pwa: true,
    android: score !== null,
    pixel: score === null ? null : { score, differing: 0, compared: 1, sizeNote: null },
    bounds: [],
    boundsFailures
  })

  test('ranks a missing capture first, then bounds failures, then the lowest score', () => {
    const ranked = rankScreens([
      result('a', 90),
      result('b', null),
      result('c', 95, 2),
      result('d', 70)
    ])
    expect(ranked.map((r) => r.name)).toEqual(['b', 'c', 'd', 'a'])
  })

  test('the page has a row per screen and every known nit; the summary lists five', () => {
    const results = SCREENS.map((screen, i) => result(screen.name, 50 + i))
    const html = renderReport(results)
    for (const screen of SCREENS) expect(html).toContain(`id="${screen.name}"`)
    for (const nit of KNOWN_NITS) expect(html).toContain(`data-nit="${nit.id}"`)
    const worst = renderSummary(results)
      .split('\n')
      .filter((line) => /^\| \d \|/.test(line))
    expect(worst).toHaveLength(5)
  })
})
