/**
 * The #2523 lane: the Rune web client keeps painting while a chat's subagents run. It sends
 * `matrix subagent` (two subagents that run for a minute) and takes a frame 5 s and 20 s after
 * Send. Each must paint the first running row's title where the client places it (the mirror's
 * box in Rune), so a launcher still up at 5 s fails even when the chat paints by 20 s, and the
 * two must differ (the rows' elapsed time moves on). React runs the same steps for the pairs.
 *
 *   bun tools/parity/lanes/subagents-repaint.ts --server-bin <troupe-server> --dist <dist-web>
 *
 * Writes `<client>-<n>-<step>.png` and `pair-*.png` under the root; exits 1 when Rune's frames
 * stall.
 */

import path from 'node:path'
import { parseArgs } from 'node:util'
import { type Browser, chromium } from 'playwright'
import { MATRIX_PROMPTS, SUBAGENTS } from '../agent/matrix-agent'
import { REFERENCE_ARGS } from '../drivers/chromium'
import { PARK_POINT } from '../drivers/driver'
import { runeWebArgs } from '../drivers/rune-web'
import { type Image, readPng } from '../png'
import { REPO_DIR } from '../server'
import { createWorld } from '../world'
import { type Client, inReact, inRune, type LaneOptions, shot, writePairs } from './kit'

const { values } = parseArgs({
  args: Bun.argv.slice(2),
  options: {
    port: { type: 'string', default: '8198' },
    root: { type: 'string', default: '/tmp/troupe-parity/subagents-repaint' },
    'server-bin': { type: 'string' },
    dist: { type: 'string', default: path.join(REPO_DIR, 'dist-web') },
    only: { type: 'string' }
  }
})
const options: LaneOptions = {
  root: path.resolve(values.root as string),
  phone: false,
  dist: path.resolve(values.dist as string),
  device: 'subagents-repaint'
}

/** How long `shot` waits before it captures (`kit.ts`), and how late a frame may finish: the
 * screenshot itself takes some 100 to 200 ms. */
const SETTLE_MS = 700
const LATE_MS = 500

interface Box {
  x: number
  y: number
  width: number
  height: number
}

/** Where the client places `text`: Rune's mirror element, React's DOM text. */
async function boxOf(client: Client, text: string): Promise<Box | null> {
  if (client.name === 'react')
    return client.page.getByText(text, { exact: true }).first().boundingBox()
  return client.page.evaluate((want) => {
    const root = document.querySelector('[data-rune-a11y]')
    let best: DOMRect | null = null
    for (const el of root?.querySelectorAll('*') ?? []) {
      if ((el.textContent ?? '').replace(/\s+/g, ' ').trim() !== want) continue
      const r = el.getBoundingClientRect()
      if (r.width > 0 && r.height > 0 && (!best || r.width * r.height < best.width * best.height))
        best = r
    }
    return best && { x: best.x, y: best.y, width: best.width, height: best.height }
  }, text)
}

/** How many pixels of `box` differ between two frames of one size. */
function changed(a: Image, b: Image, box: Box): number {
  let n = 0
  for (
    let y = Math.max(0, Math.floor(box.y));
    y < Math.min(a.height, Math.ceil(box.y + box.height));
    y++
  ) {
    for (
      let x = Math.max(0, Math.floor(box.x));
      x < Math.min(a.width, Math.ceil(box.x + box.width));
      x++
    ) {
      const i = (y * a.width + x) * 4
      if (
        a.data[i] !== b.data[i] ||
        a.data[i + 1] !== b.data[i + 1] ||
        a.data[i + 2] !== b.data[i + 2]
      )
        n++
    }
  }
  return n
}

/** Runs the steps; returns what failed (empty when the frames kept up). */
async function run(client: Client): Promise<string[]> {
  const failed: string[] = []
  const frame = async (name: string) => {
    await client.page.mouse.move(PARK_POINT.x, PARK_POINT.y)
    await shot(client, options.root, name)
    return readPng(path.join(options.root, `${client.name}-${name}.png`))
  }
  const title = SUBAGENTS[0].title
  await client.page.waitForTimeout(1500)
  if (!(await client.sees('What should we do in alpha?', 15_000))) failed.push('no start screen')
  const before = await frame('0-before')
  await client.send(MATRIX_PROMPTS.subagent)
  // The clock starts once the prompt is typed and Enter pressed: that is Send.
  const sent = Date.now()
  // Each frame lands at its deadline: `shot` settles for SETTLE_MS before it captures, and the
  // row wait never runs past the 5 s deadline, so a chat that paints late can't pass.
  const at = (ms: number) =>
    client.page.waitForTimeout(Math.max(0, sent + ms - SETTLE_MS - Date.now()))
  if (!(await client.sees(title, Math.max(0, sent + 5_000 - SETTLE_MS - Date.now()))))
    failed.push('no running row by 5 s')
  // The row's title painted where the client places it: the launcher shows nothing there.
  const painted = async (name: string, shown: Image) => {
    const box = await boxOf(client, title)
    if (!box) failed.push(`the ${name} frame has no running row to look at`)
    else if (changed(before, shown, box) < 20)
      failed.push(`the ${name} frame does not paint the running row`)
  }
  await at(5_000)
  const at5 = await frame('1-5s')
  console.log(
    `${client.name}: the 5 s frame was taken ${((Date.now() - sent) / 1000).toFixed(2)} s after Send`
  )
  if (Date.now() - sent > 5_000 + LATE_MS) failed.push('the 5 s frame was taken late')
  await painted('5 s', at5)
  await at(20_000)
  const at20 = await frame('2-20s')
  console.log(
    `${client.name}: the 20 s frame was taken ${((Date.now() - sent) / 1000).toFixed(2)} s after Send`
  )
  if (Date.now() - sent > 20_000 + LATE_MS) failed.push('the 20 s frame was taken late')
  await painted('20 s', at20)
  if (changed(at5, at20, { x: 0, y: 0, width: at5.width, height: at5.height }) === 0)
    failed.push('the 20 s frame is the 5 s frame')
  for (const f of failed) console.log(`${client.name}: ${f}`)
  return failed
}

const world = await createWorld({
  port: Number(values.port),
  root: options.root,
  binary: values['server-bin']
})
let browser: Browser | undefined
try {
  browser = await chromium.launch({ args: runeWebArgs(REFERENCE_ARGS) })
  const results: Array<[string, string[]]> = []
  if (values.only !== 'rune') results.push(['react', await inReact(browser, world, options, run)])
  if (values.only !== 'react') results.push(['rune', await inRune(browser, world, options, run)])
  let pass = true
  for (const [name, failed] of results) {
    // React is the reference: only Rune's stall fails the lane.
    if (name === 'rune') pass &&= failed.length === 0
    console.log(`${name}: ${failed.length === 0 ? 'PASS' : `FAIL ${JSON.stringify(failed)}`}`)
  }
  process.exitCode = pass ? 0 : 1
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
