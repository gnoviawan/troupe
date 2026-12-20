import { describe, expect, test } from 'bun:test'
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { type Image, readPng, writePng } from '../../parity/png'
import {
  type Box,
  compareBounds,
  compareDirs,
  downscale,
  pixelScore,
  type ScreenResult
} from '../compare'
import { rankScreens, renderReport, renderSummary, scoreText } from '../report.html'
import { KNOWN_NITS, mockupImage, SCREENS } from '../screens'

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

/** `img` with every pixel repeated `factor` times each way, the way a scale-3 capture draws it. */
function upscale(img: Image, factor: number): Image {
  const width = img.width * factor
  const height = img.height * factor
  const data = new Uint8Array(width * height * 4)
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const from = (Math.floor(y / factor) * img.width + Math.floor(x / factor)) * 4
      data.set(img.data.subarray(from, from + 4), (y * width + x) * 4)
    }
  }
  return { width, height, data }
}

describe('mockup screens', () => {
  test('every mockup screen has its vendored image at the 412x915 parity viewport', () => {
    for (const screen of SCREENS.filter((s) => s.mockup !== null)) {
      const file = mockupImage(screen)
      expect(file).not.toBeNull()
      const img = readPng(file as string)
      expect(`${screen.name}: ${img.width}x${img.height}`).toBe(`${screen.name}: 412x915`)
    }
  })

  test('downscale averages each block into one pixel', () => {
    const row = [0, 0, 0, 255, 200, 100, 50, 255]
    const img: Image = { width: 2, height: 2, data: new Uint8Array([...row, ...row]) }
    expect(Array.from(downscale(img, 2).data)).toEqual([100, 50, 25, 255])
  })

  test('a scale-3 Android capture that draws the mockup scores 100, and a missing one is reported, not thrown', () => {
    const root = mkdtempSync(join(tmpdir(), 'parity-compare-'))
    try {
      const [first, ...rest] = SCREENS.filter((s) => s.mockup !== null)
      for (const dir of ['pwa', 'android']) mkdirSync(join(root, dir))
      writePng(
        join(root, 'android', `${first.name}.png`),
        upscale(readPng(mockupImage(first) as string), 3)
      )
      const results = compareDirs(join(root, 'pwa'), join(root, 'android'), join(root, 'out'))
      const byName = new Map(results.map((r) => [r.name, r]))
      expect(byName.get(first.name)?.pixel?.score).toBe(100)
      expect(byName.get(first.name)?.pixel?.sizeNote).toBeNull()
      for (const screen of rest) {
        const r = byName.get(screen.name) as ScreenResult
        expect(scoreText(r)).toBe('missing Android capture')
        expect(r.bounds).toEqual([])
      }
    } finally {
      rmSync(root, { recursive: true, force: true })
    }
  })
})

describe('report', () => {
  const result = (
    name: string,
    score: number | null,
    boundsFailures = 0,
    mockup: string | null = null
  ): ScreenResult => ({
    name,
    title: name,
    theme: 'dark',
    mockup,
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

  test('the page has a row per screen and every known nit', () => {
    const results = SCREENS.map((screen, i) => result(screen.name, 50 + i, 0, screen.mockup))
    const html = renderReport(results)
    for (const screen of SCREENS) expect(html).toContain(`id="${screen.name}"`)
    for (const nit of KNOWN_NITS) expect(html).toContain(`data-nit="${nit.id}"`)
  })

  test('a mockup screen shows the mockup and its score, with no bounds table', () => {
    const html = renderReport([result('shell', 42.25, 0, 'home')])
    expect(html).toContain('src="shell.mockup.png"')
    expect(html).toContain('42.3%')
    expect(html).not.toContain('class="bounds"')
  })

  test('the summary lists every mockup screen and the worst five PWA screens', () => {
    const results = [
      ...['a', 'b', 'c', 'd', 'e', 'f'].map((name, i) => result(name, 60 + i)),
      result('m1', 30, 0, 'home'),
      result('m2', null, 0, 'c-new-chat')
    ]
    const summary = renderSummary(results)
    const worst = summary.split('\n').filter((line) => /^\| \d \|/.test(line))
    expect(worst).toHaveLength(5)
    expect(summary).toContain('| m1 | `home` | 30.0% |')
    expect(summary).toContain('| m2 | `c-new-chat` | missing Android capture |')
  })

  test('with every screen on the mockup, the summary says no screen is gated', () => {
    const summary = renderSummary([result('m1', 30, 0, 'home')])
    expect(summary).toContain('None. The redesign mockup covers every screen.')
  })
})
