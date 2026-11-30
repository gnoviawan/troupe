import { randomUUID } from 'node:crypto'
import { mkdir, writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { type APIRequestContext, expect, type Locator, type Page, test } from 'playwright/test'
import { E2E_BASE_URL, E2E_TOKEN } from './helpers'

/**
 * Mobile web viewport cutoff regression suite.
 *
 * Models Chrome Android's dynamic toolbar / `viewport-fit=cover` mismatch:
 * `html`/`body` have `height: 100%; overflow: hidden`, so when the visible
 * viewport (`100dvh` / `window.innerHeight` / `position: fixed`) is taller
 * than the ICB (`html`), an in-flow `h-dvh` root overflows `body` and gets
 * clipped at the bottom (cutting off the chat composer and scrolling hidden
 * ancestors on focus). Pinning the full-viewport roots with `fixed inset-0`
 * keeps every screen flush with the visible viewport without clipping or
 * leaving an empty bottom band when the toolbar collapses.
 */

const VIEWPORT_WIDTH = 412
const VIEWPORT_HEIGHT = 915
const TOOLBAR_DELTA_PX = 56
const SCREENSHOT_DIR = process.env.E2E_SCREENSHOT_DIR
const SCREENSHOT_TAG = process.env.E2E_SCREENSHOT_TAG ?? 'run'

test.use({
  viewport: { width: VIEWPORT_WIDTH, height: VIEWPORT_HEIGHT },
  isMobile: true,
  hasTouch: true,
  deviceScaleFactor: 2.625,
  userAgent:
    'Mozilla/5.0 (Linux; Android 14; Pixel 7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Mobile Safari/537.36'
})

test.setTimeout(120_000)

const createdProjectIds: string[] = []

test.afterEach(async ({ request }) => {
  for (const id of createdProjectIds.splice(0)) {
    await request
      .delete(`${E2E_BASE_URL}/projects/${id}`, {
        headers: { Authorization: `Bearer ${E2E_TOKEN}` }
      })
      .catch(() => {})
  }
})

/**
 * Emulate Chrome Android's dynamic toolbar mismatch where the ICB (`html`/`body`
 * `height: 100%`) is `deltaPx` shorter than the visible viewport.
 */
async function simulateToolbarMismatch(page: Page, deltaPx = TOOLBAR_DELTA_PX): Promise<void> {
  await page.addInitScript((delta) => {
    const inject = () => {
      const style = document.createElement('style')
      style.setAttribute('data-e2e-toolbar-sim', 'true')
      style.textContent = `html { height: calc(100% - ${delta}px) !important; }`
      document.head.appendChild(style)
    }
    if (document.head) inject()
    else document.addEventListener('DOMContentLoaded', inject)
  }, deltaPx)
}

/**
 * Emulate an iOS-style on-screen keyboard where `visualViewport.height` shrinks
 * while the layout viewport (`window.innerHeight`) stays unchanged.
 */
async function setIosKeyboardHeight(page: Page, height: number): Promise<void> {
  await page.evaluate((px) => {
    const vv = window.visualViewport
    const w = window as unknown as { __e2eIosKbPatched?: boolean; __e2eIosKbPx?: number }
    if (vv && !w.__e2eIosKbPatched) {
      Object.defineProperty(vv, 'height', {
        configurable: true,
        get: () => window.innerHeight - (w.__e2eIosKbPx ?? 0)
      })
      w.__e2eIosKbPatched = true
    }
    w.__e2eIosKbPx = px
    window.visualViewport?.dispatchEvent(new Event('resize'))
  }, height)
}

async function maybeScreenshot(page: Page, name: string): Promise<void> {
  if (!SCREENSHOT_DIR) return
  await mkdir(SCREENSHOT_DIR, { recursive: true })
  await page.screenshot({ path: join(SCREENSHOT_DIR, `${SCREENSHOT_TAG}-${name}.png`) })
}

interface ViewportMeasurement {
  targetTop: number
  targetBottom: number
  rootTop: number | null
  rootBottom: number | null
  /** Tightest ancestor bottom clipping `target` (includes inner scroll/clip boxes). */
  targetClipBottom: number
  /** Tightest ancestor bottom clipping `screenRoot` (catches `body` clipping an in-flow `h-dvh` root). */
  rootClipBottom: number
  innerHeight: number
  vvHeight: number
  htmlHeight: number
  hiddenScroll: string[]
}

async function measureViewportFit(target: Locator): Promise<ViewportMeasurement> {
  return target.evaluate((el) => {
    const targetRect = el.getBoundingClientRect()

    // Find the outermost laid-out screen root inside #root (skipping display: contents wrappers).
    const appRoot = document.getElementById('root')
    let screenRoot: HTMLElement | null = null
    for (
      let cur: HTMLElement | null = el as HTMLElement;
      cur && cur !== appRoot && cur !== document.body;
      cur = cur.parentElement
    ) {
      if (getComputedStyle(cur).display !== 'contents') {
        screenRoot = cur
      }
    }
    const rootRect = screenRoot?.getBoundingClientRect() ?? null

    // Walk clipping ancestors starting from `start.parentElement`. Stop AFTER a
    // `position: fixed` ancestor because `body` / `#root` `overflow: hidden`
    // cannot clip a fixed-positioned element.
    const computeClipBottom = (start: Element | null, checkSelfFixed = false): number => {
      let clip = window.innerHeight
      if (!start) return clip
      if (checkSelfFixed && getComputedStyle(start).position === 'fixed') {
        return clip
      }
      for (let ancestor = start.parentElement; ancestor; ancestor = ancestor.parentElement) {
        const style = getComputedStyle(ancestor)
        if (style.overflowY !== 'visible' && ancestor !== document.documentElement) {
          clip = Math.min(clip, ancestor.getBoundingClientRect().bottom)
        }
        if (style.position === 'fixed') break
      }
      return clip
    }

    const targetClipBottom = computeClipBottom(el)
    const rootClipBottom = computeClipBottom(screenRoot, true)

    const hiddenScroll = [
      document.documentElement,
      document.body,
      ...Array.from(document.querySelectorAll('*'))
    ]
      .filter((node) => {
        const htmlEl = node as HTMLElement
        return htmlEl.scrollTop > 0 && getComputedStyle(htmlEl).overflowY === 'hidden'
      })
      .map((node) => `${node.tagName.toLowerCase()}:${Math.round((node as HTMLElement).scrollTop)}`)

    return {
      targetTop: Math.round(targetRect.top),
      targetBottom: Math.round(targetRect.bottom),
      rootTop: rootRect ? Math.round(rootRect.top) : null,
      rootBottom: rootRect ? Math.round(rootRect.bottom) : null,
      targetClipBottom: Math.round(targetClipBottom),
      rootClipBottom: Math.round(rootClipBottom),
      innerHeight: window.innerHeight,
      vvHeight: Math.round(window.visualViewport?.height ?? window.innerHeight),
      htmlHeight: Math.round(document.documentElement.getBoundingClientRect().height),
      hiddenScroll
    }
  })
}

function expectFitsViewport(m: ViewportMeasurement, label: string): void {
  expect(m.targetTop, `${label}: target top >= 0`).toBeGreaterThanOrEqual(0)
  // Screen root must not be clipped by body/html shorter than the visible viewport.
  expect(
    m.rootClipBottom,
    `${label}: screen root clipping ancestor (${m.rootClipBottom}) should not cut shorter than visible viewport (${m.innerHeight})`
  ).toBeGreaterThanOrEqual(m.innerHeight - 1)
  // Target fits inside the visible viewport, visual viewport, and every clipping ancestor.
  const effectiveBottom = Math.min(m.innerHeight, m.targetClipBottom, m.vvHeight)
  expect(
    m.targetBottom,
    `${label}: target bottom (${m.targetBottom}) <= effective viewport bottom (${effectiveBottom})`
  ).toBeLessThanOrEqual(effectiveBottom + 1)
  // Screen root fills the visible viewport (catches h-full leaving a dead bottom band when toolbar hides).
  expect(
    m.rootBottom,
    `${label}: screen root bottom (${m.rootBottom}) should reach visible viewport bottom (${m.innerHeight})`
  ).toBeGreaterThanOrEqual(m.innerHeight - 1)
  expect(
    m.rootBottom,
    `${label}: screen root bottom (${m.rootBottom}) should not overflow visible viewport (${m.innerHeight})`
  ).toBeLessThanOrEqual(m.innerHeight + 1)
  expect(
    m.hiddenScroll,
    `${label}: no overflow:hidden ancestor should hold a scroll offset`
  ).toEqual([])
}

async function createProject(api: APIRequestContext, slug: string): Promise<string> {
  const root = process.env.E2E_WORKSPACE_ROOT
  if (!root) throw new Error('E2E_WORKSPACE_ROOT unset — run under tests/e2e global-setup')
  const unique = `vp-${slug}-${randomUUID().slice(0, 6)}`
  const path = join(root, unique)
  await mkdir(path, { recursive: true })
  await writeFile(join(path, 'README.md'), '# viewport test\n')
  const id = `e2e-${unique}`
  const res = await api.post(`${E2E_BASE_URL}/projects`, {
    headers: { Authorization: `Bearer ${E2E_TOKEN}`, 'content-type': 'application/json' },
    data: { id, name: unique, path, color: 'blue' }
  })
  if (!res.ok()) throw new Error(`project registration failed: ${res.status()}`)
  createdProjectIds.push(id)
  return unique
}

async function openProjectInMobileShell(
  page: Page,
  api: APIRequestContext,
  slug: string
): Promise<void> {
  const projectName = await createProject(api, slug)
  await page.goto(`${E2E_BASE_URL}/#token=${E2E_TOKEN}`)
  await page.waitForFunction(
    (token) => localStorage.getItem('termul.webAuthToken') === token,
    E2E_TOKEN
  )
  await page.goto(`${E2E_BASE_URL}/#/`)
  await page.getByRole('button', { name: 'Switch project' }).tap()
  await page.getByRole('button', { name: projectName, exact: true }).tap()
  await expect(
    page.getByRole('button', { name: new RegExp(`^${projectName}.*switch project$`) })
  ).toBeVisible()
}

// ---------------------------------------------------------------------------
// 1. MobileWorkspaceShell (plain + simulated Chrome Android toolbar mismatch)
// ---------------------------------------------------------------------------

for (const scenario of ['plain', 'toolbar'] as const) {
  test(`mobile workspace shell fits visible viewport in ${scenario} mode (launcher, chat, keyboard)`, async ({
    page,
    request
  }) => {
    if (scenario === 'toolbar') {
      await simulateToolbarMismatch(page)
    }

    await openProjectInMobileShell(page, request, scenario)

    const launcher = page.locator('[data-composer-editor="true"][aria-label="Agent prompt"]')
    await expect(launcher).toHaveCount(1)
    await expect(launcher).toBeVisible()

    const launcherMetrics = await measureViewportFit(launcher)
    await maybeScreenshot(page, `shell-${scenario}-launcher`)

    // Launch a quick turn to enter the chat view before asserting so both views
    // are measured (and screenshot-captured when E2E_SCREENSHOT_DIR is set).
    await launcher.click()
    await page.keyboard.type('[DURATION:1] hello')
    await page.keyboard.press('Enter')

    const visibleChat = page.locator('[data-chat-tab-state="visible"]')
    const composerCard = visibleChat.locator('[data-chat-composer="true"]')
    await expect(composerCard).toBeVisible()
    await expect(visibleChat.getByText(/\[DONE after/)).toBeVisible()
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur())

    const chatMetrics = await measureViewportFit(composerCard)
    await maybeScreenshot(page, `shell-${scenario}-chat`)

    // iOS Safari edge strips stay pinned to the viewport's top and bottom edges.
    const edgeStrips = await page.evaluate(() => {
      const top = document.querySelector('[data-safari-edge="top"]')?.getBoundingClientRect()
      const bottom = document.querySelector('[data-safari-edge="bottom"]')?.getBoundingClientRect()
      return {
        topEdge: top ? Math.round(top.top) : null,
        bottomEdge: bottom ? Math.round(bottom.bottom) : null,
        innerHeight: window.innerHeight
      }
    })
    expect(edgeStrips.topEdge).toBe(0)
    expect(edgeStrips.bottomEdge).toBe(edgeStrips.innerHeight)

    expectFitsViewport(launcherMetrics, `shell/${scenario}/launcher`)
    expectFitsViewport(chatMetrics, `shell/${scenario}/chat`)

    // Android-style OSK: layout viewport shrinks while the editor is focused, then restores.
    await composerCard.getByRole('textbox').tap()
    const shrunkHeight = Math.round(VIEWPORT_HEIGHT * 0.6)
    await page.setViewportSize({ width: VIEWPORT_WIDTH, height: shrunkHeight })
    await expect
      .poll(async () => (await measureViewportFit(composerCard)).innerHeight)
      .toBe(shrunkHeight)
    const kbOpenAndroid = await measureViewportFit(composerCard)
    expectFitsViewport(kbOpenAndroid, `shell/${scenario}/android-kb-open`)

    await page.setViewportSize({ width: VIEWPORT_WIDTH, height: VIEWPORT_HEIGHT })
    await expect
      .poll(async () => (await measureViewportFit(composerCard)).innerHeight)
      .toBe(VIEWPORT_HEIGHT)
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur())
    const kbClosedAndroid = await measureViewportFit(composerCard)
    expectFitsViewport(kbClosedAndroid, `shell/${scenario}/android-kb-closed`)

    // iOS-style OSK: visualViewport shrinks while layout viewport stays full height, then restores.
    const iosKbPx = 300
    await setIosKeyboardHeight(page, iosKbPx)
    await expect
      .poll(async () => (await measureViewportFit(composerCard)).targetBottom)
      .toBeLessThanOrEqual(VIEWPORT_HEIGHT - iosKbPx + 1)
    const kbOpenIos = await measureViewportFit(composerCard)
    expectFitsViewport(kbOpenIos, `shell/${scenario}/ios-kb-open`)

    await setIosKeyboardHeight(page, 0)
    await expect
      .poll(async () => (await measureViewportFit(composerCard)).targetBottom)
      .toBeGreaterThan(VIEWPORT_HEIGHT - 120)
    const kbClosedIos = await measureViewportFit(composerCard)
    expectFitsViewport(kbClosedIos, `shell/${scenario}/ios-kb-closed`)
  })
}

