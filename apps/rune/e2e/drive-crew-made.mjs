#!/usr/bin/env node
/**
 * What a teammate made is there to see, to open and to keep, and a picture that is swapped before the
 * yes never goes out unseen. Driven through Rune's automation socket.
 *
 *   E2E_MADE=<dir> E2E_SERVER_DIR=<dir> E2E_COUNTER_PORT=<n> \
 *     node apps/rune/e2e/drive-crew-made.mjs <driver.sock> <out-dir>
 *
 * The runner starts a server of its own for it, with two AIs (E2E_SECOND_AGENT=1) and the app Posts
 * (`posts-app.ts`), and a fresh app. In E2E_MADE it keeps what leaves the app: `sent/` what was posted,
 * `saved/` the copies (`fake-portal.py` is the window that asks where), and `opened`, the addresses that
 * went to the browser. The app reaches the server as another device does, so nothing here opens in an
 * app of the computer. The scripted turns are in tests/e2e/fake-made-turns.ts and go by words of the
 * message. A part that fails is told of, and the next one still runs. Pictures are `made-NN-name.png`;
 * the summary is `made-summary.md`.
 */

import { createHash } from 'node:crypto'
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync
} from 'node:fs'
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
  groupAtRest,
  keyPress,
  log,
  openHire,
  poll,
  pollAny,
  pollGone,
  pollWithin,
  resizeWindow,
  restartApp,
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
import { countWhoAsks, heldAtHome, hostile, tryToGetOut } from './made-web.mjs'

const [sock, outArg] = process.argv.slice(2)
const { E2E_MADE: made, E2E_SERVER_DIR: serverDir, E2E_COUNTER_PORT: counterPort } = process.env
if (!sock || !outArg || !made || !serverDir || !counterPort) {
  console.error(
    'usage: E2E_MADE=<dir> E2E_SERVER_DIR=<dir> E2E_COUNTER_PORT=<n> drive-crew-made.mjs <driver.sock> <out-dir>'
  )
  process.exit(2)
}

const WIDE = [1440, 900]
const PHONE = [390, 844]
const { stateDir } = JSON.parse(readFileSync(join(serverDir, 'fixture-ready'), 'utf8'))
const home = (member) => join(stateDir, 'crew', member)
const failed = []
let width = WIDE[0]

async function resize(size) {
  await resizeWindow(...size)
  width = size[0]
}

