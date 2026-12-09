/**
 * The #2422.12 / #2417 lane: the start screen, then a chat whose turn runs two subagents
 * (`matrix subagent`): the ended group opened to its rows, the panel of the first subagent and
 * the panel of the second. Both clients run against one seeded world.
 *
 * The rows are captured after the scripted run ends: while subagents run, the Rune web client's
 * CPU canvas does not repaint and its accessibility mirror lags (a separate bug), so Rune's
 * checks can miss what its frames show. Read the `pair-*.png` frames, not only the verdict.
 *
 *   bun tools/parity/lanes/subagents.ts --port 8199 --root /tmp/troupe-parity/subagents \
 *     --server-bin <troupe-server> --dist <dist-web>
 *
 * Writes `<client>-<step>.png` and `pair-<step>.png` under the root; exits 1 when a client
 * misses a step.
 */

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
    port: { type: 'string', default: '8199' },
    root: { type: 'string', default: '/tmp/troupe-parity/subagents' },
    'server-bin': { type: 'string' },
    dist: { type: 'string', default: path.join(REPO_DIR, 'dist-web') },
    only: { type: 'string' }
  }
})
const options: LaneOptions = {
  root: path.resolve(values.root as string),
  phone: false,
  dist: path.resolve(values.dist as string),
  device: 'subagents'
}
const STEPS = ['start', 'rows', 'panel', 'second']

/** Runs the steps; returns the ones whose marker showed. */
async function run(client: Client): Promise<string[]> {
  const seen: string[] = []
  const step = async (name: string, ok: boolean, why: string) => {
    if (ok) seen.push(name)
    else console.log(`${client.name}: ${name}: ${why}`)
    // No hover look from the last click in the frame (either click path).
    await client.page.mouse.move(PARK_POINT.x, PARK_POINT.y)
    await shot(client, options.root, `${STEPS.indexOf(name) + 1}-${name}`)
  }
  const tryClick = async (text: string, exact = true) => {
    try {
      await client.click(text, exact)
      return true
    } catch (error) {
      console.log(`${client.name}: could not press "${text}": ${error}`)
      return false
    }
  }
  await client.page.waitForTimeout(1500)
  // The start screen: it asks about the project over a centred composer.
  await step('start', await client.sees('What should we do in alpha?', 15_000), 'no start screen')

  await client.send(MATRIX_PROMPTS.subagent)
  // The scripted subagents run for a minute, then both end. The rows are captured once they
  // are done: while subagents run, the Rune web client's CPU canvas does not repaint
  // (filed separately), so a frame of the running state would show the launcher.
  await client.page.waitForTimeout(70_000)
  const done = await client.sees('2 subagents', 10_000)
  // The ended group folds to "2 subagents · 2 done": open it to list the rows. Rune's mirror
  // can lag its canvas after the run (see the repaint note above): press where it paints.
  if (!(await tryClick('2 subagents')) && client.name === 'rune')
    await client.page.mouse.click(485, 216)
  await client.page.waitForTimeout(600)
  await step(
    'rows',
    done && (await client.sees(SUBAGENTS[0].title, 5_000)),
    'the subagents never ended'
  )

  const opened = (await tryClick(SUBAGENTS[0].title)) && (await client.sees('Back to chat', 10_000))
  await client.page.waitForTimeout(600)
  await step('panel', opened, 'the panel never opened')

  // The second subagent's row opens its own panel, "2 of 2".
  await tryClick(SUBAGENTS[1].title)
  await client.page.waitForTimeout(800)
  await step('second', await client.sees('2 of 2', 10_000), 'the second panel never opened')
  return seen
}

const world = await createWorld({
  port: Number(values.port),
  root: options.root,
  binary: values['server-bin']
})
let browser: Browser | undefined
// Frames from an earlier run (a rerun with --only) are never paired with this run's.
const started = Date.now()
try {
  browser = await chromium.launch({ args: runeWebArgs(REFERENCE_ARGS) })
  const results: Array<[string, string[]]> = []
  if (values.only !== 'rune') results.push(['react', await inReact(browser, world, options, run)])
  if (values.only !== 'react') results.push(['rune', await inRune(browser, world, options, run)])
  let pass = true
  for (const [name, seen] of results) {
    const ok = STEPS.every((s) => seen.includes(s))
    pass &&= ok
    console.log(`${name}: ${ok ? 'PASS' : 'FAIL'} ${JSON.stringify(seen)}`)
  }
  process.exitCode = pass ? 0 : 1
} finally {
  try {
    writePairs(options.root, started)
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