// ---------------------------------------------------------------------------
// 2. WorkspaceLoadingScreen (toolbar mismatch)
// ---------------------------------------------------------------------------

test('web loading screen fills visible viewport without body clipping', async ({ page }) => {
  await simulateToolbarMismatch(page)
  await page.addInitScript((token) => localStorage.setItem('termul.webAuthToken', token), E2E_TOKEN)

  // Hold the auth/projects boot probe so WorkspaceLoadingScreen stays on screen.
  let releaseProjects: (() => void) | null = null
  await page.route('**/projects', async (route) => {
    await new Promise<void>((resolve) => {
      releaseProjects = resolve
    })
    await route.abort()
  })

  await page.goto(`${E2E_BASE_URL}/#/`)
  const loadingText = page.getByText('Loading...')
  await expect(loadingText).toBeVisible()

  const metrics = await measureViewportFit(loadingText)
  await maybeScreenshot(page, 'loading-toolbar')
  expectFitsViewport(metrics, 'workspace-loading/toolbar')

  releaseProjects?.()
})

// ---------------------------------------------------------------------------
// 3. WebTokenGateScreen (toolbar mismatch + input focus)
// ---------------------------------------------------------------------------

test('web token gate screen fits visible viewport without body clipping or hidden scroll', async ({
  page
}) => {
  await simulateToolbarMismatch(page)

  // Visit without a token so the real server rejects with 401 and mounts WebTokenGateScreen.
  await page.goto(`${E2E_BASE_URL}/#/`)
  await expect(page.getByRole('heading', { name: 'Server access token required' })).toBeVisible()
  const submit = page.getByRole('button', { name: 'Continue' })
  await expect(submit).toBeVisible()

  // Focus the token field and exercise an Android-style keyboard resize cycle.
  await page.getByRole('textbox', { name: 'Access token' }).tap()
  await page.setViewportSize({ width: VIEWPORT_WIDTH, height: Math.round(VIEWPORT_HEIGHT * 0.6) })
  await page.setViewportSize({ width: VIEWPORT_WIDTH, height: VIEWPORT_HEIGHT })
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur())

  const metrics = await measureViewportFit(submit)
  await maybeScreenshot(page, 'token-gate-toolbar')
  expectFitsViewport(metrics, 'web-token-gate/toolbar')
})

