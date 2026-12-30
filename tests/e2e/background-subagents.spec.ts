import { expect, test } from 'playwright/test'
import {
  agentsTray,
  chatTab,
  expandAgentsTray,
  launchChat,
  openWorkspace,
  selectProject,
  subagentRow
} from './ui'

/**
 * Background subagents that outlive their turn. The fake agent's
 * `[SUBAGENTS:4] [BG_TAIL:8]` announces two subagents in the ACP RFD form
 * (`subagent_update`), ends the turn after 4 s while they keep reporting, and
 * reports each one idle 8 s later. Until then the agents tray above the
 * composer keeps them running and its live region says the chat waits on them.
 *
 * Chats live in proj-c, the least contested seeded project (see
 * elicitation.spec.ts).
 */

test.setTimeout(90_000)

const TITLE = 'bg tail review'

test.beforeEach(async ({ page }) => {
  await openWorkspace(page)
  await selectProject(page, 'proj-c')
})

test('the agents tray waits on background subagents after the turn ends', async ({ page }) => {
  await launchChat(page, `${TITLE} [SUBAGENTS:4] [BG_TAIL:8]`)
  const pane = page.locator('[data-pane-content]').filter({ has: chatTab(page, TITLE) })
  // An earlier run's chat ends with the same sentence and stays mounted,
  // invisible, behind this tab. The role query skips it.
  await expect(pane.getByRole('log').getByText('I am waiting for them.')).toBeVisible()

  const tray = agentsTray(pane)
  await expect(tray).toHaveAccessibleName(/^2 working$/)
  // The turn is over, so the tray's live region says the chat waits on them.
  await expect(pane.getByText('Waiting on 2 background subagents')).toHaveCount(1)
  await expandAgentsTray(pane)
  await expect(subagentRow(pane, 'Review the store', 'Working')).toBeVisible()
  await expect(subagentRow(pane, 'Review the host', 'Working')).toBeVisible()
  await tray.click()

  await expect(tray).toHaveAccessibleName(/^2 done$/, { timeout: 20_000 })
  await expect(pane.getByText('Waiting on 2 background subagents')).toHaveCount(0)
})
