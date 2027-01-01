/**
 * Proof for #2484 items 2: onboarding's "Check your agents" in React and Rune.
 *
 * The matrix's onboarding surface is blocked (its seeded world has projects, so
 * the gate never shows). This starts a fresh `troupe-server` with no projects,
 * opens the React web client it serves (the `dist-web` built into it) and the
 * Rune web build on it as fresh devices, and
 * grabs the agents step: as it opens, and after "Show all N agents".
 *
 *   bun run build:web, then build troupe-server (it embeds dist-web)
 *   bash <rune checkout>/scripts/web-build.sh troupe-web --out target/web-troupe --no-html
 *   bun tools/parity/surfaces/rune-2484-proof/capture.ts [outDir]
 */
import { mkdir } from 'node:fs/promises'
import path from 'node:path'
import { chromium, type Page } from 'playwright'
import { runeWebDist, serveRuneClient } from '../../drivers/rune-apps'
import { mirrorPoint, openRuneWeb } from '../../drivers/rune-web'
import { startTestServer } from '../../server'

const TOKEN = 'troupe-2484-proof'
const VIEWPORT = { width: 1280, height: 900 }
const out = path.resolve(process.argv[2] ?? path.join(import.meta.dir, 'frames'))

async function poll(check: () => Promise<boolean>, ms = 20_000): Promise<boolean> {
  const end = Date.now() + ms
  while (Date.now() < end) {
    if (await check()) return true
    await Bun.sleep(200)
  }
  return false
}

async function react(page: Page): Promise<void> {
  await page.getByText('Welcome to Troupe').waitFor({ timeout: 30_000 })
  await page.getByRole('button', { name: 'Get started' }).click()
  await page.getByText('Check your agents').waitFor()
  await page.getByText(/^Found \d+ ready on this computer$/).waitFor({ timeout: 30_000 })
  await Bun.sleep(1500)
  await page.screenshot({ path: path.join(out, 'react-agents.png') })
  const all = page.getByText(/^Show all \d+ agents$/)
  if (await all.count()) {
    await all.click()
    await Bun.sleep(500)
    await page.screenshot({ path: path.join(out, 'react-agents-all.png'), fullPage: true })
  }
}

async function runeClick(page: Page, words: string | RegExp): Promise<boolean> {
  const text =
    typeof words === 'string'
      ? words
      : await page.evaluate((src) => {
          const re = new RegExp(src)
          const root = document.querySelector('[data-rune-a11y]')
          for (const el of root?.querySelectorAll('*') ?? []) {
            const t = (el.textContent ?? '').replace(/\s+/g, ' ').trim()
            if (re.test(t)) return t
          }
          return null
        }, words.source)
  if (!text) return false
  const point = await mirrorPoint(page, text, true)
  if (!point) return false
  await page.mouse.click(point.x, point.y)
  return true
}

async function rune(page: Page): Promise<void> {
  // Rune's welcome screen asks for Crew or Code first; the agents step is Code's.
  if (!(await runeClick(page, 'Code'))) throw new Error('Rune: no Code card')
  if (!(await runeClick(page, 'Continue with Code'))) throw new Error('Rune: no Continue')
  const found = await poll(async () => (await mirrorPoint(page, 'Found', false)) !== null, 30_000)
  if (!found) throw new Error('Rune: the agents step never listed the catalog')
  await Bun.sleep(1500)
  await page.screenshot({ path: path.join(out, 'rune-agents.png') })
  if (await runeClick(page, /^Show all \d+ agents$/)) {
    await Bun.sleep(800)
    await page.screenshot({ path: path.join(out, 'rune-agents-all.png') })
  }
}

await mkdir(out, { recursive: true })
const server = await startTestServer({
  port: 48_484,
  token: TOKEN,
  stateDir: '/tmp/troupe-2484-proof/server'
})
const browser = await chromium.launch()
try {
  const context = await browser.newContext({
    viewport: VIEWPORT,
    colorScheme: 'dark',
    reducedMotion: 'reduce'
  })
  await context.addInitScript((token) => {
    localStorage.setItem('termul.webAuthToken', token)
    localStorage.setItem('termul.deviceId', 'proof-react')
    localStorage.setItem('termul.renameNotice', 'dismissed')
  }, TOKEN)
  const page = await context.newPage()
  await page.goto(`${server.baseUrl}/`)
  await react(page)
  await context.close()

  const served = await serveRuneClient(runeWebDist('troupe'), server.baseUrl)
  const session = await openRuneWeb({
    browser,
    url: `${served.url}/`,
    ready: 'How do you want to use Troupe?',
    viewport: VIEWPORT,
    storage: { 'termul.webAuthToken': TOKEN, 'termul.deviceId': 'proof-rune' }
  })
  try {
    await rune(session.page)
  } finally {
    await session.close()
    await served.close()
  }
  console.error(`[2484-proof] frames in ${out}`)
} finally {
  await browser.close()
  await server.stop()
}
