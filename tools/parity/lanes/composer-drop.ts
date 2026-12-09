/**
 * Playwright file drop on the React web client and the Rune web client.
 *
 *   bun tools/parity/lanes/composer-drop.ts --port 8204 --root /tmp/troupe-parity/composer-drop --server-bin PATH
 *
 * Holds a drag of shot.png and notes.md over the launcher composer, writes
 * `<client>-overlay.png`, then drops and writes `<client>-chips.png`.
 */

import { mkdirSync } from 'node:fs'
import path from 'node:path'
import { parseArgs } from 'node:util'
import { chromium, type Page } from 'playwright'
import { REFERENCE_ARGS } from '../drivers/chromium'
import { runeWebDist, serveRuneClient } from '../drivers/rune-apps'
import { mirrorPoint, openRuneWeb, runeWebArgs } from '../drivers/rune-web'
import { REPO_DIR } from '../server'
import { createWorld, prepareDevice, TOKEN } from '../world'

const { values } = parseArgs({
  args: Bun.argv.slice(2),
  options: {
    port: { type: 'string', default: '8204' },
    root: { type: 'string', default: '/tmp/troupe-parity/composer-drop' },
    'server-bin': { type: 'string' },
    dist: { type: 'string' }
  }
})

const root = path.resolve(values.root as string)
mkdirSync(root, { recursive: true })
const VIEWPORT = { width: 1280, height: 800 }
const PNG =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=='

async function hold(page: Page, x: number, y: number, where: 'react' | 'rune'): Promise<string> {
  return page.evaluate(
    ({ x, y, png, where }) => {
      const bytes = Uint8Array.from(atob(png), (c) => c.charCodeAt(0))
      const data = new DataTransfer()
      data.items.add(new File([bytes], 'shot.png', { type: 'image/png' }))
      data.items.add(new File(['# hi\n'], 'notes.md', { type: 'text/markdown' }))
      const target = where === 'react' ? document.querySelector('[contenteditable="true"]') : window
      if (!target) return 'no target'
      const init = { bubbles: true, cancelable: true, clientX: x, clientY: y, dataTransfer: data }
      target.dispatchEvent(new DragEvent('dragenter', init))
      target.dispatchEvent(new DragEvent('dragover', init))
      const bag = window as unknown as {
        __drop?: DataTransfer
        __dropTarget?: EventTarget
        __dropXY?: { x: number; y: number }
      }
      bag.__drop = data
      bag.__dropTarget = target
      bag.__dropXY = { x, y }
      return 'held'
    },
    { x, y, png: PNG, where }
  )
}

async function release(page: Page): Promise<string> {
  return page.evaluate(() => {
    const bag = window as unknown as {
      __drop?: DataTransfer
      __dropTarget?: EventTarget
      __dropXY?: { x: number; y: number }
    }
    if (!bag.__drop || !bag.__dropTarget || !bag.__dropXY) return 'no hold'
    const init = {
      bubbles: true,
      cancelable: true,
      clientX: bag.__dropXY.x,
      clientY: bag.__dropXY.y,
      dataTransfer: bag.__drop
    }
    bag.__dropTarget.dispatchEvent(new DragEvent('drop', init))
    return 'dropped'
  })
}

async function hasText(page: Page, text: string): Promise<boolean> {
  return page.evaluate((text) => document.body.innerText.includes(text), text)
}

const world = await createWorld({
  port: Number(values.port),
  root,
  binary: values['server-bin']
})
const reactDist = path.resolve(
  (values.dist as string | undefined) ?? path.join(REPO_DIR, 'dist-web')
)
let browser: Awaited<ReturnType<typeof chromium.launch>> | undefined
try {
  browser = await chromium.launch({ args: runeWebArgs(REFERENCE_ARGS) })
  await prepareDevice(world, 'drop-react')
  const context = await browser.newContext({
    viewport: VIEWPORT,
    colorScheme: 'dark',
    reducedMotion: 'reduce',
    serviceWorkers: 'block'
  })
  await context.route(`${world.server.baseUrl}/**`, async (route) => {
    const url = new URL(route.request().url())
    const file = path.join(reactDist, url.pathname === '/' ? 'index.html' : url.pathname)
    if (
      route.request().method() === 'GET' &&
      file.startsWith(reactDist) &&
      (await Bun.file(file).exists())
    ) {
      await route.fulfill({ path: file })
    } else await route.continue()
  })
  await context.addInitScript(
    ({ token }) => {
      localStorage.setItem('termul.webAuthToken', token)
      localStorage.setItem('termul.deviceId', 'drop-react')
      localStorage.setItem('termul.renameNotice', 'dismissed')
    },
    { token: TOKEN }
  )
  const react = await context.newPage()
  await react.goto(`${world.server.baseUrl}/`)
  const editor = react.locator('[contenteditable="true"]').first()
  await editor.waitFor({ state: 'visible', timeout: 60_000 })
  const box = await editor.boundingBox()
  if (!box) throw new Error('the React composer has no box')
  const point = { x: box.x + box.width / 2, y: box.y + box.height / 2 }
  console.log('react hold', await hold(react, point.x, point.y, 'react'))
  let reactOverlay = false
  for (let i = 0; i < 20 && !reactOverlay; i++) {
    await react.waitForTimeout(100)
    reactOverlay = await hasText(react, 'Drop files to attach')
  }
  await react.screenshot({ path: path.join(root, 'react-overlay.png') })
  console.log('react drop', await release(react))
  let reactChip = false
  for (let i = 0; i < 30 && !reactChip; i++) {
    await react.waitForTimeout(100)
    reactChip = await hasText(react, 'notes.md')
  }
  await react.screenshot({ path: path.join(root, 'react-chips.png') })
  console.log(`react overlay=${reactOverlay} chip=${reactChip}`)
  await context.close()

  await prepareDevice(world, 'drop-rune')
  const served = await serveRuneClient(runeWebDist('troupe'), world.server.baseUrl)
  const rune = await openRuneWeb({
    browser,
    url: `${served.url}/`,
    ready: 'What should we do in alpha?',
    viewport: VIEWPORT,
    storage: { 'termul.webAuthToken': TOKEN, 'termul.deviceId': 'drop-rune' }
  })
  const field = await mirrorPoint(rune.page, 'Message', false)
  if (!field) throw new Error('the Rune composer has no field')
  console.log('rune hold', await hold(rune.page, field.x, field.y, 'rune'), 'at', field)
  let runeOverlay = false
  for (let i = 0; i < 15 && !runeOverlay; i++) {
    await rune.page.waitForTimeout(200)
    runeOverlay = await hasText(rune.page, 'Drop files to attach')
    if (!runeOverlay)
      console.log('rune hold retry', i, await hold(rune.page, field.x, field.y, 'rune'))
  }
  await rune.page.screenshot({ path: path.join(root, 'rune-overlay.png') })
  console.log('rune drop', await release(rune.page))
  let runeChip = false
  for (let i = 0; i < 30 && !runeChip; i++) {
    await rune.page.waitForTimeout(100)
    runeChip = await hasText(rune.page, 'notes.md')
  }
  await rune.page.screenshot({ path: path.join(root, 'rune-chips.png') })
  console.log(`rune overlay=${runeOverlay} chip=${runeChip}`)
  await rune.close()
  await served.close()
  if (!reactOverlay || !reactChip || !runeOverlay || !runeChip) process.exitCode = 1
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
