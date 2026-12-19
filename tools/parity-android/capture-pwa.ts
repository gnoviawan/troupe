/**
 * Captures the PWA's phone screens from `fixture.json` at 412x915.
 *
 *   bun tools/parity-android/capture-pwa.ts --dist dist-web --out /tmp/parity/pwa [--only chat]
 *
 * The page is served from `--dist` by route interception and every HTTP and
 * `/ws` call goes to the stub host (`stub-host.ts`), so no troupe-server runs.
 * Service workers are blocked (their fetches skip routing) and the
 * local-network checks are off, as in `tests/e2e`. Each screen writes
 * `<name>.png` (device scale 3, the Android capture's xxhdpi) and
 * `<name>.bounds.json` (tag boxes in CSS px, which equal dp).
 */

import { existsSync, mkdirSync, statSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'
import { type Browser, chromium, type Page } from 'playwright'
import type { Box } from './compare'
import { type Fixture, loadFixture } from './fixture'
import { SCREENS, type Screen, TAGS } from './screens'
import { installStubHost, type Store } from './stub-host'

const ORIGIN = 'http://127.0.0.1:4599'
const DEVICE_ID = 'parity-device'
export const SCALE = 3

function seedStore(fixture: Fixture, screen: Screen): Store {
  const lww = (data: unknown) => ({ value: { _version: 1, data }, revision: 1 })
  const store: Store = new Map()
  store.set('shared/lww/settings/app', lww({ appearanceMode: screen.theme }))
  store.set(
    'shared/lww/acp/agents',
    lww(
      fixture.agents
        .filter((agent) => agent.command)
        .map((agent) => ({
          id: agent.configId,
          name: agent.name,
          command: agent.command,
          args: []
        }))
    )
  )
  store.set(`device/${DEVICE_ID}/active-project`, lww(fixture.activeProjectId))
  return store
}

/** `SavedHost` records (`lib/saved-hosts.ts`) for every fixture host but the page's own. */
function savedHosts(fixture: Fixture) {
  return fixture.hosts
    .filter((host) => host.id !== fixture.activeHostId)
    .map((host) => {
      const seen = fixture.now - host.lastSeenAgoMs
      const url =
        host.route === 'relay' ? 'https://connect.usetroupe.dev' : `https://${host.id}.example.com`
      return {
        id: host.id,
        displayName: host.name,
        publicSpki: `spki-${host.id}`,
        routes: [{ kind: host.route, url, source: 'manual', firstSeenAt: seen, lastSeenAt: seen }],
        archived: false
      }
    })
}

async function settle(page: Page): Promise<void> {
  await page.evaluate(() => document.fonts.ready)
  await page.waitForTimeout(1_500)
}

/** Drives the page from the launcher to the screen's state. */
async function reach(page: Page, screen: Screen): Promise<void> {
  const header = page.locator('header').first()
  await header.waitFor({ timeout: 30_000 })
  switch (screen.name) {
    case 'composer':
      return
    case 'picker':
      await page.locator('[data-testid="agent-model-selector-trigger"]').click()
      return
    case 'shell':
      await page
        .getByRole('button', { name: /navigation|menu/i })
        .first()
        .click()
      return
    case 'hosts':
      await page
        .getByRole('button', { name: /navigation|menu/i })
        .first()
        .click()
      await page
        .getByRole('button', { name: /computer|host/i })
        .first()
        .click()
      return
    case 'chat':
    case 'chat-light':
      await page.evaluate(() => {
        window.location.hash = '#/c/c1'
      })
      await page
        .getByText('fixed 500 ms sleep', { exact: false })
        .first()
        .waitFor({ timeout: 20_000 })
      return
    case 'work':
      await page.evaluate(() => {
        window.location.hash = '#/c/c2'
      })
      await page
        .getByText('six settings tests pass', { exact: false })
        .first()
        .waitFor({ timeout: 20_000 })
      return
  }
}

async function bounds(page: Page): Promise<Box[]> {
  return page.evaluate((tags) => {
    const boxes: Box[] = []
    const onTop = (el: Element, rect: DOMRect) => {
      const x = Math.min(Math.max(rect.x + rect.width / 2, 0), window.innerWidth - 1)
      const y = Math.min(Math.max(rect.y + rect.height / 2, 0), window.innerHeight - 1)
      const hit = document.elementFromPoint(x, y)
      return hit !== null && (el === hit || el.contains(hit) || hit.contains(el))
    }
    for (const [tag, spec] of Object.entries(tags)) {
      const css = typeof spec === 'string' ? spec : spec.css
      const text = typeof spec === 'string' ? null : spec.text
      let index = 0
      for (const el of Array.from(document.querySelectorAll(css))) {
        if (text !== null && !el.textContent?.trim().startsWith(text)) continue
        const rect = el.getBoundingClientRect()
        if (rect.width === 0 || rect.height === 0 || !onTop(el, rect)) continue
        boxes.push({
          tag,
          index: index++,
          x: rect.x,
          y: rect.y,
          width: rect.width,
          height: rect.height
        })
      }
    }
    return boxes
  }, TAGS)
}

export async function captureScreen(
  browser: Browser,
  fixture: Fixture,
  dist: string,
  screen: Screen,
  out: string
): Promise<{ unknown: string[] }> {
  const context = await browser.newContext({
    viewport: fixture.viewport,
    deviceScaleFactor: SCALE,
    isMobile: true,
    hasTouch: true,
    colorScheme: screen.theme,
    reducedMotion: 'reduce',
    serviceWorkers: 'block',
    timezoneId: 'UTC',
    locale: 'en-US'
  })
  await context.addInitScript(
    ({ deviceId, now, savedHosts }) => {
      localStorage.setItem('termul.deviceId', deviceId)
      localStorage.setItem('termul.renameNotice', 'dismissed')
      const RealDate = Date
      const offset = now - RealDate.now()
      // A fixed clock, so relative times ("1m", "1h") read the same on every run.
      class FixedDate extends RealDate {
        constructor(...args: unknown[]) {
          super(...((args.length ? args : [RealDate.now() + offset]) as [number]))
        }
        static now() {
          return RealDate.now() + offset
        }
      }
      // biome-ignore lint/suspicious/noGlobalAssign: the page clock is pinned to the fixture's
      Date = FixedDate as DateConstructor
      // The other saved computers, in the client's saved-hosts database (`lib/remote-db.ts`).
      const open = indexedDB.open('troupe-remote-v1', 3)
      open.onupgradeneeded = () => {
        open.result.createObjectStore('hosts', { keyPath: 'id' })
        open.result.createObjectStore('keys')
        open.result.createObjectStore('chats', { keyPath: ['hostId', 'chatId'] })
      }
      open.onsuccess = () => {
        const tx = open.result.transaction('hosts', 'readwrite')
        for (const host of savedHosts) tx.objectStore('hosts').put(host)
        tx.oncomplete = () => open.result.close()
      }
    },
    { deviceId: DEVICE_ID, now: fixture.now, savedHosts: savedHosts(fixture) }
  )
  const log = await installStubHost(
    context,
    fixture,
    ORIGIN,
    async (route, pathname) => {
      const file = join(dist, pathname === '/' ? 'index.html' : pathname)
      if (existsSync(file) && statSync(file).isFile()) {
        await route.fulfill({ path: file })
        return true
      }
      return false
    },
    seedStore(fixture, screen)
  )
  const page = await context.newPage()
  if (process.env.PARITY_DEBUG) {
    page.on('pageerror', (error) => console.error(`[page] ${error.stack ?? error.message}`))
    page.on('console', (message) => {
      if (message.type() === 'error') console.error(`[console] ${message.text().slice(0, 600)}`)
    })
  }
  try {
    await page.goto(`${ORIGIN}/`)
    await reach(page, screen)
    if (process.env.PARITY_DEBUG) {
      const saved = await page.evaluate(
        () =>
          new Promise((resolve) => {
            const open = indexedDB.open('troupe-remote-v1')
            open.onsuccess = () => {
              const all = open.result.transaction('hosts').objectStore('hosts').getAll()
              all.onsuccess = () => resolve(all.result)
            }
          })
      )
      console.error(`[capture] saved hosts ${JSON.stringify(saved)}`)
      const dom = await page.evaluate(() =>
        Array.from(
          document.querySelectorAll(
            '[data-testid], [aria-label], input, textarea, header, nav, footer, [contenteditable], [role=textbox]'
          )
        )
          .map((el) => {
            const r = el.getBoundingClientRect()
            return `${el.tagName.toLowerCase()} testid=${el.getAttribute('data-testid')} label=${el.getAttribute('aria-label')} ph=${el.getAttribute('placeholder')} ce=${el.getAttribute('contenteditable')} role=${el.getAttribute('role')} cls=${String(el.className).slice(0, 60)} [${Math.round(r.x)},${Math.round(r.y)} ${Math.round(r.width)}x${Math.round(r.height)}]`
          })
          .join('\n')
      )
      writeFileSync(join(out, `${screen.name}.dom.txt`), dom)
    }
    await settle(page)
    await page.screenshot({ path: join(out, `${screen.name}.png`) })
    writeFileSync(
      join(out, `${screen.name}.bounds.json`),
      `${JSON.stringify({ screen: screen.name, side: 'pwa', boxes: await bounds(page) }, null, 2)}\n`
    )
  } catch (error) {
    await page.screenshot({ path: join(out, `${screen.name}.failed.png`) }).catch(() => {})
    throw error
  } finally {
    await context.close()
  }
  return { unknown: [...log.unknownWs, ...log.unknownHttp] }
}

if (import.meta.main) {
  const { values } = parseArgs({
    options: {
      dist: { type: 'string', default: 'dist-web' },
      out: { type: 'string', default: '/tmp/parity-android/pwa' },
      only: { type: 'string', multiple: true }
    }
  })
  const dist = resolve(values.dist as string)
  const out = resolve(values.out as string)
  mkdirSync(out, { recursive: true })
  const fixture = loadFixture()
  const only = values.only as string[] | undefined
  const screens = SCREENS.filter((screen) => !only?.length || only.includes(screen.name))
  const browser = await chromium.launch({
    args: ['--disable-features=LocalNetworkAccessChecks,PrivateNetworkAccessChecks']
  })
  let failed = 0
  for (const screen of screens) {
    const started = Date.now()
    try {
      const { unknown } = await captureScreen(browser, fixture, dist, screen, out)
      console.log(`captured ${screen.name} in ${Date.now() - started} ms`)
      if (unknown.length) console.log(`  not in the stub: ${unknown.join(', ')}`)
    } catch (error) {
      failed++
      console.error(`FAILED ${screen.name}: ${error instanceof Error ? error.message : error}`)
    }
  }
  await browser.close()
  process.exit(failed ? 1 : 0)
}
