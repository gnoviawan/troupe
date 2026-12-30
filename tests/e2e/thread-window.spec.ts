import { randomUUID } from 'node:crypto'
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { expect, type Page, request, test } from 'playwright/test'
import { E2E_BASE_URL, E2E_TOKEN, storeKey, wsRequest } from './helpers'
import { railChat, visibleChunkCount } from './ui'

/**
 * Thread windows (#2476): the Rail chat row's pop out button opens that chat
 * alone in a popup window, with no Rail, tool strip or tabs, and the chat
 * stays live in both windows. A second click focuses the open window.
 */

test.setTimeout(120_000)

async function serverAgentIds(): Promise<string[]> {
  const agents = await wsRequest<Array<{ id: string }>>(E2E_BASE_URL, 'list_agents', {})
  return agents.map((agent) => agent.id)
}

let agentsBeforeTest = new Set<string>()

test.beforeEach(async () => {
  agentsBeforeTest = new Set(await serverAgentIds())
})

test.afterEach(async () => {
  for (const agentId of await serverAgentIds()) {
    if (agentsBeforeTest.has(agentId)) continue
    await wsRequest(E2E_BASE_URL, 'kill_agent', { agentId }).catch(() => {
      // already gone
    })
  }
})

async function registerProject(): Promise<{ id: string; name: string }> {
  const root = process.env.E2E_WORKSPACE_ROOT
  if (!root) throw new Error('E2E_WORKSPACE_ROOT not set (global-setup)')
  const name = `proj-popout-${randomUUID().slice(0, 8)}`
  const id = `e2e-${name}`
  const path = join(root, name)
  await mkdir(path, { recursive: true })
  const api = await request.newContext()
  try {
    const res = await api.post(`${E2E_BASE_URL}/projects`, {
      headers: { Authorization: `Bearer ${E2E_TOKEN}`, 'content-type': 'application/json' },
      data: { id, name, path, color: 'blue' }
    })
    if (!res.ok()) throw new Error(`project registration failed: ${res.status()}`)
  } finally {
    await api.dispose()
  }
  return { id, name }
}

/** Boot the shell on a fresh project and start a chat from the empty-pane launcher. */
async function launchChat(page: Page, prompt: string): Promise<{ name: string }> {
  const project = await registerProject()
  await wsRequest(E2E_BASE_URL, 'store_write', {
    key: storeKey('active-project'),
    value: { _version: 1, data: project.id }
  })
  await page.goto(`${E2E_BASE_URL}/#token=${E2E_TOKEN}`)
  await page.waitForFunction(
    (token) => localStorage.getItem('termul.webAuthToken') === token,
    E2E_TOKEN
  )
  await page.goto(`${E2E_BASE_URL}/#/`)
  await expect(
    page.getByRole('heading', { level: 1, name: `What should we do in ${project.name}?` })
  ).toBeVisible()
  const launcher = page.getByRole('textbox', { name: 'Agent prompt' })
  const start = page.getByRole('button', { name: 'Start agent chat' })
  await expect(async () => {
    await launcher.focus()
    await page.keyboard.press('ControlOrMeta+A')
    await page.keyboard.insertText(prompt)
    await expect(start).toBeEnabled({ timeout: 2_500 })
  }).toPass({ timeout: 40_000 })
  await start.click()
  await expect(launcher).toBeHidden()
  return project
}

