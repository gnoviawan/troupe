/**
 * The #2523 lane: the Rune web client keeps painting while a chat's subagents run. It sends
 * `matrix subagent` (two subagents that run for a minute) and takes a frame 5 s and 20 s after
 * Send. Both must show the chat, not the launcher the frame before Send showed, and they must
 * differ (the rows' elapsed time moves on). React runs the same steps for the pair images.
 *
 *   bun tools/parity/lanes/subagents-repaint.ts --server-bin <troupe-server> --dist <dist-web>
 *
 * Writes `<client>-<n>-<step>.png` and `pair-*.png` under the root; exits 1 when Rune's frames
 * stall.
 */

import { readFileSync } from 'node:fs'
import path from 'node:path'
import { parseArgs } from 'node:util'
import { type Browser, chromium } from 'playwright'
import { MATRIX_PROMPTS, SUBAGENTS } from '../agent/matrix-agent'
import { REFERENCE_ARGS } from '../drivers/chromium'
import { PARK_POINT } from '../drivers/driver'
import { runeWebArgs } from '../drivers/rune-web'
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

/** Runs the steps; returns what failed (empty when the frames kept up). */
async function run(client: Client): Promise<string[]> {
  const failed: string[] = []
  const frame = async (name: string) => {
    await client.page.mouse.move(PARK_POINT.x, PARK_POINT.y)
    await shot(client, options.root, name)
    return readFileSync(path.join(options.root, `${client.name}-${name}.png`))
  }
  await client.page.waitForTimeout(1500)
  if (!(await client.sees('What should we do in alpha?', 15_000))) failed.push('no start screen')
  const before = await frame('0-before')
  const sent = Date.now()
  await client.send(MATRIX_PROMPTS.subagent)
  if (!(await client.sees(SUBAGENTS[0].title, 10_000))) failed.push('no running row')
  await client.page.waitForTimeout(Math.max(0, sent + 5_000 - Date.now()))
  const at5 = await frame('1-5s')
  await client.page.waitForTimeout(Math.max(0, sent + 20_000 - Date.now()))
  const at20 = await frame('2-20s')
  if (at5.equals(before)) failed.push('the 5 s frame is the frame before Send')
  if (at20.equals(at5)) failed.push('the 20 s frame is the 5 s frame')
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