// ---------------------------------------------------------------------------
// 4. OnboardingWindow (toolbar mismatch)
// ---------------------------------------------------------------------------

test('onboarding frame fits visible viewport without body clipping', async ({ page }) => {
  await simulateToolbarMismatch(page)
  await page.addInitScript((token) => localStorage.setItem('termul.webAuthToken', token), E2E_TOKEN)

  // Rewrite the `projects` watch state frame to an empty list for this page only
  // so the real onboarding gate shows first-run without touching server projects.
  await page.routeWebSocket(
    (url) => url.pathname === '/ws',
    (client) => {
      const server = client.connectToServer()
      server.onMessage((raw) => {
        if (typeof raw === 'string') {
          try {
            const frame = JSON.parse(raw) as {
              type?: string
              watch?: string
              state?: { projects?: unknown[]; defaultProjectId?: string | null }
            }
            if (frame.type === 'watch' && frame.watch === 'projects' && frame.state) {
              frame.state = { projects: [], defaultProjectId: null }
              client.send(JSON.stringify(frame))
              return
            }
          } catch {
            // Pass non-JSON frames through untouched.
          }
        }
        client.send(raw)
      })
    }
  )

  await page.goto(`${E2E_BASE_URL}/#/`)

  await expect(page.getByTestId('onboarding')).toBeVisible()
  const getStarted = page.getByRole('button', { name: 'Get started' })
  await expect(getStarted).toBeVisible()

  const metrics = await measureViewportFit(getStarted)
  await maybeScreenshot(page, 'onboarding-toolbar')
  expectFitsViewport(metrics, 'onboarding/toolbar')
})