/** Waits for an element that is inside the window from left to right and stays where it is. */
async function stands(description, match, timeoutMs = 20_000) {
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

const press = async (description, match) => clickKey((await stands(description, match)).key)

/** Keeps what was on screen when a part failed. The next one would write over it. */
function keepTree() {
  const path = join(resolve(outArg), 'failure-made-elements.txt')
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
    rmSync(join(made, 'saved/say-no'), { force: true })
    // A file or a menu that is still open would take the presses of the next part.
    for (let n = 0; n < 4; n += 1) await keyPress('Escape').catch(() => {})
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

const ask = async (member, words) => sendComposer(await openChat(member), words)

const SEND = 'crew-approval-send-'

async function refuseAll() {
  await clickKey('crew-nav-Today')
  for (let n = 0; n < 5; n += 1) {
    if (!(await appears({ keyPrefix: SEND }, 2_000))) return
    const id = (await stands('a request', { keyPrefix: SEND })).key.slice(SEND.length)
    await clickKey(`crew-approval-reject-${id}`)
    await pollGone('that request', { key: SEND + id }, 15_000)
  }
}

/** Shoots what is on screen at 1440 and at phone width, where `match` has to stand too. */
async function bothWidths(name, match) {
  const wide = await snapStill(name)
  await resize(PHONE)
  await stands(`${name} at phone width`, match)
  const phone = await snapStill(`${name}-phone`)
  await resize(WIDE)
  await stands(`${name} at 1440 again`, match)
  return `${wide}, ${phone}`
}

const hash = (path) => createHash('sha256').update(readFileSync(path)).digest('hex')

// ---- The rows of files

const ROW = 'crew-made-row-'

/** The button of a row, by what it does and the name of the file. */
const button = (what, name) => ({ keyPrefix: ROW, keySuffix: '-press', text: `${what}: ${name}` })

/** Waits for the row whose button says `what` of `name`, and gives its key. */
async function row(what, name, timeoutMs = 60_000) {
  const failure = { contains: 'CALL_FAILED=' }
  const found = await pollAny(`${what}: ${name}`, [button(what, name), failure], timeoutMs)
  if (!found.key?.startsWith(ROW)) throw new Error(`a call failed: ${visible(found.text)}`)
  return found.key.slice(0, -'-press'.length)
}

/** Requires that the row `key` is 64 high and says `words` in its second line. */
async function says(key, words) {
  await pollWithin(`“${words}” in a row`, { key }, { text: words }, 20_000)
  const { rect } = await poll('the row', { key }, 2_000)
  if (Math.abs(rect[3] - 64) > 0.6) throw new Error(`the row is ${rect[3]} high and not 64`)
}

const hasPicture = (key) => poll('its small picture', { key: `${key}-picture` }, 30_000)

const closeViewer = async () => {
  await clickKey('crew-viewer-close')
  await pollGone('the open file', { key: 'crew-viewer' }, 10_000)
}

/** Turns the wheel over the talk until the row `key` is where it can be pressed, or no further. */
async function intoView(key) {
  let last = null
  for (;;) {
    const [, y] = (await poll('the row', { key }, 10_000)).rect
    if ((y > 80 && y < 690) || y === last) return
    last = y
    await xdotool(['mousemove', '800', '400'])
    await xdotool(['click', '--repeat', '3', '--delay', '20', y <= 80 ? '4' : '5'])
    await sleep(700)
  }
}

/** Opens the file of a row in the viewer, and waits until it is drawn. */
async function openRow(key) {
  await intoView(key)
  await clickKey(`${key}-press`)
  await poll('the viewer', { key: 'crew-viewer' }, 10_000)
  await pollGone('the wait for the file', { key: 'crew-viewer-coming' }, 30_000)
}

/** Waits for the copy of `name`, and requires that it has the very bytes of `original`. */
async function saved(name, original) {
  const copy = join(made, 'saved', name)
  const deadline = Date.now() + 20_000
  while (!existsSync(copy) || hash(copy) !== hash(original)) {
    const no = findElement(await tree(), { contains: 'The file was not saved' })
    if (no) throw new Error(`the app says that ${name} was not saved`)
    if (Date.now() >= deadline)
      throw new Error(
        existsSync(copy) ? `the copy of ${name} is another file` : `no copy of ${name}`
      )
    await sleep(200)
  }
  rmSync(copy)
}

/** Presses "Save a copy" in the "⋯" of a row. */
async function saveFromMenu(key) {
  await press('the menu of the row', { key: `${key}-more` })
  await clickElement(await stands('Save a copy', { role: 'menuitem', text: 'Save a copy' }))
}

const INVOICE = 'invoice-kopi-senja.pdf'

async function invoice() {
  let first = ''
  await step('ask Bima for an invoice and find it under his answer', async () => {
    await ask('bima', 'Make the invoice for Kopi Senja')
    first = await row('Open', INVOICE)
    // Where it stands from the moment it is there, and when its picture came.
    const tops = []
    const since = Date.now()
    while (Date.now() - since < 2_500) {
      const elements = await tree()
      const top = findElement(elements, { key: first })?.rect[1]
      const picture = findElement(elements, { key: `${first}-picture` }) ? ' with picture' : ''
      const now = `${Math.round(top)}${picture}`
      if (tops.at(-1)?.now !== now) tops.push({ now, ms: Date.now() - since })
      await sleep(50)
    }
    await hasPicture(first)
    await says(first, 'PDF')
    const after = (await poll('the row', { key: first }, 2_000)).rect
    if ((await countElements({ keyPrefix: ROW, keySuffix: '-press' })) !== 1)
      throw new Error('there is more than one row')
    const shots = await bothWidths('invoice', { key: first })
    return `the row is ${after[2]} x ${after[3]}, its top: ${tops.map(({ now, ms }) => `${now} (${ms} ms)`).join(', ')}. ${shots}`
  })

  await step('press Open and read it over the talk', async () => {
    const began = Date.now()
    await openRow(first)
    const took = Date.now() - began
    await poll('its name', { key: 'crew-viewer-name', text: INVOICE }, 5_000)
    const under = await poll(
      'who made it',
      { key: 'crew-viewer-under', contains: 'Bima · today' },
      5_000
    )
    const shots = await bothWidths('invoice-open', { key: 'crew-viewer-close' })
    return `there after ${took} ms, “${visible(under.text)}” ${shots}`
  })

  await step('save a copy from the open file and from the menu of its row', async () => {
    await clickKey('crew-viewer-save')
    await saved(INVOICE, join(home('bima'), INVOICE))
    await closeViewer()
    await press('the menu of the row', { key: `${first}-more` })
    await stands('the menu', { role: 'menuitem', text: 'Save a copy' })
    const menu = await snapSettled('invoice-menu')
    await clickElement(await poll('Save a copy', { role: 'menuitem', text: 'Save a copy' }, 5_000))
    await saved(INVOICE, join(home('bima'), INVOICE))
    // Whoever closes the window that asks where to keep it changed their mind, and nothing is wrong.
    writeFileSync(join(made, 'saved/say-no'), '')
    await saveFromMenu(first)
    const error = await appears({ contains: 'The file was not saved' }, 3_000)
    rmSync(join(made, 'saved/say-no'))
    if (error) throw new Error('closing the window is told as an error')
    if (existsSync(join(made, 'saved', INVOICE))) throw new Error('it was saved after a no')
    return menu
  })

  await step('let him change it, and see it said in both rows', async () => {
    await ask('bima', 'Put our new address on it')
    const old = await row('Open the new one', INVOICE)
    if (old !== first) throw new Error('another row says that it was changed')
    await says(old, 'Bima changed it later.')
    const next = await row('Open', INVOICE)
    await hasPicture(next)
    await says(next, 'PDF · changed')
    return await bothWidths('invoice-changed', { key: next })
  })

  await step('have it open while he changes it, and press Show the new one', async () => {
    const newest = await row('Open', INVOICE)
    await ask('bima', 'Give them ten percent off')
    await openRow(newest)
    await poll('that it changed', { key: 'crew-viewer-changed' }, 60_000)
    await poll('in words', { contains: 'This file has changed since you opened it.' }, 5_000)
    const note = await bothWidths('invoice-changed-open', { key: 'crew-viewer-show-new' })
    await clickKey('crew-viewer-show-new')
    await pollGone('the note', { key: 'crew-viewer-changed' }, 20_000)
    await pollGone('the wait for the file', { key: 'crew-viewer-coming' }, 30_000)
    const now = await snapStill('invoice-new-one')
    await closeViewer()
    return `${note}, ${now}`
  })

  await step('let him give it another name', async () => {
    await ask('bima', 'Call the file invoice-114 please')
    const renamed = await row('Open', 'invoice-114.pdf')
    await poll('what it was called', { text: `was ${INVOICE}` }, 20_000)
    const shot = await snapStill('invoice-renamed')
    await openRow(renamed)
    await closeViewer()
    return shot
  })

  await step('press Open on a file that is gone', async () => {
    const last = await row('Open', 'invoice-114.pdf')
    rmSync(join(home('bima'), 'invoice-114.pdf'))
    await openRow(last)
    const why = await poll('why it is not shown', { key: 'crew-viewer-why' }, 20_000)
    const shot = await snapSettled('invoice-gone-open')
    await closeViewer()
    const gone = "It is not in Bima's folder any more."
    await pollWithin('that it is gone, in the row', { key: last }, { text: gone }, 20_000)
    return `“${visible(why.text)}” ${shot}, ${await bothWidths('invoice-gone', { key: last })}`
  })
}

// ---- Pictures, a folder, a table

/** The picture viewer, once its picture is there. */
async function largePicture(name) {
  await poll('the picture viewer', { key: 'image-lightbox-dialog' }, 15_000)
  await pollGone('the wait for the picture', { key: 'crew-viewer-picture-coming' }, 20_000)
  const shot = await snapStill(name)
  await keyPress('Escape')
  await pollGone('the picture viewer', { key: 'image-lightbox-dialog' }, 10_000)
  return shot
}

async function pictures() {
  await step('see three labels in three rows and open one', async () => {
    await ask('bima', 'Draw three labels')
    const keys = []
    for (const bean of ['gayo', 'toraja', 'bajawa'])
      keys.push(await row('Open', `label-${bean}.png`))
    for (const key of keys) {
      await hasPicture(key)
      await says(key, 'Picture')
    }
    const tops = []
    for (const key of keys) tops.push((await poll('a row', { key }, 2_000)).rect[1])
    if (!(tops[0] < tops[1] && tops[1] < tops[2]))
      throw new Error(`the rows are not in the order of the answer: ${tops.join(', ')}`)
    const shots = await bothWidths('labels', { key: keys[2] })
    await clickKey(`${keys[1]}-press`)
    return `${shots}, ${await largePicture('label-open')}`
  })

  await step('see eleven labels as one folder, and open one of its files', async () => {
    await ask('bima', 'And a label for every bean we have')
    const folder = await row('Open', 'labels-november')
    await says(folder, '11 files')
    const shot = await snapStill('folder')
    await clickKey(`${folder}-press`)
    await poll('the list of the folder', { key: 'crew-made-files' }, 15_000)
    const inside = { keyPrefix: `${folder}-`, keySuffix: '-press', contains: '.png' }
    await poll('its files', inside, 20_000)
    const count = await countElements(inside)
    if (count !== 11) throw new Error(`the list has ${count} files`)
    await hasPicture((await poll('a file', inside, 2_000)).key.slice(0, -'-press'.length))
    const list = await bothWidths('folder-list', inside)
    await clickKey((await stands('a file', inside)).key)
    const open = await largePicture('folder-file-open')
    await poll('the list still', { key: 'crew-made-files' }, 5_000)
    await keyPress('Escape')
    await pollGone('the list', { key: 'crew-made-files' }, 10_000)
    return `${shot}, ${list}, ${open}`
  })

  await step('read a table, and keep the workbook that nothing here shows', async () => {
    await ask('bima', 'What did we sell in November?')
    const table = await row('Open', 'sales-november.csv')
    const book = await row('Save a copy', 'sales-november.xlsx')
    await says(table, 'Table')
    await says(book, 'Table')
    const rows = await bothWidths('sales', { key: book })
    await clickKey(`${book}-press`)
    await saved('sales-november.xlsx', join(home('bima'), 'sales-november.xlsx'))
    await openRow(table)
    await poll('the head of the table', { key: 'crew-viewer-table-head' }, 15_000)
    // The comma is inside of quotes, so it is no column of its own.
    await pollWithin('a cell', { key: 'crew-viewer-table' }, { text: 'Gayo, 250 g' }, 10_000)
    const rest = await poll('what is not shown', { contains: 'Save a copy to see all 4,1' }, 10_000)
    const open = await bothWidths('table', { key: 'crew-viewer-close' })
    await closeViewer()
    return `“${visible(rest.text)}” ${rows}, ${open}`
  })
}

// ---- Groups

async function newGroup(name, id, keepsToItself) {
  await toCrew()
  await clickKey('crew-group-new')
  await poll('the new group form', { key: 'crew-group-form-dialog' }, 10_000)
  await sleep(500)
  await typeInto('crew-group-name', name)
  await clickKey('crew-group-pick-bima')
  await clickKey('crew-group-pick-raka')
  await poll('the first one picked as the lead', { text: 'Bima decides' }, 10_000)
  await clickKey('crew-group-create')
  await pollGone('the new group form', { key: 'crew-group-form-dialog' }, 15_000)
  await poll(`${name} in the rail`, { key: `crew-rail-group-${id}` }, 15_000)
  if (keepsToItself) {
    await clickKey(`crew-rail-group-${id}`)
    await clickKey('crew-group-about')
    await press('the switch for their own chats', { key: 'crew-group-told' })
    await sleep(1_500)
  }
  // From Today the row opens the talk; the group's page stands there after it was made.
  await clickKey('crew-nav-Today')
  await clickKey(`crew-rail-group-${id}`)
  await poll('the message box of the group', { key: 'crew-group-field' }, 20_000)
}

async function groups() {
  await step('see what Raka made in a group, in Simple and in Detailed', async () => {
    await newGroup('Shop team', 'shop-team', false)
    await writeInGroup('bima', '[HANDOFF:raka:Write down our opening hours]')
    await poll('the hand-off, done', { contains: 'E2E hand-off, Done' }, 120_000)
    await groupAtRest()
    const file = 'opening-hours.txt'
    const simple = await row('Open', file)
    const words = findElement(await tree(), { text: 'Text · from Raka' })
      ? 'under Bima, from Raka'
      : 'under Raka'
    const shots = await bothWidths('group-simple', { key: simple })
    await openRow(simple)
    await poll('what is in it', { contains: 'Monday to Saturday: 8 to 21' }, 10_000)
    const text = await snapStill('group-text-open')
    await closeViewer()
    await clickKey('crew-mode/1')
    const detailed = await row('Open', file)
    const count = await countElements(button('Open', file))
    const shot = await snapStill('group-detailed')
    await clickKey('crew-mode/0')
    if (count !== 1) throw new Error(`Detailed has ${count} rows for one file`)
    await poll('the row', { key: detailed }, 10_000)
    return `Simple has it ${words}. ${shots}, ${text}, ${shot}`
  })

  await step('make a file in a group that keeps to itself, and find it nowhere else', async () => {
    await newGroup('Family', 'family', true)
    await writeInGroup('bima', 'Write down who works on Sunday')
    const key = await row('Open', 'sunday.txt')
    await groupAtRest()
    const shot = await snapStill('group-private')
    await openRow(key)
    await poll('what is in it', { contains: 'Sunday: Dewi and Tono' }, 10_000)
    await closeViewer()
    await openChat('bima')
    await sleep(2_000)
    // Shop team may have its lines here. Only Family keeps to itself.
    const signs = [
      { keyPrefix: ROW, contains: 'sunday.txt' },
      { keyPrefix: 'crew-group-run-', contains: 'Family' },
      { keyPrefix: 'crew-marker-open-', contains: 'Family' }
    ]
    const elements = await tree()
    const found = signs.find((sign) => findElement(elements, sign))
    if (found) throw new Error(`Bima's own chat tells of it: ${JSON.stringify(found)}`)
    return shot
  })
}

// ---- Posts

/** What Posts noted in `file`. */
function noted(file) {
  const path = join(made, 'sent', file)
  if (!existsSync(path)) return []
  return readFileSync(path, 'utf8').split('\n').filter(Boolean).map(JSON.parse)
}

/** Waits until Posts noted `count` lines in `file`, and gives the last one. */
async function notes(file, count) {
  const deadline = Date.now() + 40_000
  while (noted(file).length < count) {
    if (Date.now() >= deadline)
      throw new Error(`${file} of Posts has ${noted(file).length} lines, not ${count}, after 40 s`)
    await sleep(100)
  }
  return noted(file).at(-1)
}

/** Requires that no call reached Posts after the first `count`, also a moment later. */
async function stillAsked(count) {
  await sleep(2_500)
  const now = noted('asked.jsonl').length
  if (now !== count) throw new Error(`Posts was called ${now} times and not ${count}`)
}

/** Waits for the card of a post with its picture and `caption`, and gives the id of its request. */
async function card(caption) {
  const failure = { contains: 'CALL_FAILED=' }
  await pollAny('the card of a post', [{ keyPrefix: SEND }, failure], 60_000)
  if (await countElements(failure))
    throw new Error('a call failed; the answer in the talk says how')
  const id = (await stands('the card', { keyPrefix: SEND })).key.slice(SEND.length)
  await poll('the picture on the card', { key: `crew-approval-picture-shown-${id}` }, 30_000)
  await poll('the words on the card', { contains: caption }, 5_000)
  return id
}

/** The label of the yes, which says "anyway" for what the card can't show. */
const yesOf = async (id) => {
  const yes = await poll('the yes', { key: SEND + id }, 5_000)
  return visible(yes.label ?? yes.text)
}

const allow = async (id) => {
  await clickKey(SEND + id)
  await pollGone('the card that was answered', { key: SEND + id }, 20_000)
}

/** Puts another picture where the file `name` of `member` is. */
const swap = (member, name) =>
  copyFileSync(join(home(member), '.spare', name), join(home(member), name))

const NEW = 'The picture was changed after it came here. This is the new one.'
const AFTER = 'The picture was changed after you said yes. Check the post.'

async function posts() {
  let id = ''
  let calls = 0
  await step(
    'see the picture of a post on its card, in the talk, on Today and in Code',
    async () => {
      calls = noted('asked.jsonl').length
      await ask('bima', 'Post the November label')
      id = await card('Our November label is here.')
      const yes = await yesOf(id)
      if (/anyway/i.test(yes)) throw new Error(`the yes says “${yes}” to a picture that is there`)
      const shown = { key: `crew-approval-picture-shown-${id}` }
      const talk = await bothWidths('post', shown)
      await clickKey(`crew-approval-picture-open-${id}`)
      const large = await largePicture('post-picture-open')
      await poll('the card still', shown, 10_000)
      await clickKey('crew-nav-Today')
      await stands('the picture on Today', shown)
      const today = await snapStill('post-today')
      await keyPress('1', ['ctrl', 'shift'])
      await poll('the Crew section in Code', { key: 'code-crew-section' }, 20_000)
      await clickKey('crew-member-bima')
      await poll("Bima's card over the chat", { key: 'code-crew-card-bima' }, 30_000)
      await stands('the picture in Code', shown)
      const code = await snapStill('post-code')
      await toCrew()
      await stillAsked(calls)
      return `“${yes}” ${talk}, ${large}, ${today}, ${code}`
    }
  )

  await step('swap the picture before the yes: the yes does not count', async () => {
    await openChat('bima')
    await card('Our November label is here.')
    swap('bima', 'november.png')
    await clickKey(SEND + id)
    await poll('that this is the new one', { contains: NEW }, 20_000)
    await poll('the new picture', { key: `crew-approval-picture-shown-${id}` }, 20_000)
    await stillAsked(calls)
    if (!findElement(await tree(), { key: SEND + id })) throw new Error('the card went away')
    return await bothWidths('post-swapped', { key: SEND + id })
  })

  await step('look at the new one and say yes: it goes out as it was seen', async () => {
    const seen = hash(join(home('bima'), 'november.png'))
    await allow(id)
    const post = await notes('posts.jsonl', noted('posts.jsonl').length + 1)
    if (post.sha256 !== seen) throw new Error('another picture went out than the one on the card')
    await poll('that it is out', { contains: 'The November label is out.' }, 20_000)
    if (noted('asked.jsonl').length !== calls + 1) throw new Error('Posts was called twice')
    if (await countElements({ contains: AFTER })) throw new Error('it says that it changed later')
    return await snapStill('post-out')
  })

  await step('swap the picture after the yes, and be told of it', async () => {
    await ask('bima', 'Post the December label')
    const next = await card('Our December label is here.')
    const seen = hash(join(home('bima'), 'december.png'))
    const [asked, out] = [noted('asked.jsonl').length + 1, noted('posts.jsonl').length + 1]
    await allow(next)
    // Posts has the call now and looks at the file a moment later. Nobody can stop that.
    await notes('asked.jsonl', asked)
    swap('bima', 'december.png')
    const post = await notes('posts.jsonl', out)
    if (post.sha256 === seen) throw new Error('the swap came too late to show anything')
    await poll('that it changed after the yes', { contains: AFTER }, 30_000)
    return await bothWidths('post-changed-after', { contains: AFTER })
  })

  await step('refuse a post, and see the new words marked in the next one', async () => {
    const asked = noted('asked.jsonl').length
    await ask('bima', 'Post that the second shop opens')
    const first = await card('Come by for a free cup.')
    await clickKey(`crew-approval-reject-${first}`)
    await pollGone('the card that was answered', { key: SEND + first }, 20_000)
    await poll('that he left it', { contains: 'All right, I did not post it.' }, 20_000)
    await stillAsked(asked)
    await sendComposer(await waitForComposerReady(), 'Say which day it is')
    const next = await card('4 December')
    const line = await poll('how much is new', { key: `crew-approval-changed-${next}` }, 10_000)
    const shots = await bothWidths('post-new-words', { key: SEND + next })
    await allow(next)
    const post = await notes('posts.jsonl', noted('posts.jsonl').length + 1)
    if (!post.caption.includes('4 December')) throw new Error('other words went out')
    return `“${visible(line.text)}” ${shots}`
  })
}

async function likeCodex() {
  await step("see the same on a card that is asked for in Codex's shape", async () => {
    await ask('raka', 'Post our opening hours with a picture')
    const id = await card('We are open from 8 to 21.')
    const yes = await yesOf(id)
    if (/anyway/i.test(yes)) throw new Error(`the yes says “${yes}” to a picture that is there`)
    const shots = await bothWidths('codex-post', { key: `crew-approval-picture-shown-${id}` })
    const asked = noted('asked.jsonl').length
    swap('raka', 'hours.png')
    await clickKey(SEND + id)
    await poll('that this is the new one', { contains: NEW }, 20_000)
    await poll('the new picture', { key: `crew-approval-picture-shown-${id}` }, 20_000)
    await stillAsked(asked)
    const swapped = await snapStill('codex-post-swapped')
    const seen = hash(join(home('raka'), 'hours.png'))
    await allow(id)
    const post = await notes('posts.jsonl', noted('posts.jsonl').length + 1)
    if (post.sha256 !== seen) throw new Error('another picture went out than the one on the card')
    await poll('that it is out', { contains: 'The hours are out.' }, 20_000)
    return `“${yes}” ${shots}, ${swapped}`
  })
}

// ---- A folder of the person

const FOLDER = 'Invoices 2026'

/** Goes into the folder `name` of the list, which scrolls. */
async function intoFolder(name) {
  await pollGone('the wait for the list', { key: 'picker-loading' }, 15_000)
  const entry = { keyPrefix: 'picker-entry', role: 'button', text: name }
  for (let turns = 0; turns < 40; turns += 1) {
    const [found, list] = [
      await poll(`the folder ${name}`, entry, 15_000),
      await poll('the list', { key: 'picker-listing' }, 5_000)
    ]
    const [, y, , h] = found.rect
    const [left, top, across, high] = list.rect
    if (y >= top && y + h <= top + high) {
      await clickKey(found.key)
      await pollWithin(`to be in ${name}`, { key: 'picker-path' }, { contains: name }, 15_000)
      return
    }
    await xdotool([
      'mousemove',
      String(Math.round(left + across / 2)),
      String(Math.round(top + high / 2))
    ])
    await xdotool(['click', '--repeat', '3', '--delay', '20', y < top ? '4' : '5'])
    await sleep(400)
  }
  throw new Error(`the list never scrolled to ${name}`)
}

const works = { key: 'crew-about-works-card' }
const theFolder = { text: FOLDER }

/** Whether what `outer` finds has something that `match` finds. */
async function isWithin(outer, match) {
  const elements = await tree()
  const around = findElement(elements, outer)
  if (!around) return false
  const inside = elements.filter((el) => el.path.startsWith(`${around.path}/`))
  return Boolean(findElement(inside, match))
}

async function whereBimaWorks() {
  await openChat('bima')
  await clickKey('crew-member-about')
  await clickKey('crew-about-tab-job')
  await stands('where Bima works', works)
}

async function folder() {
  // As deep as a folder of a person is, and outside of what belongs to Troupe.
  const place = join(resolve(made), 'person', FOLDER)
  mkdirSync(place, { recursive: true })

  await step('add a folder on the page of Bima', async () => {
    await whereBimaWorks()
    const before = await snapSettled('folder-none')
    await clickKey('crew-about-folder-add')
    await poll('the list of folders', { key: 'picker-select' }, 15_000)
    for (const name of place.split('/').filter(Boolean)) await intoFolder(name)
    const picker = await snapStill('folder-pick')
    await clickKey('picker-select')
    await pollWithin(FOLDER, works, theFolder, 30_000)
    await pollGone('the wait', { text: 'Adding…' }, 30_000)
    const means = await poll('what it means', { key: 'crew-about-where-means' }, 5_000)
    return `“${visible(means.text)}” ${before}, ${picker}, ${await bothWidths('folder-added', works)}`
  })

  await step('let Bima put a file there, and open it from its row', async () => {
    await ask('bima', 'Put the October invoice into my folder')
    const key = await row('Open', 'october.pdf')
    if (!existsSync(join(place, 'october.pdf'))) throw new Error('the file is somewhere else')
    await hasPicture(key)
    const shot = await snapStill('folder-file')
    await openRow(key)
    const open = await snapStill('folder-file-shown')
    await closeViewer()
    return `${shot}, ${open}`
  })

  await step('take the folder off the disk and bring it back', async () => {
    const key = await row('Open', 'october.pdf')
    renameSync(place, `${place} (away)`)
    let gone = ''
    try {
      await openRow(key)
      const why = await poll('why it is not shown', { key: 'crew-viewer-why' }, 20_000)
      gone = `“${visible(why.text)}” ${await snapSettled('folder-file-away')}`
      await closeViewer()
      await whereBimaWorks()
      await pollWithin('that it is not there', works, { text: 'Not there right now' }, 60_000)
      gone += `, ${await snapStill('folder-away')}`
    } finally {
      renameSync(`${place} (away)`, place)
    }
    const deadline = Date.now() + 60_000
    while (await isWithin(works, { text: 'Not there right now' })) {
      if (Date.now() >= deadline) throw new Error('the folder is back and nobody says so')
      await sleep(300)
    }
    await openChat('bima')
    const all = { keyPrefix: ROW, contains: 'october.pdf' }
    const back = await poll('the row', all, 10_000)
    return `${gone}, then the row has “${visible(back.label ?? back.text)}” ${await snapStill('folder-back')}`
  })

  await step('take it away from Bima, and undo that', async () => {
    await whereBimaWorks()
    await press('the menu of the folder', { keyPrefix: 'crew-about-where-more-', contains: FOLDER })
    const away = { role: 'menuitem', text: 'Take away' }
    await stands('its menu', away)
    const menu = await snapSettled('folder-menu')
    await clickElement(await poll('Take away', away, 5_000))
    // The notice goes after some seconds, which are a few frames of a slow runner.
    const undo = { role: 'button', text: 'Undo' }
    await poll('Undo', undo, 15_000)
    if (await isWithin(works, theFolder)) throw new Error('the folder is still there')
    await sleep(400)
    await clickElement(await poll('Undo at its place', undo, 2_000))
    await pollWithin('the folder again', works, theFolder, 20_000)
    if (!existsSync(join(place, 'october.pdf'))) throw new Error('the file in it is gone')
    return `${menu}, ${await snapStill('folder-undone')}`
  })
}

// ---- A web page

/** Presses "Open in the browser" on the page `name`, and gives the address that went out. */
async function addressOf(name) {
  const opened = join(made, 'opened')
  rmSync(opened, { force: true })
  await openChat('bima')
  await openRow(await row('Open', name))
  await poll('that it is a page', { key: 'crew-viewer-web-page' }, 15_000)
  await press('Open in the browser', { key: 'crew-viewer-browser' })
  const deadline = Date.now() + 15_000
  while (!existsSync(opened)) {
    if (Date.now() >= deadline) throw new Error('no address went to the browser')
    await sleep(100)
  }
  await sleep(300)
  await closeViewer()
  const lines = readFileSync(opened, 'utf8').trim().split('\n')
  if (lines.length !== 1) throw new Error(`one press opened ${lines.length} addresses`)
  if (!/^http:\/\/127\.0\.0\.1:\d+\/preview\/alone\/[\w-]+\/$/.test(lines[0]))
    throw new Error('that is no address of a page')
  return lines[0]
}

async function page() {
  const counter = await countWhoAsks(Number(counterPort))
  try {
    await pagesOut(counter)
  } finally {
    counter.close()
  }
}

async function pagesOut(counter) {
  await step('let Bima make a page that tries to break out, and look at it here', async () => {
    mkdirSync(join(made, 'pages'), { recursive: true })
    for (const [name, only] of [
      ['prices.html', 'all'],
      ['prices-plain.html', 'plain'],
      ['prices-to-press.html', 'nothing']
    ])
      writeFileSync(join(made, 'pages', name), hostile(counter.address, only))
    await ask('bima', 'Make a page with our prices')
    const key = await row('Open', 'prices.html')
    await says(key, 'Web page')
    await openRow(key)
    await poll('that it is a page', { key: 'crew-viewer-web-page' }, 15_000)
    const shots = await bothWidths('page', { key: 'crew-viewer-browser' })
    await closeViewer()
    return shots
  })

  const port = Number(counterPort) + 1
  const wrong = []
  let tried = 0
  // The page's own scripts run only where the browser holds back calls.
  for (const [n, [name, runs]] of [
    ['Chrome', true],
    ['Firefox', false]
  ].entries()) {
    await step(`open it in ${name}, and count who asks`, async () => {
      const came = await tryToGetOut(name, port + n, {
        counter,
        addressOf,
        out: resolve(outArg),
        runs
      })
      if (came === null) return { skip: `this computer has no driver for ${name}` }
      tried += 1
      return came
    }).catch((error) => wrong.push(error.message))
  }
  await step('see that Chrome holds back calls at a network address too', async () => {
    const held = await heldAtHome(port, counter)
    return held ?? { skip: 'this computer has no Chrome or no network' }
  }).catch((error) => wrong.push(error.message))
  if (wrong.length > 0) throw new Error(wrong.join('; '))
  if (tried === 0) throw new Error('no real browser opened the page')
}

// ---- Thirty answers

const ANSWERS = JSON.parse(
  readFileSync(new URL('../../../tests/e2e/made-answers.json', import.meta.url), 'utf8')
)

/** The titles of the rows under the question `words`, from the top, and how many more there are. */
async function rowsUnder(words) {
  const elements = await tree()
  // The rail on the left can have the same words.
  const talk = elements.filter((el) => el.rect[0] > 320)
  const asked = findElement(talk, { text: words })
  if (!asked) return null
  const rows = elements.filter((el) => el.key?.startsWith(ROW) && el.rect[1] > asked.rect[1])
  rows.sort((a, b) => a.rect[1] - b.rect[1])
  const titles = rows.filter((el) => el.key.endsWith('-press')).map((el) => visible(el.label))
  const rest = rows.find((el) => el.key.endsWith('-rest'))
  const more = rest && `+${Number.parseInt(visible(rest.label ?? rest.text), 10)}`
  return [...titles.map((title) => title.replace(/^[^:]*: /, '')), ...(more ? [more] : [])]
}

const alike = (a, b) => String([...a].sort()) === String([...b].sort())

async function thirtyAnswers() {
  await step('see which files thirty answers in four languages get a row for', async () => {
    await openChat('bima')
    const base = await waitForComposerReady()
    const lines = []
    let others = 0
    for (const [n, { in: language, files, wants }] of ANSWERS.entries()) {
      const words = `Answer number ${n + 1}`
      await sendComposer(base, words)
      await poll('the question', { text: words }, 20_000)
      await sleep(2_500)
      await pollGone('his work', { keyPrefix: 'crew-working-' }, 30_000)
      let found = null
      for (let last = ''; found === null || String(found) !== last; ) {
        last = String(found)
        await sleep(800)
        found = await rowsUnder(words)
      }
      const isAlike = alike(found, wants)
      if (!isAlike) others += 1
      const cells = [files, found, wants].map((names) => names.join(', ') || 'none')
      lines.push(`| ${n + 1} | ${language} | ${cells.join(' | ')} | ${isAlike ? '' : 'other'} |`)
    }
    const head =
      '| | Language | Files of the turn | Rows | A person expects | |\n|---|---|---|---|---|---|'
    writeFileSync(join(resolve(outArg), 'made-answers.md'), `${head}\n${lines.join('\n')}\n`)
    return `${ANSWERS.length - others} of ${ANSWERS.length} are as a person expects; the table is made-answers.md. ${await snapStill('thirty-answers')}`
  })
}

async function again() {
  await step('start the app anew, and find the rows where they were', async () => {
    await restartApp()
    await resize(WIDE)
    await openChat('bima')
    const key = await row('Open', 'prices.html', 30_000)
    await says(key, 'Web page')
    const shot = await snapStill('after-restart')
    await xdotool(['mousemove', '800', '400'])
    for (let n = 0; n < 6; n += 1) {
      await xdotool(['click', '--repeat', '10', '--delay', '15', '4'])
      await sleep(400)
    }
    return `${shot}, ${await snapStill('after-restart-higher')}`
  })
}

async function journey() {
  await resize(WIDE)
  await sleep(400)
  await step('hire Bima and Raka, and give both the app Posts', async () => {
    await toCrew()
    for (const [name, ai] of [
      ['Bima', 'Fake Longrun'],
      ['Raka', 'Fake Second']
    ]) {
      await openHire()
      await fillHireForm(name, ai)
      await clickKey('crew-hire-save')
      await poll(`${name} in the crew rail`, { key: `crew-member-${name.toLowerCase()}` }, 20_000)
      await firstTurn(name)
    }
    await clickKey('crew-settings')
    await clickKey('crew-settings-nav-apps')
    await clickKey('crew-app-posts')
    for (const name of ['Bima', 'Raka']) {
      await press(`the switch for ${name}`, { key: `crew-app-member-${name.toLowerCase()}-switch` })
      await pollWithin(`${name} on the card`, { key: 'crew-app-posts' }, { contains: name }, 15_000)
    }
    const shot = await snapSettled('hired')
    await keyPress('Escape')
    await pollGone('the sheet', { key: 'crew-app-sheet-dialog' }, 10_000)
    return shot
  })
  await part('an invoice', invoice)
  await part('pictures, a folder and a table', pictures)
  await part('groups', groups)
  await part('a post with a picture', posts)
  await part("a post in Codex's shape", likeCodex)
  await part('a folder of the person', folder)
  await part('a page in the browser', page)
  await part('the app again', again)
  await part('thirty answers', thirtyAnswers)
  if (failed.length > 0) throw new Error(`${failed.length} part(s) failed. ${failed.join('; ')}`)
}

const title = 'Rune Crew: what a teammate made is there to see, to open and to keep'
await drive({ sock, out: resolve(outArg), prefix: 'made-', title }, journey)
