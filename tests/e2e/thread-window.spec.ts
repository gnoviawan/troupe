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
  const prompt = '[DURATION:40] popout thread'
  const project = await launchChat(page, prompt)
  await expect(page.locator('main')).toContainText('chunk-1 ')

  const row = railChat(page, prompt)
  await row.hover()
  const popoutButton = page.getByRole('button', { name: `Open ${prompt} in new window` })
  await expect(popoutButton).toBeVisible()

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
