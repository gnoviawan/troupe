/**
 * The widths lane: the same screens at the widths the matrix does not cover, to catch text
 * cut off, overlap and layouts that break. The desktop profile (a mouse) captures 1600, 1280,
 * 900 and 640 CSS pixels wide (640 is a 1280 window at 200% zoom); `--phone` (touch) captures
 * 390 and 320. At each width it frames the launcher and the seeded chat.
 *
 *   bun tools/parity/lanes/widths.ts --port 8199 --root /tmp/rune-widths \
 *     --server-bin <troupe-server> --dist <dist-web> [--phone]
 *
 * Writes `<client>-<width>-<screen>.png` and `pair-<width>-<screen>.png` (React left, Rune
 * right) under the root. It checks nothing itself: look at the frames.
 */

import { existsSync, readdirSync, rmSync } from 'node:fs'
import path from 'node:path'
import { parseArgs } from 'node:util'
import { type Browser, chromium } from 'playwright'
import { REFERENCE_ARGS } from '../drivers/chromium'
import { runeWebArgs } from '../drivers/rune-web'
import { REPO_DIR } from '../server'
import { createWorld } from '../world'
import { type Client, inReact, inRune, type LaneOptions, shot, writePairs } from './kit'

const { values } = parseArgs({
  args: Bun.argv.slice(2),
  options: {
    port: { type: 'string', default: '8199' },
    root: { type: 'string', default: '/tmp/troupe-parity/widths' },
    'server-bin': { type: 'string' },
    dist: { type: 'string', default: path.join(REPO_DIR, 'dist-web') },
    phone: { type: 'boolean', default: false },
    only: { type: 'string' }
  }
})
const options: LaneOptions = {
  root: path.resolve(values.root as string),
  phone: values.phone === true,
  dist: path.resolve(values.dist as string),
  device: 'widths'
}
const WIDTHS = options.phone
  ? [
      [390, 844],
      [320, 640]
    ]
  : [
      [1600, 900],
      [1280, 800],
      [900, 700],
      [640, 400]
    ]
/** The seeded chat's title starts with these words. */
const CHAT = 'How does the web'
/** Text only the seeded chat's transcript shows (the rail's title does not), so a frame waits for it. */
const TRANSCRIPT = 'Where else is the chat route parsed?'

async function run(client: Client): Promise<void> {
  for (const [width, height] of WIDTHS) {
    await client.page.setViewportSize({ width, height })
    await client.page.waitForTimeout(800)
    await shot(client, options.root, `${width}-a-launcher`)
  }
  if (options.phone) return
  // The rail lists the chat only on the desktop shell.
  await client.page.setViewportSize({ width: 1280, height: 800 })
  await client.page.waitForTimeout(800)
  try {
    await client.click(CHAT, false)
  } catch (error) {
    console.log(`${client.name}: could not open the chat: ${error}`)
    return
  }
  if (!(await client.sees(TRANSCRIPT, 30_000))) {
    console.log(`${client.name}: the chat's transcript never showed; no chat frames`)
    return
  }
  for (const [width, height] of WIDTHS) {
    await client.page.setViewportSize({ width, height })
    await client.page.waitForTimeout(800)
    await shot(client, options.root, `${width}-b-chat`)
  }
}

// Frames from an earlier run in the same root would pair with this run's: start clean.
const earlier = existsSync(options.root) ? readdirSync(options.root, { withFileTypes: true }) : []
for (const file of earlier.filter((f) => f.isFile())) {
  if (/^(react|rune|pair)-.*\.png$/.test(file.name)) rmSync(path.join(options.root, file.name))
}

const world = await createWorld({
  port: Number(values.port),
  root: options.root,
  binary: values['server-bin']
})
let browser: Browser | undefined
try {
  browser = await chromium.launch({ args: runeWebArgs(REFERENCE_ARGS) })
  if (values.only !== 'rune') await inReact(browser, world, options, run)
  if (values.only !== 'react') await inRune(browser, world, options, run)
} finally {
  try {
    writePairs(options.root)
  } finally {
    try {
      await browser?.close()
    } finally {
      try {
        world.ws.close()
      } finally {
        await world.server.stop()
      }
    }
  }
}
