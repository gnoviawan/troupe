/**
 * The #2483 git lane (items 2–4): in alpha's Changes panel, Shift-click selects README.md and
 * notes.txt and the header counts them, and one row's Stage changes stages both; then in the
 * History tab the arrows move the selection, a parent hash selects that parent, and Copy hash
 * toasts the short hash. Each client starts from the seeded working tree, and the lane fails
 * unless both clients pass every step and leave the repository in the same state.
 *
 *   bun tools/parity/lanes/git-select.ts --port 8196 --root /tmp/rune-2483/lane \
 *     --server-bin <troupe-server> --dist <dist-web>
 *
 * Writes `<client>-<step>.png` and `pair-<step>.png` under the root.
 */

import path from 'node:path'
import { parseArgs } from 'node:util'
import { type Browser, chromium } from 'playwright'
import { REFERENCE_ARGS } from '../drivers/chromium'
import { mirrorPoint, runeWebArgs } from '../drivers/rune-web'
import { REPO_DIR } from '../server'
import { createWorld, resetAlpha, type World } from '../world'
import { type Client, inReact, inRune, type LaneOptions, shot, until, writePairs } from './kit'

const { values } = parseArgs({
  args: Bun.argv.slice(2),
  options: {
    port: { type: 'string', default: '8196' },
    root: { type: 'string', default: '/tmp/troupe-parity/git-select' },
    'server-bin': { type: 'string' },
    dist: { type: 'string', default: path.join(REPO_DIR, 'dist-web') },
    only: { type: 'string' }
  }
})
const options: LaneOptions = {
  root: path.resolve(values.root as string),
  phone: false,
  dist: path.resolve(values.dist as string),
  device: 'git-select'
}
/** The side panel's change list and the History tab's commit table, at 1280x800. */
const CHANGES = { x: 897, y: 240, width: 340, height: 440 }
const COMMITS = { x: 248, y: 90, width: 650, height: 300 }
const STEPS = ['changes', 'selected', 'staged-both', 'history', 'arrows', 'parent', 'copied']

function repo(world: World, ...args: string[]): string {
  const proc = Bun.spawnSync(['git', ...args], { cwd: world.dirs.alpha, stdout: 'pipe' })
  return proc.stdout.toString().trim()
}

/**
 * Clicks the list row (`role=option`) named `name`, holding `modifier` when given. React's
 * row names carry the whole row's text, so they match by substring; in Rune the name is
 * matched inside `within`, the list's region, since the same words show elsewhere (the diff
 * tab's title, the detail pane, the panel's History section). Both press 60 points into the
 * row: at the History tab's width the detail pane floats over the table's right side.
 */
async function option(
  client: Client,
  name: string,
  within: { x: number; y: number; width: number; height: number },
  modifier?: 'Shift'
): Promise<void> {
  const { page } = client
  if (modifier) await page.keyboard.down(modifier)
  try {
    if (client.name === 'react') {
      await page
        .getByRole('option', { name: new RegExp(name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')) })
        .first()
        .click({ timeout: 20_000, position: { x: 60, y: 10 } })
      return
    }
    let point: { x: number; y: number } | null = null
    await until(async () => {
      point = await mirrorPoint(page, name, false, within)
      return point !== null
    }, 20_000)
    if (!point) throw new Error(`no Rune row named "${name}"`)
    const { y } = point as { x: number; y: number }
    await page.mouse.click(within.x + 60, y)
  } finally {
    if (modifier) await page.keyboard.up(modifier)
  }
}

async function run(client: Client, world: World): Promise<{ seen: string[]; state: string }> {
  const seen: string[] = []
  const step = async (name: string, check: () => Promise<boolean>) => {
    const ok = await check().catch(() => false)
    if (ok) seen.push(name)
    else console.log(`${client.name}: ${name} failed its check`)
    await shot(client, options.root, `${STEPS.indexOf(name) + 1}-${name}`)
  }
  const act = async (what: string, fn: () => Promise<void>) => {
    try {
      await fn()
    } catch (error) {
      console.log(`${client.name}: ${what} failed: ${error}`)
    }
  }
  const settle = (ms = 1500) => client.page.waitForTimeout(ms)
  await client.sees('What should we do in alpha?', 30_000)
  await act('open Changes', () => client.click('Changes'))
  await step('changes', () => client.sees('README.md', 20_000))
  await act('click README.md', () => option(client, 'README.md', CHANGES))
  await settle(800)
  await act('shift-click notes.txt', () => option(client, 'notes.txt', CHANGES, 'Shift'))
  await settle(800)
  await step('selected', () => client.sees('2 selected', 10_000))
  await act('stage the selection', () => client.click('Stage changes'))
  await settle(2500)
  await step('staged-both', async () => {
    const staged = repo(world, 'diff', '--cached', '--name-only')
    return staged.includes('README.md') && staged.includes('notes.txt')
  })
  await act('view all', () =>
    client.click(client.name === 'react' ? 'View all' : 'Open History in the main panel')
  )
  await step('history', () => client.sees('initial commit', 20_000))
  // Focus the list on the newest commit, then walk down two rows and back up one.
  await act('focus the list', () => option(client, 'link the guide', COMMITS))
  await settle(800)
  await act('arrows', async () => {
    await client.page.keyboard.press('ArrowDown')
    await settle(500)
    await client.page.keyboard.press('ArrowDown')
    await settle(500)
    await client.page.keyboard.press('ArrowUp')
  })
  await settle()
  // `add utils` (feature/login) is selected: the detail's Hash row shows its full hash.
  const utils = repo(world, 'rev-parse', 'feature/login')
  const initial = repo(world, 'rev-parse', 'feature/login^')
  await step('arrows', () => client.sees(utils, 10_000))
  // The parent link, by its name: the table's Hash cell shows the same short hash.
  await act('pick the parent', async () => {
    if (client.name === 'react')
      await client.page.getByTitle(`Select ${initial}`).first().click({ timeout: 20_000 })
    else await client.click(`Select ${initial}`)
  })
  await settle()
  await step('parent', () => client.sees(initial, 10_000))
  await act('copy hash', () => client.click('Copy hash'))
  await step('copied', () => client.sees(`Copied ${initial.slice(0, 7)}`, 10_000))
  return { seen, state: repo(world, 'status', '--porcelain=v1', '-b') }
}

// An unknown client would skip both runs and pass with nothing checked.
if (values.only !== undefined && values.only !== 'react' && values.only !== 'rune') {
  console.error(`--only takes react or rune, not "${values.only}"`)
  process.exit(2)
}

const world = await createWorld({
  port: Number(values.port),
  root: options.root,
  binary: values['server-bin']
})
let browser: Browser | undefined
try {
  browser = await chromium.launch({ args: runeWebArgs(REFERENCE_ARGS) })
  const results: Array<[string, { seen: string[]; state: string }]> = []
  for (const name of ['react', 'rune'] as const) {
    if (values.only && values.only !== name) continue
    await resetAlpha(world)
    const runner = name === 'react' ? inReact : inRune
    results.push([name, await runner(browser, world, options, (client) => run(client, world))])
  }
  let pass = true
  for (const [name, { seen, state }] of results) {
    const ok = STEPS.every((s) => seen.includes(s))
    pass &&= ok
    console.log(`${name}: ${ok ? 'PASS' : 'FAIL'} ${JSON.stringify(seen)}`)
    console.log(`${name} repository:\n${state}`)
  }
  if (results.length === 2) {
    const same = results[0][1].state === results[1][1].state
    pass &&= same
    console.log(
      same
        ? 'PASS: both clients left the same repository state'
        : 'FAIL: the repository states differ'
    )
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
