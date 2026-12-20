/**
 * Scores each Android capture against its screen's reference. A PWA screen is
 * paired with the PWA capture by name: tag bounds within a tolerance (dp) and
 * a perceptual pixel score. A mockup screen is scored against its vendored
 * mockup image at 412x915, with no bounds, and the PWA capture rides along as
 * the before picture.
 *
 *   bun tools/parity-android/compare.ts --pwa <dir> --android <dir> --out <dir>
 *
 * Each side's directory holds `<screen>.png` and `<screen>.bounds.json`. The
 * output directory gets the report (`index.html`, `summary.md`,
 * `results.json`) and, per screen, the captures, the mockup and the diff image.
 */

import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'
import { PERCEPTUAL_THRESHOLD } from '../parity/diff'
import { perceptualMask } from '../parity/perceptual'
import { type Image, readPng, writePng } from '../parity/png'
import { renderReport, renderSummary } from './report.html'
import { mockupImage, SCREENS } from './screens'

export interface Box {
  tag: string
  index: number
  x: number
  y: number
  width: number
  height: number
}

export interface BoundsFile {
  screen: string
  side: 'pwa' | 'android'
  boxes: Box[]
}

export type BoundsStatus = 'ok' | 'fail' | 'missing-android' | 'missing-pwa'

export interface BoundsRow {
  tag: string
  index: number
  pwa: Box | null
  android: Box | null
  /** Largest edge difference in dp; null when one side lacks the element. */
  delta: number | null
  status: BoundsStatus
}

export interface PixelScore {
  /** Share of compared pixels that match perceptually, 0-100. */
  score: number
  differing: number
  compared: number
  /** Set when the two captures differ in size; only the shared area is compared. */
  sizeNote: string | null
}

export interface ScreenResult {
  name: string
  title: string
  theme: string
  /**
   * The redesign mockup screen the Android capture is scored against, or null
   * when the PWA capture is the reference. Only PWA screens can fail the job.
   */
  mockup: string | null
  pwa: boolean
  android: boolean
  pixel: PixelScore | null
  /** Empty for a mockup screen: the mockup has no tagged elements. */
  bounds: BoundsRow[]
  boundsFailures: number
}

/** Bounds within this many dp on every edge match. */
export const TOLERANCE_DP = 2

const key = (box: Box) => `${box.tag}#${box.index}`

/** Pairs boxes by tag and occurrence and flags every edge off by more than `tolerance`. */
export function compareBounds(pwa: Box[], android: Box[], tolerance = TOLERANCE_DP): BoundsRow[] {
  const androidByKey = new Map(android.map((box) => [key(box), box]))
  const rows: BoundsRow[] = []
  for (const p of pwa) {
    const a = androidByKey.get(key(p)) ?? null
    androidByKey.delete(key(p))
    if (!a) {
      rows.push({
        tag: p.tag,
        index: p.index,
        pwa: p,
        android: null,
        delta: null,
        status: 'missing-android'
      })
      continue
    }
    const delta = Math.max(
      Math.abs(p.x - a.x),
      Math.abs(p.y - a.y),
      Math.abs(p.x + p.width - (a.x + a.width)),
      Math.abs(p.y + p.height - (a.y + a.height))
    )
    rows.push({
      tag: p.tag,
      index: p.index,
      pwa: p,
      android: a,
      delta,
      status: delta > tolerance ? 'fail' : 'ok'
    })
  }
  for (const a of androidByKey.values()) {
    rows.push({
      tag: a.tag,
      index: a.index,
      pwa: null,
      android: a,
      delta: null,
      status: 'missing-pwa'
    })
  }
  return rows.sort((x, y) => x.tag.localeCompare(y.tag) || x.index - y.index)
}

/** Perceptual pixel score over the area both captures share, plus the diff image. */
export function pixelScore(a: Image, b: Image): { score: PixelScore; diff: Image } {
  const width = Math.min(a.width, b.width)
  const height = Math.min(a.height, b.height)
  const crop = (img: Image): Image => {
    if (img.width === width && img.height === height) return img
    const data = new Uint8Array(width * height * 4)
    for (let row = 0; row < height; row++) {
      const from = row * img.width * 4
      data.set(img.data.subarray(from, from + width * 4), row * width * 4)
    }
    return { width, height, data }
  }
  const left = crop(a)
  const right = crop(b)
  const mask = perceptualMask(left, right, PERCEPTUAL_THRESHOLD)
  const diff: Image = { width, height, data: new Uint8Array(width * height * 4) }
  let differing = 0
  for (let i = 0; i < mask.length; i++) {
    const o = i * 4
    if (mask[i]) {
      differing++
      diff.data.set([230, 40, 40, 255], o)
    } else {
      // The reference frame, faded, so the red marks read against it.
      const y = left.data[o] * 0.3 + left.data[o + 1] * 0.59 + left.data[o + 2] * 0.11
      const v = 255 - (255 - y) * 0.25
      diff.data.set([v, v, v, 255], o)
    }
  }
  const compared = width * height
  const sizeNote =
    a.width === b.width && a.height === b.height
      ? null
      : `reference ${a.width}x${a.height} px, Android ${b.width}x${b.height} px; compared the shared ${width}x${height}`
  return {
    score: {
      score: compared ? (100 * (compared - differing)) / compared : 0,
      differing,
      compared,
      sizeNote
    },
    diff
  }
}

