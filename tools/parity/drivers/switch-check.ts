import type { Page } from 'playwright'
import type { CheckLog } from '../types'

/** Whether the switch named `name` is on. Rune's mirror has the same roles and states. */
export async function checkSwitchOn(page: Page, step: string, name: string): Promise<CheckLog> {
  const on = page.getByRole('switch', { name, exact: true, checked: true, includeHidden: true })
  const pass = await on
    .first()
    .waitFor({ state: 'attached', timeout: 10_000 })
    .then(() => true)
    .catch(() => false)
  return { step, text: `${name} is on`, expect: 'present', pass }
}