test('pop out: the chat opens alone in its own window and streams live there', async ({ page }) => {
  // Unique: earlier runs' chats stay in the Rail on the shared server.
  const prompt = `[DURATION:40] popout ${randomUUID().slice(0, 6)}`
  const project = await launchChat(page, prompt)
  await expect(page.locator('main')).toContainText('chunk-1 ')

  const row = railChat(page, prompt)
  await row.hover()
  const popoutButton = page.getByRole('button', { name: `Open ${prompt} in new window` })
  await expect(popoutButton).toBeVisible()

  // Its tooltip opens above it (clear of the "…" button) and moves nothing:
  // the button stays put, so the click lands with the tooltip open.
  const buttonBefore = await popoutButton.boundingBox()
  if (!buttonBefore) throw new Error('pop out button has no box')
  await popoutButton.hover()
  const tooltip = page
    .locator('[data-radix-popper-content-wrapper]')
    .getByText('Open in new window', { exact: true })
  await expect(tooltip).toBeVisible()
  const tooltipBox = await tooltip.boundingBox()
  if (!tooltipBox) throw new Error('tooltip has no box')
  expect(await popoutButton.boundingBox()).toEqual(buttonBefore)
  expect(tooltipBox.y + tooltipBox.height).toBeLessThanOrEqual(buttonBefore.y)
  // Not cut off at the Rail's edge: it is portaled to the body, in view.
  expect(
    await tooltip.evaluate(
      (el) => el.closest('[data-radix-popper-content-wrapper]')?.parentElement === document.body
    )
  ).toBe(true)
  expect(tooltipBox.x).toBeGreaterThanOrEqual(0)
  expect(tooltipBox.y).toBeGreaterThanOrEqual(0)

  const clickedAt = Date.now()
  const [popup] = await Promise.all([page.waitForEvent('popup'), popoutButton.click()])
  await popup.waitForLoadState('domcontentloaded')
  expect(popup.url()).toMatch(/\/#\/popout\/c\/[^/]+$/)

  // Revealed with its content: the breadcrumb and the live transcript.
  const content = popup.locator('[data-testid="thread-window"] > [data-revealed]')
  await expect(content).toBeVisible({ timeout: 15_000 })
  const revealMs = Date.now() - clickedAt
  test.info().annotations.push({ type: 'click-to-reveal-ms', description: String(revealMs) })
  const crumbs = popup.getByRole('navigation', { name: 'Breadcrumb' })
  await expect(crumbs).toContainText(project.name)
  await expect(crumbs).toContainText(prompt)
  await expect(popup).toHaveTitle(prompt)

  // Nothing but the chat: no Rail, no tool strip, no tabs.
  await expect(popup.getByTestId('shell-rail')).toHaveCount(0)
  await expect(popup.getByRole('tab')).toHaveCount(0)
  await expect(popup.locator('[data-composer-editor="true"]').first()).toBeVisible()

  // Live in the thread window: chunks keep arriving there.
  await expect.poll(() => visibleChunkCount(popup), { timeout: 30_000 }).toBeGreaterThan(0)
  const before = await visibleChunkCount(popup)
  await expect.poll(() => visibleChunkCount(popup), { timeout: 30_000 }).toBeGreaterThan(before)

  // The main window keeps the chat open (Q3) and keeps streaming too.
  const mainBefore = await visibleChunkCount(page)
  await expect.poll(() => visibleChunkCount(page), { timeout: 30_000 }).toBeGreaterThan(mainBefore)

  // A second click focuses the open window: no new popup.
  let extraPopups = 0
  page.on('popup', () => {
    extraPopups++
  })
  await row.hover()
  await popoutButton.click()
  await page.waitForTimeout(500)
  expect(extraPopups).toBe(0)
  expect(popup.isClosed()).toBe(false)
})

test('a thread window for a chat that is gone says so and offers to close', async ({ page }) => {
  await page.goto(`${E2E_BASE_URL}/#token=${E2E_TOKEN}`)
  await page.waitForFunction(
    (token) => localStorage.getItem('termul.webAuthToken') === token,
    E2E_TOKEN
  )
  await page.goto(`${E2E_BASE_URL}/#/popout/c/${randomUUID()}`)
  await page.reload()
  await expect(page.getByTestId('thread-window-missing')).toContainText(
    'This chat no longer exists.'
  )
  await expect(page.getByRole('button', { name: 'Close window' })).toBeVisible()
  await expect(page.getByTestId('shell-rail')).toHaveCount(0)
})

/** Desktop, tablet, the phone breakpoint (767 / 768), phones and a landscape phone. */
const WINDOW_SIZES: ReadonlyArray<readonly [number, number]> = [
  [1280, 800],
  [768, 760],
  [767, 760],
  [480, 760],
  [390, 844],
  [320, 568],
  [740, 380]
]

test('a thread window stays usable from desktop size down to a small phone', async ({ page }) => {
  const id = randomUUID().slice(0, 6)
  // Long enough that the chat's title is shortened, with a link that cannot wrap.
  const prompt = `[DURATION:30] Responsive ${id} with a long link https://example.com/a/really/long/path/that/never/breaks`
  await launchChat(page, prompt)
  await railChat(page, `[DURATION:30] Responsive ${id}`).hover()
  const [popup] = await Promise.all([
    page.waitForEvent('popup'),
    page
      .getByRole('button', {
        name: new RegExp(`^Open \\[DURATION:30\\] Responsive ${id}.* in new window$`)
      })
      .click()
  ])
  await expect(popup.locator('[data-testid="thread-window"] > [data-revealed]')).toBeVisible()
  await expect.poll(() => visibleChunkCount(popup), { timeout: 30_000 }).toBeGreaterThan(2)

  // A half-typed draft, with typing focus in the composer.
  const editor = popup.locator('[data-composer-editor="true"]').first()
  await editor.click()
  await popup.keyboard.type('half typed draft')

  for (const [width, height] of WINDOW_SIZES) {
    await popup.setViewportSize({ width, height })
    const size = `${width}x${height}`
    // Nothing scrolls sideways or spills off the window.
    await expect
      .poll(
        () =>
          popup.evaluate(() => {
            const doc = document.scrollingElement as HTMLElement
            return doc.scrollWidth - window.innerWidth + (doc.scrollHeight - window.innerHeight)
          }),
        { message: `no page overflow at ${size}` }
      )
      .toBe(0)
    const composer = popup.locator('[data-composer-editor="true"]').first()
    await expect(composer, `composer visible at ${size}`).toBeInViewport()
    await expect(popup.getByRole('button', { name: /^(Send|Stop)/ }).first()).toBeInViewport()
    const bar = await popup.getByTestId('thread-window-title-bar').boundingBox()
    expect(bar?.width, `title bar fits at ${size}`).toBeLessThanOrEqual(width)
    // The draft and typing focus survive the switch between the desktop and
    // phone layouts.
    await expect(composer, `draft kept at ${size}`).toContainText('half typed draft')
    await expect
      .poll(
        () =>
          popup.evaluate(() =>
            Boolean(document.activeElement?.closest('[data-composer-editor="true"]'))
          ),
        { message: `composer keeps focus at ${size}` }
      )
      .toBe(true)
  }
})
