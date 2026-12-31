import { randomUUID } from 'node:crypto'
import { expect, type Page, test } from 'playwright/test'
import {
  agentsTray,
  chatTab,
  expandAgentsTray,
  launchChat,
  openWorkspace,
  railChat,
  selectProject,
  showAllRailChats
} from './ui'

/**
 * Subagents stay reachable in the chat history. The fake agent's `[SUBAGENTS:4]
 * [BG_TAIL:8]` announces two subagents in the ACP RFD form, ends the turn
 * after 4 s and reports each one idle 8 s later; `[SUBAGENTS:3]` sends two
 * legacy Claude background `Agent` calls. In both, the turn folds when it
 * ends, and the agents tray above the composer must keep both subagents, live
 * and then settled, after a reload and after a reopen from the Rail chat rows,
 * with the detail's steps (work runs and the text between them) restored from
 * the host. The message stream no longer shows subagents.
 *
 * Chats live in proj-c, the least contested seeded project (see
 * elicitation.spec.ts).
 */

test.setTimeout(150_000)

test.beforeEach(async ({ page }) => {
  await openWorkspace(page)
  await selectProject(page, 'proj-c')
})

/**
 * A chat title unique to this run. Chats outlive a test (the server and
 * workspace are shared by the whole suite), so under `--repeat-each` a fixed
 * title would match the previous repeat's still-open tab too: the reopen
 * would close one tab and wait forever for the other to disappear. The
 * fixed-length suffix also keeps one title from prefix-matching another.
 */
function uniqueTitle(base: string): string {
  return `${base} ${randomUUID().slice(0, 8)}`
}

function paneOf(page: Page, title: string) {
  return page.locator('[data-pane-content]').filter({ has: chatTab(page, title) })
}

/**
 * The folded turn shows no subagent card (they live in the tray), and the
 * tray's first row opens the detail with the steps. Back lands on the open tray.
 */
async function expectTrayAndDetail(
  page: Page,
  title: string,
  text: RegExp,
  summary: RegExp
): Promise<void> {
  const pane = paneOf(page, title)
  await expect(pane.getByRole('button', { name: /^Worked/ })).toBeVisible()
  await expect(pane.getByRole('button', { name: /^2 subagents:/ })).toHaveCount(0)
  await expect(agentsTray(pane)).toHaveAccessibleName(summary)
  // Collapsed, the tray's rows are inert and out of reach: open it first.
  await expandAgentsTray(pane)
  await pane.locator('[data-subagent-row]').filter({ visible: true }).first().click()
  const steps = page.locator('[data-subagent-panel-body] [data-subagent-steps]')
  await expect(steps.getByText(/^Read [1-9]\d* files?$/).first()).toBeVisible()
  await expect(steps).toContainText(text)
  await page.getByRole('button', { name: 'Back to chat' }).click()
  await expect(agentsTray(pane)).toHaveAttribute('aria-expanded', 'true')
}

async function reopenFromHistory(page: Page, title: string): Promise<void> {
  await chatTab(page, title).hover()
  await chatTab(page, title).locator('[aria-label="Close tab"]').click()
  await expect(chatTab(page, title)).toBeHidden()
  await showAllRailChats(page)
  await railChat(page, title).click()
  await expect(chatTab(page, title)).toBeVisible()
}

test('RFD subagents stay in the tray after the turn, a reload and a reopen', async ({ page }) => {
  const title = uniqueTitle('history rfd')
  await launchChat(page, `${title} [SUBAGENTS:4] [BG_TAIL:8]`)
  const pane = paneOf(page, title)
  await expect(pane.getByText('I am waiting for them.').filter({ visible: true })).toBeVisible()
  await expect(agentsTray(pane)).toHaveAccessibleName(/^2 working$/)
  await expect(agentsTray(pane)).toHaveAccessibleName(/^2 done$/, { timeout: 20_000 })
  await expectTrayAndDetail(page, title, /Checked src\//, /^2 done$/)

  await page.reload()
  await chatTab(page, title).click()
  await expectTrayAndDetail(page, title, /Checked src\//, /^2 done$/)

  await reopenFromHistory(page, title)
  await expectTrayAndDetail(page, title, /Checked src\//, /^2 done$/)
})

test('legacy Claude background subagents keep their activity across a reload', async ({ page }) => {
  const title = uniqueTitle('history legacy')
  await launchChat(page, `${title} [SUBAGENTS:3]`)
  const pane = paneOf(page, title)
  await expect(pane.getByText('Both reviewers finished.').filter({ visible: true })).toBeVisible()
  await expectTrayAndDetail(page, title, /Checked src\//, /^2 working$/)

  await page.reload()
  await chatTab(page, title).click()
  await expectTrayAndDetail(page, title, /Checked src\//, /^2 working$/)
})
