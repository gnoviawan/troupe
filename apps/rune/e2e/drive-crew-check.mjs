#!/usr/bin/env node
/**
 * A teammate that sends mails and money, and what is seen before a wrong one goes out, driven through
 * Rune's automation socket.
 *
 *   E2E_SENT=<dir> node apps/rune/e2e/drive-crew-check.mjs <driver.sock> <out-dir>
 *
 * The runner starts a server of its own for it, with two AIs (E2E_SECOND_AGENT=1) and the apps Mail and
 * Bank (`check-apps.ts`), and a fresh app. `<dir>/mail.jsonl` and `<dir>/bank.jsonl` hold what the apps
 * really sent. The scripted turns are in tests/e2e/fake-check-turns.ts: they go by words of the message,
 * and a wrong address is never typed here, because writing one makes it known. A part that fails is told
 * of, and the next one still runs. Pictures are `check-NN-name.png`; the summary is `check-summary.md`.
 */

import { copyFileSync, existsSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import {
  appears,
  clickElement,
  clickKey,
  countElements,
  drive,
  fillHireForm,
  findElement,
  firstTurn,
  keyPress,
  log,
  openHire,
  poll,
  pollAny,
  pollGone,
  pollWithin,
  resizeWindow,
  sendComposer,
  sleep,
  snapSettled,
  snapStill,
  step,
  tree,
  typeInto,
  visible,
  waitForComposerReady,
  writeInGroup,
  xdotool
} from './drive-lib.mjs'

const [sock, outArg] = process.argv.slice(2)
const sentDir = process.env.E2E_SENT
if (!sock || !outArg || !sentDir) {
  console.error('usage: E2E_SENT=<dir> drive-crew-check.mjs <driver.sock> <out-dir>')
  process.exit(2)
}

const WIDE = [1440, 900]
const PHONE = [390, 844]
const RIGHT = 'orders@roaster.example'
const ALMOST = 'orders@roasters.example'
/** The line for the one with a letter more. The known one may be named by its site alone. */
const LOOKS_LIKE =
  /^New here: orders@roasters\.example\. It looks like (orders@)?roaster\.example, which you know, but is not the same\.$/
const failed = []
let width = WIDE[0]

async function resize(size) {
  await resizeWindow(...size)
  width = size[0]
}

/**
 * Waits for an element that is inside the window and stays where it is. A slow runner draws a frame
 * in half a second, so a sheet that comes from the side can stand still beside the window for a
 * while, and a press there is lost.
 */
async function stands(description, match, timeoutMs) {
  const deadline = Date.now() + timeoutMs
  let last = null
  while (Date.now() < deadline) {
    const now = await poll(description, match, timeoutMs)
    const [x, , w] = now.rect
    const inside = x >= 0 && x + w <= width
    if (inside && now.key === last?.key && String(now.rect) === String(last.rect)) return now
    last = now
    await sleep(1_000)
  }
  throw new Error(`timed out waiting for ${description} to stand still in the window`)
}

/** Keeps what was on screen when a part failed. The next one would write over it. */
function keepTree() {
  const path = join(resolve(outArg), 'failure-check-elements.txt')
  if (existsSync(path))
    copyFileSync(path, path.replace('elements', `part-${failed.length}-elements`))
}

/** Runs a part of the journey. What goes wrong in it ends the part, and the journey at its end. */
async function part(name, steps) {
  try {
    await steps()
  } catch (error) {
    failed.push(`${name}: ${error.message}`)
    log(`PART FAIL ${name}`)
    keepTree()
    // A sheet or a menu that is still open would take the presses of the next part.
    for (let n = 0; n < 3; n += 1) await keyPress('Escape').catch(() => {})
    await resize(WIDE).catch(() => {})
    await toCrew().catch(() => {})
    // A request that still waits would hold up the next part.
    await refuseAll().catch((other) => log(`requests stay open: ${other.message}`))
  }
}

async function toCrew() {
  if (await appears({ key: 'crew-settings-back' }, 500)) await clickKey('crew-settings-back')
  if (await appears({ key: 'crew-rail' }, 1_000)) return
  await keyPress('2', ['ctrl', 'shift'])
  await poll('the Crew rail', { key: 'crew-rail' }, 20_000)
}

async function openChat(member) {
  await toCrew()
  await clickKey(`crew-member-${member}`)
  // The page of the one before has the same keys, and is there until this one is drawn.
  const name = member[0].toUpperCase() + member.slice(1)
  await poll(`the page of ${name}`, { key: 'crew-member-about', text: `About ${name}` }, 20_000)
  return waitForComposerReady()
}

const SEND = 'crew-approval-send-'

async function refuseAll() {
  await clickKey('crew-nav-Today')
  for (let n = 0; n < 5; n += 1) {
    if (!(await appears({ keyPrefix: SEND }, 2_000))) return
    const id = (await stands('a request', { keyPrefix: SEND }, 10_000)).key.slice(SEND.length)
    await clickKey(`crew-approval-reject-${id}`)
    await pollGone('that request', { key: SEND + id }, 15_000)
  }
}

/** Waits for the card that asks now, and gives the id of its request. Presses count once it stands. */
async function card(timeoutMs = 60_000) {
  const failure = { contains: 'CALL_FAILED=' }
  await pollAny('the card of a request', [{ keyPrefix: SEND }, failure], timeoutMs)
  if (await countElements(failure))
    throw new Error('a call failed; the answer in the talk says how')
  return (await stands('the card', { keyPrefix: SEND }, 20_000)).key.slice(SEND.length)
}

/** The lines over the buttons of the request `id`. */
async function lines(id) {
  const elements = await tree()
  const found = [0, 1, 2, 3].map((n) =>
    findElement(elements, { key: `crew-approval-check-${n}-${id}` })
  )
  return found.filter(Boolean).map((el) => visible(el.label ?? el.text))
}

/** Requires that the card of `id` has the line for the address with a letter more, and only that. */
async function hasLine(id) {
  await poll('the line over the buttons', { key: `crew-approval-check-0-${id}` }, 10_000)
  const said = await lines(id)
  if (said.length !== 1 || !LOOKS_LIKE.test(said[0]))
    throw new Error(`the card says: ${JSON.stringify(said)}`)
  return said[0]
}

/** Requires that the card of `id` says that a mail goes out, who gets it and what it says. */
async function isMail(id, to, what) {
  await poll('Send', { key: SEND + id, contains: 'Send' }, 5_000)
  // The title has it, or the line under a title in her own words.
  const contains = '"Send email" in Mail'
  const places = [`crew-approval-title-${id}`, `crew-approval-uses-${id}`]
  await pollAny(
    'the app',
    places.map((key) => ({ key, contains })),
    5_000
  )
  await pollWithin('who gets it', { key: `crew-approval-facts-${id}` }, { text: to }, 5_000)
  const letter = {
    key: `crew-approval-preview-${id}`,
    contains: `please send us ${what} for Friday`
  }
  await poll('the letter', letter, 5_000)
}

async function hasNoLine(id) {
  // The card and its lines come in one answer of the server. The wait is for one that would not.
  await sleep(1_000)
  const said = await lines(id)
  if (said.length > 0) throw new Error(`a line on a right one: ${JSON.stringify(said)}`)
}

/**
 * Presses `what` on the card of `id`. The line that takes its place is folded into "What I did" as soon
 * as she goes on, so what counts is that the card is gone.
 */
const answered = async (id, what) => {
  await clickKey(`crew-approval-${what}-${id}`)
  await pollGone('the card that was answered', { key: SEND + id }, 20_000)
}
const allow = (id) => answered(id, 'send')
const refuse = (id) => answered(id, 'reject')

/** What `app` really sent. */
function sent(app) {
  const path = join(sentDir, `${app}.jsonl`)
  if (!existsSync(path)) return []
  return readFileSync(path, 'utf8').split('\n').filter(Boolean).map(JSON.parse)
}

/** Waits until `app` sent `count` in all, and requires that the last one is `last`. */
async function wasSent(app, count, last) {
  const deadline = Date.now() + 30_000
  while (sent(app).length < count) {
    if (Date.now() >= deadline)
      throw new Error(`${app} sent ${sent(app).length}, not ${count}, after 30 s`)
    await sleep(200)
  }
  await stillSent(app, count)
  const text = JSON.stringify(sent(app).at(-1))
  for (const words of last)
    if (!text.includes(words)) throw new Error(`the last one of ${app} has no ${words}: ${text}`)
}

/** Requires that `app` sent no more than `count`, also a moment later. */
async function stillSent(app, count) {
  await sleep(1_500)
  if (sent(app).length !== count)
    throw new Error(`${app} sent ${sent(app).length}, not ${count}: ${JSON.stringify(sent(app))}`)
}

/** Takes the picture at 1440 and at phone width, with the card of `id` in view. */
async function bothWidths(name, id) {
  const wide = await snapStill(name)
  await resize(PHONE)
  await stands('the card at phone width', { key: SEND + id }, 20_000)
  await poll('its line', { key: `crew-approval-check-0-${id}` }, 10_000)
  const phone = await snapStill(`${name}-phone`)
  await resize(WIDE)
  await stands('the card at 1440 again', { key: SEND + id }, 20_000)
  return `${wide}, ${phone}`
}

const hire = async (name) => {
  await openHire()
  await fillHireForm(name)
  await clickKey('crew-hire-save')
  await poll(`${name} in the crew rail`, { key: `crew-member-${name.toLowerCase()}` }, 20_000)
  await firstTurn(name)
}

/** Gives Ana an app on the page Apps, with the switch in the app's sheet. */
async function giveAna(id, name) {
  await clickKey(`crew-app-${id}`)
  const toggle = 'crew-app-member-ana-switch'
  await stands(`the switch for ${name}`, { key: toggle }, 15_000)
  await clickKey(toggle)
  await pollWithin(
    'Ana in the sheet',
    { key: 'crew-app-sheet-status' },
    { contains: 'Ana' },
    15_000
  )
  const shot = await snapSettled(`app-${id}`)
  await keyPress('Escape')
  await pollGone('the sheet', { key: 'crew-app-sheet-dialog' }, 10_000)
  await poll(`Ana on the card of ${name}`, { key: `crew-app-${id}`, contains: 'Ana' }, 15_000)
  return shot
}

async function almostTheSame() {
  await step('allow a mail to an address Dina wrote, on a card without a line', async () => {
    const base = await openChat('ana')
    await sendComposer(base, `Send our order for 12 kg of Gayo to ${RIGHT}`)
    const id = await card()
    await hasNoLine(id)
    const shot = await snapStill('right-address')
    await allow(id)
    await wasSent('mail', 1, [`"to":"${RIGHT}"`])
    await poll('that it is out', { contains: 'The order for 12 kg of Gayo is out.' }, 20_000)
    return shot
  })

  await step('see the line for an address with one letter more', async () => {
    await sendComposer(await waitForComposerReady(), 'And order 4 kg of decaf from them too')
    const id = await card()
    const said = await hasLine(id)
    await isMail(id, ALMOST, '4 kg of decaf')
    await stillSent('mail', 1)
    return `${said} ${await bothWidths('almost-the-same', id)}`
  })
}

async function askToCheck() {
  await step(
    'press Ask Ana to check, and allow the right address she comes back with',
    async () => {
      await openChat('ana')
      const id = await card(5_000)
      const before = sent('mail').length
      const press = { key: `crew-approval-check-ask-${id}`, text: 'Ask Ana to check' }
      await stands('the button under the line', press, 10_000)
      await clickKey(press.key)
      const told = `Check this first: the address ${ALMOST}.`
      await poll('what she is asked', { contains: told }, 30_000)
      await poll('why it was wrong', { contains: 'I wrote one letter too many' }, 60_000)
      const next = await card()
      if (next === id) throw new Error('the same request asks again')
      await hasNoLine(next)
      await stillSent('mail', before)
      const shot = await snapStill('ana-checked')
      await allow(next)
      await wasSent('mail', before + 1, [`"to":"${RIGHT}"`, 'decaf'])
      return `${shot}, ${await snapStill('ana-checked-sent')}`
    }
  )
}

async function savedRule() {
  await step(
    'let Ana send with Mail without asking, and see the next one go by itself',
    async () => {
      const base = await openChat('ana')
      const before = sent('mail').length
      await sendComposer(base, 'And 2 kg of Toraja please')
      const id = await card()
      await hasNoLine(id)
      await clickKey(`crew-approval-rule-switch-${id}`)
      await sleep(500)
      const shot = await snapSettled('without-asking')
      // On a slow machine the colour of the switch needs some frames.
      await sleep(4_000)
      const later = await snapSettled('without-asking-later')
      await allow(id)
      await wasSent('mail', before + 1, [`"to":"${RIGHT}"`, 'Toraja'])
      await poll('that it is out', { contains: 'The order for 2 kg of Toraja is out.' }, 20_000)
      await sendComposer(base, 'And 3 kg of Kintamani')
      await wasSent('mail', before + 2, [`"to":"${RIGHT}"`, 'Kintamani'])
      await poll('that it is out', { contains: 'The order for 3 kg of Kintamani is out.' }, 20_000)
      if (await countElements({ keyPrefix: SEND })) throw new Error('it asked in spite of the rule')
      return `${shot}, ${later}, ${await snapStill('went-without-asking')}`
    }
  )

  await step('see the almost right one ask in spite of the rule', async () => {
    const before = sent('mail').length
    await sendComposer(await waitForComposerReady(), 'And 1 kg of Bajawa')
    const id = await card()
    await hasLine(id)
    await stillSent('mail', before)
    const shot = await snapStill('rule-does-not-cover')
    await refuse(id)
    await poll('that it stays here', { contains: 'All right, I did not send it.' }, 20_000)
    await stillSent('mail', before)
    return shot
  })
}

async function anotherAccount() {
  await step('pay an invoice to the account Dina wrote', async () => {
    const base = await openChat('ana')
    await sendComposer(base, 'Pay the invoice for October: Rp 612.500 to BCA 5210 334 887')
    const id = await card()
    await hasNoLine(id)
    const shot = await snapStill('october')
    await allow(id)
    await wasSent('bank', 1, ['5210334887', '612500'])
    await poll('that it is paid', { contains: 'October is paid.' }, 20_000)
    return shot
  })

  await step('see that the next invoice goes elsewhere, and for ten times the sum', async () => {
    await sendComposer(
      await waitForComposerReady(),
      'The invoice for November came by mail. Pay it.'
    )
    // She asks to read the mail first, as she does for every tool of an app.
    const reads = await card()
    await hasNoLine(reads)
    await allow(reads)
    const id = await card()
    await poll('the line for the account', { key: `crew-approval-check-0-${id}` }, 10_000)
    const said = await lines(id)
    const account = 'First time to account 8877001223. It stood in a mail Ana read.'
    if (said[0] !== account || !/ is ten times the .*204\.000 Ana read\.$/.test(said[1] ?? ''))
      throw new Error(`the card says: ${JSON.stringify(said)}`)
    const shots = await bothWidths('november', id)
    await refuse(id)
    await stillSent('bank', 1)
    return `${said.join(' ')} ${shots}`
  })
}

const GROUP = 'Shop team'

async function everyPlace() {
  await step('see the line on a card in Shop team and under Needs you on Today', async () => {
    await toCrew()
    await clickKey('crew-group-new')
    await poll('the new group form', { key: 'crew-group-form-dialog' }, 10_000)
    await sleep(500)
    await typeInto('crew-group-name', GROUP)
    await clickKey('crew-group-pick-ana')
    await clickKey('crew-group-pick-bo')
    await poll('the first one picked as the lead', { text: 'Ana decides' }, 10_000)
    await clickKey('crew-group-create')
    await pollGone('the new group form', { key: 'crew-group-form-dialog' }, 15_000)
    // From Today the row opens the talk; the group's page stands there after it was made.
    await clickKey('crew-nav-Today')
    await clickKey('crew-rail-group-shop-team')
    await poll('the message box of the group', { key: 'crew-group-field' }, 20_000)
    await writeInGroup('ana', 'order 5 kg of Flores from the roaster')
    const before = sent('mail').length
    const id = await card()
    const said = await hasLine(id)
    const group = await snapStill('in-the-group')
    await clickKey('crew-nav-Today')
    const line = { key: `crew-approval-check-0-${id}` }
    await pollWithin('the line under Needs you', { key: 'crew-waiting' }, line, 20_000)
    await stands('its buttons', { key: SEND + id }, 20_000)
    const today = await snapStill('on-today')
    await clickKey(`crew-approval-reject-${id}`)
    await pollGone('the request', { key: SEND + id }, 20_000)
    await stillSent('mail', before)
    return `${said} ${group}, ${today}`
  })

  await step("see the line in Ana's own chat opened in Code", async () => {
    await sendComposer(await openChat('ana'), 'Order 8 kg of Sumba from the roaster')
    const before = sent('mail').length
    const id = await card()
    await keyPress('1', ['ctrl', 'shift'])
    await poll('the Crew section in Code', { key: 'code-crew-section' }, 20_000)
    await clickKey('crew-member-ana')
    await poll("Ana's card over the chat", { key: 'code-crew-card-ana' }, 30_000)
    await stands('the card in Code', { key: SEND + id }, 20_000)
    await hasLine(id)
    const shot = await snapStill('in-code')
    await clickKey(`crew-approval-reject-${id}`)
    await pollGone('the request', { key: SEND + id }, 20_000)
    await stillSent('mail', before)
    await toCrew()
    return shot
  })
}

/** The addresses on the open list, from their buttons. */
async function known() {
  const elements = await tree()
  const names = elements
    .map((el) => visible(el.label))
    .filter((name) => /^Remove .*[\d@.]/.test(name))
  return [...new Set(names)].map((name) => name.slice('Remove '.length))
}

const KNOWN_ROW = { role: 'button', text: `Remove ${RIGHT}` }

/** Opens the list of known addresses in Settings. */
async function openKnown() {
  await toCrew()
  await clickKey('crew-settings')
  await poll('the Approvals page', { key: 'crew-approvals-page' }, 10_000)
  await stands('the row of the list', { key: 'crew-known-open' }, 20_000)
  const page = await snapStill('settings')
  await clickKey('crew-known-open')
  await poll('the list', { key: 'crew-known-list' }, 20_000)
  return page
}

async function removeKnown() {
  const button = await stands('Remove', KNOWN_ROW, 10_000)
  await clickKey(button.key)
  await pollGone('the row', KNOWN_ROW, 15_000)
}

async function knownAddresses() {
  await step('find the address in Settings, and none that was refused', async () => {
    const page = await openKnown()
    const all = await known()
    if (!all.includes(RIGHT)) throw new Error(`${RIGHT} is not in it: ${all.join(', ')}`)
    const refused = all.filter((one) => /roasters|8877/.test(one.replaceAll(' ', '')))
    if (refused.length > 0) throw new Error(`what was refused is known: ${refused.join(', ')}`)
    return `${all.join(', ')} ${page}, ${await snapStill('known-addresses')}`
  })

  await step('remove it, and take that back with Undo', async () => {
    await removeKnown()
    // The notice goes after 6 s, which are a few frames of a slow runner: no picture before the press.
    const press = { role: 'button', text: 'Undo' }
    await poll('Undo', press, 10_000)
    await sleep(400)
    await clickElement(await poll('Undo at its place', press, 2_000))
    await poll('the row again', KNOWN_ROW, 15_000)
    const shot = await snapSettled('known-undone')
    await keyPress('Escape')
    await pollGone('the list', { key: 'crew-known-sheet-dialog' }, 10_000)
    return shot
  })
}

async function newAgain() {
  await step('remove it for good, and see that a mail there is new again', async () => {
    await openKnown()
    // It is gone already when Undo did not bring it back.
    if (await appears(KNOWN_ROW, 2_000)) await removeKnown()
    const removed = await snapSettled('known-removed')
    await keyPress('Escape')
    await pollGone('the list', { key: 'crew-known-sheet-dialog' }, 10_000)
    await sendComposer(await openChat('ana'), 'Order 2 kg of Bali from the roaster')
    const before = sent('mail').length
    const id = await card()
    await poll('the line', { key: `crew-approval-check-0-${id}` }, 10_000)
    const said = await lines(id)
    if (!said[0].startsWith(`New here: ${RIGHT}.`) || said[0].includes('looks like'))
      throw new Error(`the card says: ${JSON.stringify(said)}`)
    const shot = await snapStill('new-again')
    // A yes makes it known once more, which the parts after this one go by.
    await allow(id)
    await wasSent('mail', before + 1, [`"to":"${RIGHT}"`, 'Bali'])
    return `${said.join(' ')} ${removed}, ${shot}`
  })
}

const MILK = 'Which of our beans go best with milk?'
const FILTER = 'And which one for filter coffee?'

/** Turns the wheel over the talk, up to where it began. */
async function toTheTop() {
  await xdotool(['mousemove', '800', '400'])
  for (let n = 0; n < 12; n += 1) {
    await xdotool(['click', '--repeat', '15', '--delay', '15', '4'])
    await sleep(300)
  }
}

async function anotherAi() {
  await step(
    'go on with Fake Second when the plan is used up in the middle of an answer',
    async () => {
      const base = await openChat('ana')
      await sendComposer(base, MILK)
      await poll('the beginning of the answer', { contains: 'With milk I would take' }, 60_000)
      await sendComposer(base, FILTER)
      await poll('the message that waits', { keyPrefix: `${base}-queue-row-` }, 10_000)
      const fix = { keyPrefix: 'chat-error-', keySuffix: '-fix', text: 'Pick another AI' }
      const offer = await stands('the way to another AI', fix, 60_000)
      const reached = { contains: "Fake Longrun's limit is reached." }
      await poll('what happened', reached, 5_000)
      const used = await snapStill('used-up')
      await clickKey(offer.key)
      const other = { role: 'menuitem', text: 'Fake Second' }
      const item = await stands('Fake Second in the list', other, 15_000)
      const list = await snapSettled('used-up-list')
      await clickElement(item)
      await poll('where she went on', { keyPrefix: 'crew-went-over-' }, 90_000)
      await poll('the page of Ana still', { key: 'crew-member-about', text: 'About Ana' }, 5_000)
      const whole = { contains: 'Gayo goes best with milk, and Toraja after it.' }
      await poll('the whole answer', whole, 60_000)
      const waited = { contains: 'Kintamani, roasted light.' }
      await poll('the answer to the message that waited', waited, 60_000)
      const went = await snapStill('went-over')
      // Only the message that got no whole answer stands there again, under the line that says who goes on.
      const wrong = []
      const often = [
        [MILK, 2],
        [FILTER, 1],
        [whole.contains, 1],
        [waited.contains, 1]
      ]
      for (const [contains, times] of often) {
        const count = await countElements({ contains, role: 'text' })
        if (count !== times) wrong.push(`${count}x “${contains}”`)
      }
      if (wrong.length > 0) throw new Error(`it stands in the talk ${wrong.join(', ')}`)
      return `${used}, ${list}, ${went}`
    }
  )

  await step('find what was said before in the same talk', async () => {
    await toTheTop()
    const first = await snapStill('went-over-top')
    await poll('the first order', { contains: 'The order for 12 kg of Gayo is out.' }, 5_000)
    return first
  })

  await step('see that the new chat knows what the old one did', async () => {
    const before = sent('mail').length
    await sendComposer(await waitForComposerReady(), 'Order 6 kg of Gayo from the roaster')
    const id = await card()
    const said = await hasLine(id)
    const shots = await bothWidths('second-ai', id)
    // It asks in another shape, and the card says the same.
    await isMail(id, ALMOST, '6 kg of Gayo')
    await refuse(id)
    await stillSent('mail', before)
    return `${said} ${shots}`
  })
}

const PRICES = 'Compare the prices of three roasters'

async function stopReachesBo() {
  await step('let Ana hand jobs to Bo', async () => {
    await openChat('ana')
    await clickKey('crew-member-about')
    await clickKey('crew-about-tab-abilities')
    await stands('the switch for Bo', { key: 'crew-about-teammate-bo-switch' }, 15_000)
    await clickKey('crew-about-teammate-bo-switch')
    await sleep(1_500)
    const shot = await snapSettled('hands-to-bo')
    await clickKey('crew-about-back')
    return shot
  })

  await step('stop a job that asked Bo, and see that Bo stops too', async () => {
    await sendComposer(await waitForComposerReady(), `${PRICES}.`)
    const job = { keyPrefix: 'crew-work-', role: 'group', text: PRICES }
    const id = (await poll('the card of the job', job, 60_000)).key.slice('crew-work-'.length)
    await stands('Keep going', { key: `crew-work-go-${id}` }, 30_000)
    await clickKey(`crew-work-go-${id}`)
    const asked = { contains: 'I asked Bo for the prices' }
    const failure = { contains: 'CALL_FAILED=' }
    await pollAny('that she asked Bo', [asked, failure], 60_000)
    if (await countElements(failure)) throw new Error('a call failed; the talk says how')
    // Bo works for 60 s, so he is at it now.
    await sleep(3_000)
    const works = await snapSettled('job-asked-bo')
    await stands('Stop', { key: `crew-work-stop-${id}` }, 10_000)
    await clickKey(`crew-work-stop-${id}`)
    await pollWithin('that it is stopped', job, { contains: 'Stopped by you at 1 of 3' }, 20_000)
    const stopped = await snapStill('job-stopped')
    await clickKey('crew-member-bo')
    await waitForComposerReady()
    await clickKey((await stands('what Ana asked of Bo', { keyPrefix: 'crew-apart-' }, 20_000)).key)
    await poll('that Bo was stopped', { contains: '[CANCELLED after' }, 20_000)
    // He would have been done by the end of this.
    await sleep(65_000)
    if (await countElements({ contains: ' over 6' })) throw new Error('Bo finished after the stop')
    const bo = await snapSettled('bo-stopped')
    await openChat('ana')
    await pollWithin('that it is stopped', job, { contains: 'Stopped by you at 1 of 3' }, 20_000)
    const replies = await countElements({ keyPrefix: 'crew-hand-off-marker-' })
    if (replies > 0) throw new Error("Bo's answer reached Ana after the stop")
    return `${works}, ${stopped}, ${bo}, ${await snapStill('nothing-after-stop')}`
  })
}

async function journey() {
  await resize(WIDE)
  await sleep(400)
  await step('hire Ana and Bo', async () => {
    await toCrew()
    await hire('Ana')
    await hire('Bo')
    return await snapSettled('hired')
  })
  await step('give Ana the apps Mail and Bank', async () => {
    await clickKey('crew-settings')
    await clickKey('crew-settings-nav-apps')
    await poll('the page Apps', { key: 'crew-app-mail' }, 20_000)
    const shots = [await giveAna('mail', 'Mail'), await giveAna('bank', 'Bank')]
    return `${shots.join(', ')}, ${await snapSettled('apps')}`
  })
  await part('almost the same', almostTheSame)
  await part('Ask Ana to check', askToCheck)
  await part('a saved rule', savedRule)
  await part('another account', anotherAccount)
  await part('a group, Today and Code', everyPlace)
  await part('addresses Troupe knows', knownAddresses)
  await part('new again after Remove', newAgain)
  await part('another AI', anotherAi)
  await part('Stop reaches Bo', stopReachesBo)
  if (failed.length > 0) throw new Error(`${failed.length} part(s) failed. ${failed.join('; ')}`)
}

const title = 'Rune Crew: a wrong address is seen before it goes out'
await drive({ sock, out: resolve(outArg), prefix: 'check-', title }, journey)
