/**
 * Renders the redesign mockup screens that parity screens map to into
 * `mockup/<id>.png` (or `<id>-light.png`), at the Android capture's 412x915.
 *
 *   bun tools/parity-android/render-mockups.ts --page <built mockup index.html>
 *
 * The mockup page draws each phone at 390x844 CSS px with a status bar, a
 * gesture bar and rounded corners. The Android captures are 412x915 dp with
 * none of those. Scaling the 390-wide picture up would grow every element by
 * 5.6% and stretch it 7.7% taller, so instead the phone is laid out again at
 * 412x915 (1 CSS px = 1 dp) with the bars and corners hidden, drawn at scale 3
 * and averaged down with the same `downscale` that shrinks the Android capture.
 * ffmpeg then stores each one as an RGB PNG at full compression (lossless,
 * about a third smaller than the RGBA PNG).
 */

import { execFileSync } from 'node:child_process'
import { mkdirSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'
import { chromium } from 'playwright'
import { readPng, writePng } from '../parity/png'
import { downscale } from './compare'
import { MOCKUP_DIR, mockupImage, SCREENS, type Theme } from './screens'

const SCALE = 3

const PHONE_AT_PARITY_VIEWPORT = `
.ph { width: 412px !important; height: 915px !important; border-radius: 0 !important; box-shadow: none !important; }
.ph .sb, .ph .gbar { display: none !important; }
.spin { animation: none !important; }
`

/** Each mockup image the screen table needs, once. */
function wanted(): { id: string; theme: Theme; file: string }[] {
  const byFile = new Map<string, { id: string; theme: Theme; file: string }>()
  for (const screen of SCREENS) {
    const file = mockupImage(screen)
    if (screen.mockup && file) byFile.set(file, { id: screen.mockup, theme: screen.theme, file })
  }
  return [...byFile.values()]
}

if (import.meta.main) {
  const { values } = parseArgs({ options: { page: { type: 'string' } } })
  if (!values.page) throw new Error('pass --page <built mockup index.html>')
  const page = resolve(values.page)
  mkdirSync(MOCKUP_DIR, { recursive: true })
  const scratch = join(tmpdir(), 'parity-mockup.png')
  const small = join(tmpdir(), 'parity-mockup-1x.png')
  const browser = await chromium.launch()
  try {
    const tab = await browser.newPage({
      viewport: { width: 1480, height: 1200 },
      deviceScaleFactor: SCALE
    })
    await tab.goto(`file://${page}#screens`)
    await tab.evaluate(() => document.fonts.ready)
    await tab.addStyleTag({ content: PHONE_AT_PARITY_VIEWPORT })
    for (const { id, theme, file } of wanted()) {
      await tab.evaluate(
        (dark) => document.documentElement.classList.toggle('dark', dark),
        theme === 'dark'
      )
      await tab.locator(`#${id} .ph`).first().screenshot({ path: scratch, animations: 'disabled' })
      writePng(small, downscale(readPng(scratch), SCALE))
      execFileSync('ffmpeg', [
        '-loglevel',
        'error',
        '-y',
        '-i',
        small,
        '-pix_fmt',
        'rgb24',
        '-compression_level',
        '9',
        '-pred',
        'mixed',
        file
      ])
      console.log(`rendered ${id} (${theme}) to ${file}`)
    }
  } finally {
    await browser.close()
    rmSync(scratch, { force: true })
    rmSync(small, { force: true })
  }
}