// ---------------------------------------------------------------------------
// 5. ServerSetupGate (checking splash + ServerSetupWizard setup mode)
// ---------------------------------------------------------------------------

test('server setup gate checking splash fills visible viewport without body clipping', async ({
  page
}) => {
  await simulateToolbarMismatch(page)

  let releaseHealth: (() => void) | null = null
  await page.route('**/health', async (route) => {
    await new Promise<void>((resolve) => {
      releaseHealth = resolve
    })
    await route.abort()
  })

  await page.goto(`${E2E_BASE_URL}/#/`)
  const loadingText = page.getByText('Loading...')
  await expect(loadingText).toBeVisible()

  const metrics = await measureViewportFit(loadingText)
  expectFitsViewport(metrics, 'server-setup-gate/checking/toolbar')

  releaseHealth?.()
})

test('server setup wizard fits visible viewport without body clipping or hidden scroll', async ({
  page
}) => {
  await simulateToolbarMismatch(page)

  await page.route('**/health', async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({ status: 'ok', setupRequired: true })
    })
  })
  await page.route('**/setup/status', async (route) => {
    await route.fulfill({
      status: 200,
      contentType: 'application/json',
      body: JSON.stringify({
        success: true,
        data: {
          setupRequired: true,
          defaults: {
            host: '0.0.0.0',
            port: 8080,
            sessionsDir: '/tmp/troupe-sessions',
            projectsFile: '/tmp/troupe-projects.json',
            allowRemoteWrites: false,
            updateChannel: 'stable',
            updateIntervalSecs: 21600
          }
        }
      })
    })
  })

  await page.goto(`${E2E_BASE_URL}/#/`)
  await expect(page.getByRole('heading', { name: 'Set up Troupe' })).toBeVisible()
  const submit = page.getByRole('button', { name: 'Start Troupe' })
  await expect(submit).toBeVisible()

  // Expand Advanced options so the form overflows vertically and scrolls to its
  // bottom submit button, exposing body clipping of the bottom of an h-dvh scroller.
  await page.getByRole('button', { name: 'Advanced options' }).tap()
  await expect(page.getByLabel('Folder for terminal data')).toBeVisible()

  // Focus the Port field, exercise keyboard shrink/restore, then scroll to the
  // bottom of the wizard so the submit button sits at the bottom edge.
  await page.getByLabel('Port').tap()
  await page.setViewportSize({ width: VIEWPORT_WIDTH, height: Math.round(VIEWPORT_HEIGHT * 0.6) })
  await page.setViewportSize({ width: VIEWPORT_WIDTH, height: VIEWPORT_HEIGHT })
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur())
  await submit.evaluate((el) => {
    for (let cur = el.parentElement; cur; cur = cur.parentElement) {
      if (cur.scrollHeight > cur.clientHeight && getComputedStyle(cur).overflowY !== 'hidden') {
        cur.scrollTop = cur.scrollHeight
        break
      }
    }
  })

  const metrics = await measureViewportFit(submit)
  await maybeScreenshot(page, 'server-setup-toolbar')
  expectFitsViewport(metrics, 'server-setup-wizard/toolbar')
})
