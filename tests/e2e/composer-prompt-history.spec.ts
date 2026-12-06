import { randomUUID } from 'node:crypto'
import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'
import { expect, type Locator, type Page, request, test } from 'playwright/test'
import { E2E_BASE_URL, E2E_TOKEN, storeKey, wsRequest } from './helpers'
import { openWorkspace } from './ui'

/**
 * Prompt history in the chat composer: ArrowUp on the first line recalls the
 * chat's earlier prompts, ArrowDown walks back and gives the unsent draft
 * back. Screenshots of each step land in the test output directory.
 */

const prompts = [
  '[REPLY:120] Summarise the build setup.',
  '[REPLY:120] Which tests cover the composer?',
  '[REPLY:120] Draft a release note for the history feature.'
]
const DRAFT = 'A draft I have not sent yet'

test.setTimeout(120_000)

async function registerProject(): Promise<string> {
  const root = process.env.E2E_WORKSPACE_ROOT
  if (!root) throw new Error('E2E_WORKSPACE_ROOT not set (global-setup)')
  const name = `proj-history-${randomUUID().slice(0, 8)}`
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
  return id
}

/** Open a fresh project and send every prompt, one finished turn at a time. */
async function chatWithPrompts(page: Page): Promise<Locator> {
  await wsRequest(E2E_BASE_URL, 'store_write', {
    key: storeKey('active-project'),
    value: { _version: 1, data: await registerProject() }
  })
  await openWorkspace(page)
  const lastRow = page.locator('[data-index]').last()
  const launcher = page.getByRole('textbox', { name: 'Agent prompt' })
  const start = page.getByRole('button', { name: 'Start agent chat' })
  await expect(async () => {
    await launcher.focus()
    await page.keyboard.press('ControlOrMeta+A')
    await page.keyboard.insertText(prompts[0])
    await expect(start).toBeEnabled({ timeout: 2_500 })
  }).toPass({ timeout: 40_000 })
  await start.click()
  await expect(lastRow).toContainText(`Replied to: ${prompts[0]}`)
  const editor = page.locator('[data-chat-composer="true"]').getByRole('textbox')
  for (const text of prompts.slice(1)) {
    await editor.click()
    await page.keyboard.insertText(text)
    await page.keyboard.press('Enter')
    await expect(lastRow).toContainText(`Replied to: ${text}`)
  }
  return editor
}

test('ArrowUp and ArrowDown walk the chat prompt history and keep the draft', async ({
  page
}, testInfo) => {
  const editor = await chatWithPrompts(page)
  const card = page.locator('[data-chat-composer="true"]')
  const hint = card.locator('[data-composer-history-hint]')
  const shot = async (name: string): Promise<void> => {
    await card.screenshot({ path: testInfo.outputPath(`${name}.png`) })
  }

  await editor.click()
  await page.keyboard.insertText(DRAFT)
  await page.keyboard.press('Home')
  await shot('0-draft')

  await page.keyboard.press('ArrowUp')
  await expect(editor).toHaveText(prompts[2])
  await expect(hint).toHaveText('History 1/3')
  await shot('1-newest')

  await page.keyboard.press('ArrowUp')
  await page.keyboard.press('ArrowUp')
  await expect(editor).toHaveText(prompts[0])
  await expect(hint).toHaveText('History 3/3')
  await shot('2-oldest')
  await page.screenshot({ path: testInfo.outputPath('2-oldest-full.png') })

  // The oldest prompt stays put.
  await page.keyboard.press('ArrowUp')
  await expect(editor).toHaveText(prompts[0])

  for (const _ of prompts) await page.keyboard.press('ArrowDown')
  await expect(editor).toHaveText(DRAFT)
  await expect(hint).toHaveCount(0)
  await shot('3-draft-back')
})