/**
 * Averages each `factor`x`factor` block into one pixel. The Android capture is
 * drawn at scale 3, and the mockup images are 1x, so this brings it to their size.
 */
export function downscale(img: Image, factor: number): Image {
  const width = Math.floor(img.width / factor)
  const height = Math.floor(img.height / factor)
  const data = new Uint8Array(width * height * 4)
  const area = factor * factor
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      for (let c = 0; c < 4; c++) {
        let sum = 0
        for (let dy = 0; dy < factor; dy++) {
          const row = (y * factor + dy) * img.width
          for (let dx = 0; dx < factor; dx++) sum += img.data[(row + x * factor + dx) * 4 + c]
        }
        data[(y * width + x) * 4 + c] = Math.round(sum / area)
      }
    }
  }
  return { width, height, data }
}

/** The Android capture at the mockup's size when it is a whole multiple of it, else as is. */
export function toMockupSize(android: Image, mockup: Image): Image {
  const factor = android.width / mockup.width
  return Number.isInteger(factor) && factor > 1 && android.height === mockup.height * factor
    ? downscale(android, factor)
    : android
}

/** The boxes of `tags` in `file`, renumbered per tag from the top so both sides count alike. */
export function readBounds(file: string, tags: readonly string[]): Box[] {
  if (!existsSync(file)) return []
  const boxes = (JSON.parse(readFileSync(file, 'utf8')) as BoundsFile).boxes
  return tags.flatMap((tag) =>
    boxes
      .filter((box) => box.tag === tag)
      .sort((a, b) => a.y - b.y || a.x - b.x)
      .map((box, index) => ({ ...box, index }))
  )
}

/**
 * Compares every listed screen against its reference; copies the captures and
 * the mockup and writes the diff into `out`. A missing capture is reported in
 * the result, never thrown.
 */
export function compareDirs(pwaDir: string, androidDir: string, out: string): ScreenResult[] {
  mkdirSync(out, { recursive: true })
  return SCREENS.map((screen) => {
    const pwaPng = join(pwaDir, `${screen.name}.png`)
    const androidPng = join(androidDir, `${screen.name}.png`)
    const pwa = existsSync(pwaPng)
    const android = existsSync(androidPng)
    if (pwa) copyFileSync(pwaPng, join(out, `${screen.name}.pwa.png`))
    if (android) copyFileSync(androidPng, join(out, `${screen.name}.android.png`))
    const base = { name: screen.name, title: screen.title, theme: screen.theme, pwa, android }
    const diffPng = join(out, `${screen.name}.diff.png`)

    const mockupPng = mockupImage(screen)
    if (mockupPng) {
      const hasMockup = existsSync(mockupPng)
      if (hasMockup) copyFileSync(mockupPng, join(out, `${screen.name}.mockup.png`))
      let pixel: PixelScore | null = null
      if (hasMockup && android) {
        const mockup = readPng(mockupPng)
        const { score, diff } = pixelScore(mockup, toMockupSize(readPng(androidPng), mockup))
        writePng(diffPng, diff)
        pixel = score
      }
      return { ...base, mockup: screen.mockup, pixel, bounds: [], boundsFailures: 0 }
    }

    let pixel: PixelScore | null = null
    if (pwa && android) {
      const { score, diff } = pixelScore(readPng(pwaPng), readPng(androidPng))
      writePng(diffPng, diff)
      pixel = score
    }
    const bounds = compareBounds(
      readBounds(join(pwaDir, `${screen.name}.bounds.json`), screen.tags),
      readBounds(join(androidDir, `${screen.name}.bounds.json`), screen.tags)
    )
    return {
      ...base,
      mockup: null,
      pixel,
      bounds,
      boundsFailures: bounds.filter((row) => row.status === 'fail').length
    }
  })
}

if (import.meta.main) {
  const { values } = parseArgs({
    options: {
      pwa: { type: 'string', default: '/tmp/parity-android/pwa' },
      android: { type: 'string', default: '/tmp/parity-android/android' },
      out: { type: 'string', default: '/tmp/parity-android/report' },
      meta: { type: 'string', default: '' }
    }
  })
  const out = resolve(values.out as string)
  const results = compareDirs(resolve(values.pwa as string), resolve(values.android as string), out)
  writeFileSync(join(out, 'results.json'), `${JSON.stringify(results, null, 2)}\n`)
  writeFileSync(join(out, 'index.html'), renderReport(results, values.meta as string))
  const summary = renderSummary(results)
  writeFileSync(join(out, 'summary.md'), summary)
  console.log(summary)
}
