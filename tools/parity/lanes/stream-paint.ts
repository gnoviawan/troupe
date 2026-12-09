/**
 * A side-by-side recording of one streamed reply.
 *
 * Motion stays on, so React's word fade is visible. Rune draws each word on
 * the frame it arrives. Both clients send the scripted agent's first prompt.
 * Frames start when the reply heading is on screen, then every 200 ms.
 *
 *   STREAM_CHUNK_MS=100 bun tools/parity/lanes/stream-paint.ts --server-bin <troupe-server>
 *
 * Writes `frames/react-NNNN.png`, `frames/rune-NNNN.png` and `stream.mp4`.
 */

import { mkdirSync } from 'node:fs'
import path from 'node:path'
import { parseArgs } from 'node:util'
import { type Browser, chromium, type Page } from 'playwright'
import { SCRIPT_PROMPTS } from '../agent/script'
import { REFERENCE_ARGS } from '../drivers/chromium'
import { VIEWPORT } from '../drivers/react'
import { runeWebDist } from '../drivers/rune-apps'
import { mirrorPoint, runeWebArgs } from '../drivers/rune-web'
import { REPO_DIR } from '../server'
import { AGENT, createWorld, prepareDevice, TOKEN, type World } from '../world'
import { until } from './kit'

const PROMPT = SCRIPT_PROMPTS[0]
const FRAME_MS = 200
const FRAME_COUNT = 48

const { values } = parseArgs({
  args: Bun.argv.slice(2),
  options: {
    port: { type: 'string', default: '8206' },
    root: { type: 'string', default: '/tmp/troupe-parity/stream-paint' },
    'server-bin': { type: 'string' },
    dist: { type: 'string', default: path.join(REPO_DIR, 'dist-web') }
  }
})

const root = path.resolve(values.root as string)
const dist = path.resolve(values.dist as string)
const frames = path.join(root, 'frames')
mkdirSync(frames, { recursive: true })

// Slow the scripted chunks for a watchable recording. The host passes this env
// through to the agent when the lane process has it, and we also put it on the
// agent config.
if (process.env.STREAM_CHUNK_MS) AGENT.env.STREAM_CHUNK_MS = process.env.STREAM_CHUNK_MS

async function grab(page: Page, file: string): Promise<void> {
  await page.evaluate(
    () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
  )
  await page.screenshot({ path: file })
}

async function runeSees(page: Page, text: string, ms: number): Promise<boolean> {
  return until(async () => (await mirrorPoint(page, text, false)) !== null, ms)
}

async function sendReact(page: Page): Promise<void> {
  const editor = page.locator('[contenteditable="true"]').first()
  await editor.click({ timeout: 20_000 })
  await page.keyboard.type(PROMPT, { delay: 5 })
  await page.waitForTimeout(150)
  await page.keyboard.press('Enter')
}

async function sendRune(page: Page): Promise<void> {
  let point: { x: number; y: number } | null = null
  await until(async () => {
    point = await mirrorPoint(page, 'Message', false)
    return point !== null
  }, 20_000)
  if (!point) throw new Error('the Rune composer never showed')
  await page.mouse.click(point.x, point.y)
  await page.keyboard.type(PROMPT, { delay: 5 })
  await page.waitForTimeout(150)
  await page.keyboard.press('Enter')
}

/** Frames from the moment the prompt is sent, so both clients start together. */
async function burst(page: Page, name: 'react' | 'rune'): Promise<void> {
  for (let i = 0; i < FRAME_COUNT; i++) {
    const file = path.join(frames, `${name}-${String(i).padStart(4, '0')}.png`)
    await grab(page, file)
    if (i + 1 < FRAME_COUNT) await page.waitForTimeout(FRAME_MS)
  }
}

async function runReact(browser: Browser, world: World): Promise<void> {
  const device = 'stream-paint-react'
  await prepareDevice(world, device)
  const context = await browser.newContext({
    viewport: VIEWPORT,
    colorScheme: 'dark',
    reducedMotion: 'no-preference',
    serviceWorkers: 'block',
    deviceScaleFactor: 1
  })
  await context.route(`${world.server.baseUrl}/**`, async (route) => {
    const url = new URL(route.request().url())
    const file = path.join(dist, url.pathname === '/' ? 'index.html' : url.pathname)
    const local = file.startsWith(dist) && (await Bun.file(file).exists())
    if (route.request().method() === 'GET' && local) await route.fulfill({ path: file })
    else await route.continue()
  })
  await context.addInitScript(
    ({ token, deviceId }) => {
      localStorage.setItem('termul.webAuthToken', token)
      localStorage.setItem('termul.deviceId', deviceId)
      localStorage.setItem('termul.renameNotice', 'dismissed')
    },
    { token: TOKEN, deviceId: device }
  )
  if (world.clock) await context.clock.setFixedTime(world.clock)
  const page = await context.newPage()
  try {
    await page.goto(`${world.server.baseUrl}/`)
    await page.getByText('What should we do in alpha?').first().waitFor({ timeout: 60_000 })
    await sendReact(page)
    await burst(page, 'react')
  } finally {
    await context.close()
  }
}

async function runRune(browser: Browser, world: World): Promise<void> {
  const device = 'stream-paint-rune'
  await prepareDevice(world, device)
  // Serve the wasm bundle with the same route intercept React uses, so /ws
  // stays on the server. The static proxy was leaving Rune on "Reconnecting".
  const runeDist = runeWebDist('troupe')
  const context = await browser.newContext({
    viewport: VIEWPORT,
    colorScheme: 'dark',
    reducedMotion: 'no-preference',
    serviceWorkers: 'block',
    deviceScaleFactor: 1
  })
  if (world.clock) await context.clock.setFixedTime(world.clock)
  await context.addInitScript(
    ({ token, deviceId }) => {
      localStorage.setItem('termul.webAuthToken', token)
      localStorage.setItem('termul.deviceId', deviceId)
    },
    { token: TOKEN, deviceId: device }
  )
  await context.route(`${world.server.baseUrl}/**`, async (route) => {
    const url = new URL(route.request().url())
    const rel = url.pathname === '/' ? 'index.html' : url.pathname.replace(/^\/+/, '')
    const file = path.resolve(runeDist, rel)
    const local = file === runeDist || file.startsWith(runeDist + path.sep)
    if (route.request().method() === 'GET' && local && (await Bun.file(file).exists())) {
      await route.fulfill({ path: file })
    } else {
      await route.continue()
    }
  })
  const page = await context.newPage()
  try {
    await page.goto(`${world.server.baseUrl}/`)
    const up = await runeSees(page, 'What should we do in alpha?', 60_000)
    if (!up) {
      await page.screenshot({ path: path.join(root, 'rune-boot.png') })
      throw new Error('Rune never reached the launcher')
    }
    await sendRune(page)
    await burst(page, 'rune')
  } finally {
    await context.close()
  }
}

const browser: Browser = await chromium.launch({ args: runeWebArgs(REFERENCE_ARGS) })
const world = await createWorld({
  port: Number(values.port),
  root,
  binary: values['server-bin']
})
try {
  await runReact(browser, world)
  await runRune(browser, world)
  console.log(`frames in ${frames}`)
} finally {
  await world.server.stop()
  await browser.close()
}
