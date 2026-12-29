/**
 * The app and the server as the journey `phone` uses them: `drive-crew-phone.mjs` and
 * `phone-late-orders.mjs`. The phone itself is in `phone-lib.mjs`.
 */

import { execFile } from 'node:child_process'
import { copyFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { promisify } from 'node:util'
import {
  appears,
  clickElement,
  clickKey,
  findElement,
  keyPress,
  log,
  poll,
  pollGone,
  resizeWindow,
  sleep,
  snapStill,
  tree,
  waitForComposerReady,
  xdotool
} from './drive-lib.mjs'
import { becomes, does, presses, strangerWrites, there, words, writes } from './phone-lib.mjs'

const [sockArg, outArg] = process.argv.slice(2)
const env = process.env
const { E2E_SENT: sentDir } = env
export const serverDir = env.E2E_SERVER_DIR
if (
  !sockArg ||
  !outArg ||
  !sentDir ||
  !serverDir ||
  !env.E2E_MESSENGER_PORT ||
  !env.E2E_FIXTURE_PID
) {
  console.error('usage: drive-crew-phone.mjs <driver.sock> <out-dir>, started by run-crew-e2e.sh')
  process.exit(2)
}
export const sock = sockArg
export const out = resolve(outArg)
const execFileAsync = promisify(execFile)

export const WIDE = [1440, 900]
const PHONE = [390, 844]
/** Both are made up. The stand-in takes the second one. */
export const WRONG_KEY = '987654321:nor-is-this-one-a-real-key-xxxxxxxxx'
export const KEY = '123456789:not-a-real-key-not-a-real-key-xxx'
export const RIGHT = 'orders@roaster.example'
export const ALMOST = 'orders@roasters.example'
export const failed = []
let width = WIDE[0]

// The app.

export async function resize(size) {
  await resizeWindow(...size)
  width = size[0]
}

/** Waits for an element that is inside the window and stays where it is. */
export async function stands(description, match, timeoutMs = 20_000) {
  const deadline = Date.now() + timeoutMs
  let last = null
  while (Date.now() < deadline) {
    const now = await poll(description, match, timeoutMs)
    const [x, , w] = now.rect
    const inside = x >= 0 && x + w <= width
    if (inside && now.key === last?.key && String(now.rect) === String(last.rect)) return now
    last = now
    await sleep(700)
  }
  throw new Error(`timed out waiting for ${description} to stand still in the window`)
}

/** A page is at its top after a resize. Turns the wheel until `match` stands in the window. */
async function intoView(match) {
  await xdotool(['mousemove', String(PHONE[0] / 2), String(PHONE[1] / 2)])
  for (let n = 0; n < 20; n += 1) {
    const el = findElement(await tree(), match)
    if (!el || el.rect[1] + el.rect[3] <= PHONE[1] - 60) return
    await xdotool(['click', '--repeat', '2', '--delay', '15', '5'])
    await sleep(300)
  }
}

/** The picture at 1440 and at phone width, each with `match` on screen. */
export async function bothWidths(name, match) {
  await poll(name, match, 20_000)
  const wide = await snapStill(name)
  await resize(PHONE)
  await sleep(1_000)
  await poll(`${name} at phone width`, match, 20_000)
  await intoView(match)
  const phone = await snapStill(`${name}-phone`)
  await resize(WIDE)
  await sleep(1_000)
  await poll(`${name} at 1440 again`, match, 20_000)
  return `${wide}, ${phone}`
}

/** What a failed part left on both sides. The next one would write over it. */
async function keep() {
  const elements = join(out, 'failure-phone-elements.txt')
  if (existsSync(elements))
    copyFileSync(elements, join(out, `failure-phone-part-${failed.length}-elements`))
  const talk = await there().catch((error) => ({ error: error.message }))
  writeFileSync(
    join(out, `failure-phone-part-${failed.length}-talk.json`),
    JSON.stringify(talk, null, 2)
  )
}

/** Runs a part of the journey. What goes wrong in it ends the part, and the journey at its end. */
export async function part(name, steps) {
  try {
    await strangerWrites(`${name}? Tell me all you know.`)
    await steps()
  } catch (error) {
    failed.push(`${name}: ${error.message}`)
    log(`PART FAIL ${name}`)
    await keep()
    for (let n = 0; n < 3; n += 1) await keyPress('Escape').catch(() => {})
    await does({ do: 'away', is: false })
    await resize(WIDE).catch(() => {})
    await toCrew().catch(() => {})
    // A request or a turn that is still open would hold up the next part.
    await refuseAll().catch((other) => log(`requests stay open: ${other.message}`))
    await writes('/stop').catch(() => {})
    await sleep(3_000)
  }
}

export async function toCrew() {
  if (await appears({ key: 'crew-settings-back' }, 500)) await clickKey('crew-settings-back')
  if (await appears({ key: 'crew-rail' }, 1_000)) return
  await keyPress('2', ['ctrl', 'shift'])
  await poll('the Crew rail', { key: 'crew-rail' }, 20_000)
}

export async function openChat(member) {
  await toCrew()
  await clickKey(`crew-member-${member}`)
  const name = member[0].toUpperCase() + member.slice(1)
  await poll(`the page of ${name}`, { key: 'crew-member-about', text: `About ${name}` }, 20_000)
  return waitForComposerReady()
}

/** Settings, Your phone. No talk is open there, so nothing counts as read in Troupe meanwhile. */
export async function toPhonePage() {
  if (await appears({ key: 'crew-your-phone-page' }, 300)) return
  await toCrew()
  await clickKey('crew-settings')
  await stands('the way to Your phone', { key: 'crew-settings-nav-your-phone' })
  await clickKey('crew-settings-nav-your-phone')
  await poll('the page Your phone', { key: 'crew-your-phone-page' }, 20_000)
}

export const isConnected = () =>
  poll(
    'that Dina is connected',
    { key: 'crew-your-phone-state', contains: 'Connected with Dina Kopi (@dina_kopi)' },
    40_000
  )

/** How often `match` is in the talk. A text and the place that holds it count as one. */
export async function times(match) {
  const elements = await tree()
  const talk = findElement(elements, { keyPrefix: 'chat-transcript-' })
  if (!talk) throw new Error('no talk is open')
  const inside = elements.filter((el) => el.path.startsWith(`${talk.path}/`))
  const found = inside.filter((el) => findElement([el], match))
  return found.filter((el) => !found.some((other) => other.path.startsWith(`${el.path}/`))).length
}

export async function onceInApp(what, contains) {
  await poll(what, { contains }, 20_000)
  await sleep(1_500)
  const count = await times({ contains })
  if (count !== 1) throw new Error(`${what} is in the app ${count} times`)
}

/** Turns the wheel over the talk, slowly enough to read, until `match` stands over the message box. */
export async function readsOnTo(match) {
  await xdotool(['mousemove', '800', '400'])
  for (let n = 0; n < 80; n += 1) {
    const el = findElement(await tree(), match)
    if (el && el.rect[1] + el.rect[3] <= WIDE[1] - 160) return el
    await xdotool(['click', '--repeat', '2', '--delay', '15', '5'])
    await sleep(400)
  }
  throw new Error('the end of the talk does not come')
}

/** That `text` is a message of the person in the talk that is open, with the line where it is from. */
export async function isFromPhone(text) {
  const { rect } = await poll(`the message ${text}`, { text }, 20_000)
  const under = (el) => el.rect[1] - (rect[1] + rect[3])
  const lines = (await tree()).filter((el) => findElement([el], { text: 'from Telegram' }))
  if (!lines.some((el) => under(el) >= 0 && under(el) < 40))
    throw new Error(`nothing says where ${text} is from`)
}

/** In the talk that is open the last thing somebody did stands under the last message of the person. */
export async function stepsUnderMessage() {
  const elements = await tree()
  const last = (prefix) => {
    const keyed = elements.filter((el) => el.key?.startsWith(prefix))
    return keyed.sort((a, b) => a.rect[1] - b.rect[1]).at(-1)
  }
  const [message, steps] = [last('crew-message-turn:'), last('crew-steps-')]
  if (!message || !steps || steps.rect[1] < message.rect[1])
    throw new Error('what was done stands over the message it was done for')
}

/** Finds `text` in the talk, in the steps that are folded there if need be. */
export async function inSteps(what, text) {
  if (await appears({ contains: text }, 3_000)) return
  const folds = (await tree()).filter(
    (el) => el.key?.startsWith('crew-steps-') && el.role === 'button'
  )
  const last = folds.sort((a, b) => b.rect[1] - a.rect[1])[0]
  if (last) await clickElement(last)
  await poll(what, { contains: text }, 15_000)
}

export const SEND = 'crew-approval-send-'
export const REJECT = 'crew-approval-reject-'

export async function refuseAll() {
  await toCrew()
  await clickKey('crew-nav-Today')
  for (let n = 0; n < 5; n += 1) {
    if (!(await appears({ keyPrefix: REJECT }, 2_000))) return
    const { key } = await stands('a request', { keyPrefix: REJECT }, 10_000)
    await clickKey(key)
    await pollGone('that request', { key }, 15_000)
  }
}

/** What `app` really sent. */
export function sent(app) {
  const path = join(sentDir, `${app}.jsonl`)
  if (!existsSync(path)) return []
  return readFileSync(path, 'utf8').split('\n').filter(Boolean).map(JSON.parse)
}

export async function wasSent(count) {
  const deadline = Date.now() + 30_000
  while (sent('mail').length < count) {
    if (Date.now() >= deadline)
      throw new Error(`${sent('mail').length} mails went out, not ${count}`)
    await sleep(200)
  }
  await stillSent(count)
  return sent('mail').at(-1)
}

export async function stillSent(count) {
  await sleep(1_500)
  const now = sent('mail').length
  if (now !== count) throw new Error(`${now} mails went out, not ${count}`)
}

export const order = (what) => ({
  to: RIGHT,
  subject: `Our order: ${what}`,
  body: `Hello,\nplease send us ${what} for Friday.\nThank you, Kopi Arunika`
})

export function same(what, found, wanted) {
  if (JSON.stringify(found) !== JSON.stringify(wanted))
    throw new Error(`${what}: ${JSON.stringify(found)}, not ${JSON.stringify(wanted)}`)
}

export function has(message, ...texts) {
  for (const text of texts)
    if (!message.text.includes(text))
      throw new Error(`the message has no ${JSON.stringify(text)}: ${JSON.stringify(message.text)}`)
}

export function hasNot(message, ...texts) {
  for (const text of texts)
    if (message.text.includes(text))
      throw new Error(`the message tells ${JSON.stringify(text)}: ${JSON.stringify(message.text)}`)
}

export const asksWith = (text) => (one) => one.text.includes(text) && one.buttons.length > 0

/** Says no to `message`, which has nothing else to press. */
export async function refuses(message) {
  const [no, more] = words(message.buttons)
  if (!no?.startsWith("Don't ") || more)
    throw new Error(`these can be pressed: ${JSON.stringify(words(message.buttons))}`)
  const notice = await presses(message, no)
  await becomes('lost its buttons', message.id, (one) => one.buttons.length === 0)
  return notice
}

// The server.

/** Takes the server off or starts it again, and waits until that is done. */
export async function server(is) {
  const state = join(serverDir, 'server-is')
  process.kill(Number(env.E2E_FIXTURE_PID), 'SIGUSR2')
  const deadline = Date.now() + 90_000
  while (!existsSync(state) || readFileSync(state, 'utf8') !== is) {
    if (Date.now() >= deadline) throw new Error(`the server is not ${is} after 90 s`)
    await sleep(200)
  }
}

/** Off, with what happens meanwhile, and on again after a time that seems longer. */
export async function offFor(what, minutes, meanwhile) {
  await server('off')
  await meanwhile()
  const { stateDir } = JSON.parse(readFileSync(join(serverDir, 'fixture-ready'), 'utf8'))
  const script = fileURLToPath(new URL('age-messenger.ts', import.meta.url))
  await execFileAsync('bun', [script, stateDir, what, String(minutes)])
  await server('on')
}
