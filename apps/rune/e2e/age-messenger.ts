/**
 * Lets time go by for the messenger, while the server of the journey `phone` is off:
 *
 *   bun apps/rune/e2e/age-messenger.ts <state-dir> <heard|news> <minutes>
 *
 * The host writes down when the messenger answered last (`heard`) and when something new came in last
 * (`news`), in `crew-messenger.sqlite`. It says that it was off after ten minutes, and goes by the
 * numbers of what comes in for six days. The journey can't wait for either, so both are moved back.
 */

import { Database } from 'bun:sqlite'
import { join } from 'node:path'

const [stateDir, what, minutes] = process.argv.slice(2)
const column = { heard: 'heard_at', news: 'news_at' }[what ?? '']
if (!stateDir || !column || !Number(minutes)) {
  console.error('usage: age-messenger.ts <state-dir> <heard|news> <minutes>')
  process.exit(2)
}
const db = new Database(join(stateDir, 'crew-messenger.sqlite'), { readwrite: true, create: false })
const { changes } = db.run(
  `UPDATE link SET ${column} = ${column} - ? WHERE ${column} IS NOT NULL`,
  [Number(minutes) * 60_000]
)
db.close()
if (changes !== 1) {
  console.error(`${column}: ${changes} rows were moved, not one`)
  process.exit(1)
}
