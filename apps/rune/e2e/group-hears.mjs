/**
 * Who answers a message to a group that names nobody, for the journey `group`. Ana leads Stall, with
 * Bo, who has the orders, and Cici, who has the website. `[FITS:<words>]` in a message is for those
 * whose role has the words, and the others pass (tests/e2e/fake-group-turns.ts).
 *
 * Three have a place at once on a runner, and one of them stays free for what a person asks for. So the
 * third one reads a message as soon as one of the first two is done with it.
 */

import {
  asked,
  clickElement,
  clickKey,
  composerFieldKey,
  findElement,
  goesRed,
  groupAtRest,
  keyPress,
  onlyAsked,
  openMenu,
  poll,
  pollGone,
  pollWithin,
  proves,
  resizeWindow,
  restartApp,
  sendComposer,
  server,
  sleep,
  snap,
  snapSettled,
  tree,
  typeInto,
  visible,
  waitForComposerReady,
  writeInGroup
} from './drive-lib.mjs'
import {
  createGroup,
  fits,
  hire,
  PEOPLE,
  talk,
  talkEnds,
  toCrew,
  told,
  WINDOW
} from './group-lib.mjs'

const STALL = 'stall'
const ROW = `crew-rail-group-${STALL}`
const FIELD = 'crew-group-field'
const READING = { key: 'crew-group-reading' }
const TEAM = ['ana', 'bo', 'cici']

const ORDER = 'Where is the order of Pak Budi?'
const CUPS = 'Did the new cups come?'
const LIDS = 'And the lids for them?'
const JAR = 'What do we do about the broken jar?'
const CAKE = 'Who bakes a cake for Saturday?'
const DOOR = 'Is the back door locked?'
const CLOSE = 'Shall we close early today?'
const VAN = 'Is the van back?'
const BOARD = 'What goes on the board today?'
const PRICE = 'What does a bag cost, and is it still there?'
const THANKS = 'I am at the shop from nine tomorrow.'
const LIST = 'We need the packing list for Friday.'
const PRICES = 'We need the new prices for the shop.'
const KEYS = 'Who has the keys of the van?'
const SIGN = 'And what do we write on the sign?'
const ALL = [ORDER, CUPS, LIDS, JAR, PRICE, THANKS, CAKE, LIST, PRICES, DOOR, CLOSE, VAN, BOARD]

/** Fails when a sign that a teammate passes or reacts with is on screen, or a piece of the first. */
async function noWord() {
  for (const el of await tree()) {
    const said = [el.text, el.label]
      .map(visible)
      .find((text) => /<\s*\/?\s*(pa|react)|ss\s*\/>/i.test(text))
    if (said !== undefined) throw new Error(`the word is on screen: ${said.slice(0, 200)}`)
  }
}

const lastRow = async () => (await talk()).at(-1)?.id ?? null

/** The rows of the talk under the row `id`, or all of them. */
function after(id, rows) {
  if (id === null) return rows
  const at = rows.findIndex((row) => row.id === id)
  if (at < 0) throw new Error(`the row ${id} is not in the talk any more`)
  return rows.slice(at + 1)
}

const who = (rows) => rows.map((row) => row.who ?? 'you').join(', ')

/**
 * Waits until nobody is at work on a message and exactly `ends` came after the row `from`, first the
 * message and the rest in any order. The word that passes may not show for a moment meanwhile. Rows are
 * found by their id and not counted: in a long talk those far above are not in the tree.
 */
async function leaves(from, ends, timeoutMs = 90_000) {
  const deadline = Date.now() + timeoutMs
  for (;;) {
    await noWord()
    const elements = await tree()
    const isOpen = [READING, { key: 'crew-group-stop-all' }].some((one) =>
      findElement(elements, one)
    )
    const rows = after(from, await talk())
    const isAll =
      rows.length === ends.length &&
      fits(rows[0], ends[0]) &&
      ends.every((want) => rows.some((row) => fits(row, want)))
    if (!isOpen && isAll) return rows
    if (Date.now() >= deadline) {
      const state = isOpen ? 'somebody is still at work' : 'nobody is at work'
      throw new Error(`${state}, and the message left ${who(rows)}: ${told(rows)}`)
    }
    await sleep(200)
  }
}

/** Sends `words` and says which row stood last in the talk before. */
async function send(words) {
  const from = await lastRow()
  await typeInto(FIELD, words)
  await clickKey('crew-group-send')
  return from
}

const readBy = (names) =>
  pollWithin(`that ${names} read it`, READING, { text: `${names} reading` }, 30_000)

/** Waits until the message with `words` says `reacted` to who hears it read. */
async function reactedOn(words, reacted, timeoutMs = 30_000) {
  for (const end = Date.now() + timeoutMs; ; await sleep(150)) {
    const elements = await tree()
    const mine = elements
      .filter((el) => el.key?.startsWith('crew-group-message-'))
      .map((row) => elements.filter((el) => el.path.startsWith(`${row.path}/`)))
      .find((inside) => inside.some((el) => visible(el.text).includes(words)))
    if (mine && findElement(mine, { contains: reacted })) return
    if (Date.now() >= end)
      throw new Error(
        `timed out waiting for “${reacted}” on “${words}”; ${mine ? 'it stands there without' : 'it is not in the talk'}`
      )
  }
}

/** Waits until `words` stand in the line of who is at work, and that line under everything else. */
async function underTheTalk(words) {
  await pollWithin(`“${words}”`, { key: 'crew-group-at-work' }, { contains: words }, 10_000)
  const elements = await tree()
  const line = findElement(elements, { key: 'crew-group-at-work' })
  const rows = elements.filter((el) => /^crew-group-(message|turn)-/.test(el.key ?? ''))
  const lowest = Math.max(...rows.map(({ rect }) => rect[1] + rect[3]))
  if (!line || line.rect[1] < lowest - 1)
    throw new Error(`the line is at ${line?.rect[1]}, and the talk ends at ${lowest}`)
}

/** Fails unless everybody who got a prompt with `words` was asked to answer or to pass. */
function allHeard(words) {
  const asks = asked(words).filter((one) => !one.stepsIn)
  const direct = asks.filter((one) => !one.hears).map((one) => one.who)
  if (direct.length > 0) throw new Error(`${direct.join(', ')} had to answer “${words}”`)
}

/** Fails unless `people` were the ones who had to answer `words` because nobody did. */
function steppedIn(words, people) {
  const got = asked(words).filter((one) => one.stepsIn)
  if (String(got.map((one) => one.who)) !== String(people))
    throw new Error(`for “${words}” ${got.map((one) => one.who).join(', ') || 'nobody'} stepped in`)
}

/** From Today the row opens the talk, also where the group's page stood last. */
async function openStall() {
  await clickKey('crew-nav-Today')
  await clickKey(ROW)
  await poll('the talk of Stall', { key: 'crew-group-transcript' }, 20_000)
}

async function nameOfStall() {
  const row = findElement(await tree(), { key: ROW })
  return visible(row?.label) || visible(row?.text)
}

/** Fails when the rail calls Stall unread in the next `ms`. */
async function staysRead(ms) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(200)) {
    const name = await nameOfStall()
    if (name.includes('unread')) throw new Error(`the rail says “${name}”`)
  }
}

async function oneRole() {
  await proves(
    'hire Cici and make the group Stall, in which everybody answers by their role',
    async () => {
      await toCrew()
      await hire('Cici', 'Website')
      await createGroup('Stall', STALL, TEAM)
      await poll(
        'who answers',
        { key: 'crew-group-side-answers', text: 'Who answers: Everyone, by their role' },
        10_000
      )
      return await snapSettled('stall')
    }
  )

  await proves('ask for one role: all three read it, and Bo alone has a row', async () => {
    const from = await send(`[FITS:couriers] [PASS_AFTER:6] [ANSWER_AFTER:6] [REPLY:120] ${ORDER}`)
    await readBy('Ana, Bo and Cici are')
    await noWord()
    const reading = await snapSettled('stall-reading')
    const ends = [{ says: ORDER }, { who: 'Bo', says: ORDER }]
    await leaves(from, ends)
    onlyAsked(ORDER, TEAM)
    allHeard(ORDER)
    // Somebody who steps in, or a late answer, would be here by now.
    await sleep(8_000)
    await leaves(from, ends, 1_000)
    onlyAsked(ORDER, TEAM)
    await goesRed('Ana as who answered', /the message left you, Bo/, () =>
      leaves(from, [ends[0], { who: 'Ana' }], 1_000)
    )
    await goesRed('two answers', /the message left you, Bo/, () =>
      leaves(from, [...ends, { who: 'Ana' }], 1_000)
    )
    await goesRed('Bo alone as who was asked', /went to ana, bo, cici, not to bo/, () =>
      onlyAsked(ORDER, ['bo'])
    )
    return `${reading}, ${await snapSettled('stall-one-answer')}`
  })

  await proves('leave while two still read it: who passes leaves no unread mark', async () => {
    await send(`[FITS:couriers] [PASS_AFTER:12] [REPLY:60] ${CUPS}`)
    await talkEnds([{ says: CUPS }, { who: 'Bo', says: CUPS }])
    // The host hears that it was read once the end of the talk was in view for a moment.
    await sleep(3_000)
    await poll('that somebody still reads it', READING, 2_000)
    const left = await snap('stall-one-answered-two-read')
    await clickKey('crew-nav-Today')
    for (const end = Date.now() + 60_000; asked(CUPS).length < 3; ) {
      if (Date.now() > end) throw new Error('the third one never heard it')
      await staysRead(200)
    }
    // The last one reads for 12 s and needs two more to pass.
    await staysRead(17_000)
    await poll('Stall at rest', { key: ROW, text: 'Stall' }, 10_000)
    const passed = await snapSettled('stall-not-unread')
    await openStall()
    await send(`[FITS:couriers] [ANSWER_AFTER:6] [REPLY:60] ${LIDS}`)
    await readBy('Ana, Bo and Cici are')
    await clickKey('crew-nav-Today')
    await goesRed('an answer that came meanwhile', /unread/, () => staysRead(40_000))
    await openStall()
    await groupAtRest()
    return `${left}, ${passed}`
  })
}

async function twoRolesOrNone() {
  await proves('ask for two roles: Bo and Cici both answer, and Ana passes', async () => {
    const from = await send(`[FITS:couriers,shop site] [DURATION:10] ${JAR}`)
    const writes = (row) => row.words.includes('writing…')
    for (const end = Date.now() + 40_000; (await talk()).filter(writes).length < 2; ) {
      if (Date.now() > end)
        throw new Error(`no two write at once: ${told(after(from, await talk()))}`)
      await noWord()
    }
    const both = await snap('stall-two-write')
    const ends = ['Bo', 'Cici'].map((name) => ({ who: name, says: '[DONE after' }))
    await leaves(from, [{ says: JAR }, ...ends])
    onlyAsked(JAR, TEAM)
    allHeard(JAR)
    await goesRed('one answer', /the message left you, (Bo, Cici|Cici, Bo)/, () =>
      leaves(from, [{ says: JAR }, ends[0]], 1_000)
    )
    return `${both}, ${await snapSettled('stall-two-answers')}`
  })

  await proves(
    'have Bo begin first and end last: his answer stands under the one of Cici',
    async () => {
      const marks = '[FITS:couriers,shop site] [REACTS:👍] [SLOW:couriers=20] [ANSWER_AFTER:3]'
      const from = await send(`${marks} [REPLY:60] ${PRICE}`)
      await reactedOn(PRICE, 'Bo reacted 👍')
      const taken = await snap('stall-taken-up')
      const message = { says: PRICE }
      const cici = { who: 'Cici', says: PRICE }
      const bo = { who: 'Bo', says: PRICE }
      await talkEnds([message, cici])
      await reactedOn(PRICE, 'Bo and Cici reacted 👍')
      await underTheTalk('Bo is')
      const half = await snapSettled('stall-one-of-two')
      await leaves(from, [message, cici, bo])
      await talkEnds([message, cici, bo], { timeoutMs: 1_000 })
      await goesRed('the order they began in', /the talk does not end with/, () =>
        talkEnds([message, bo, cici], { timeoutMs: 1_000 })
      )
      await goesRed('an emoji nobody chose', /timed out waiting for/, () =>
        reactedOn(PRICE, 'Ana reacted 👍', 1_000)
      )
      onlyAsked(PRICE, TEAM)
      allHeard(PRICE)
      steppedIn(PRICE, [])
      return `${taken}, ${half}, ${await snapSettled('stall-in-the-order-of-the-ends')}`
    }
  )

  await proves('tell them something: Ana reacts, and nobody has a row', async () => {
    const from = await send(`[ONLY_REACTS:🙏] [PASS_AFTER:2] ${THANKS}`)
    await reactedOn(THANKS, 'Ana reacted 🙏')
    await leaves(from, [{ says: THANKS }])
    // The lead would step in by now.
    await sleep(8_000)
    await leaves(from, [{ says: THANKS }], 1_000)
    onlyAsked(THANKS, TEAM)
    steppedIn(THANKS, [])
    return await snapSettled('stall-only-an-emoji')
  })

  await proves('ask for no role: Ana steps in, once', async () => {
    const from = await send(`[FITS:a baker] [PASS_AFTER:2] [REPLY:90] ${CAKE}`)
    await readBy('Ana, Bo and Cici are')
    const ends = [{ says: CAKE }, { who: 'Ana', says: CAKE }]
    await leaves(from, ends)
    await sleep(10_000)
    await leaves(from, ends, 1_000)
    onlyAsked(CAKE, [...TEAM, 'ana'])
    allHeard(CAKE)
    steppedIn(CAKE, ['ana'])
    if (!asked(CAKE).at(-1).stepsIn) throw new Error('somebody was asked after Ana stepped in')
    await goesRed('Bo as who stepped in', /ana stepped in/, () => steppedIn(CAKE, ['bo']))
    await goesRed('a message that Bo took', /nobody stepped in/, () => steppedIn(ORDER, ['ana']))
    return await snapSettled('stall-stepped-in')
  })
}

/** Fails unless the turn `id` of the talk has a row for each of `files`, which can be opened. */
async function hasFiles(id, files) {
  const elements = await tree()
  const turn = findElement(elements, { key: `crew-group-turn-${id}` })
  if (!turn) throw new Error(`the turn ${id} is not in the talk`)
  const opens = elements
    .filter((el) => el.path.startsWith(`${turn.path}/`) && /^crew-made-row-.+-press$/.test(el.key))
    .map((el) => visible(el.label))
  const want = files.map((name) => `Open: ${name}`)
  if (String(opens) !== String(want))
    throw new Error(`its files are ${opens.join(', ') || 'none'}, not ${want.join(', ') || 'none'}`)
}

async function filesOnly() {
  /** Sends `words` with `marker`, which has `name` leave `file` and say nothing. */
  async function leavesFile(marker, words, name, file) {
    const from = await send(`${marker} [ANSWER_AFTER:3] [PASS_AFTER:2] ${words}`)
    const ends = [{ says: words }, { who: name, says: file }]
    await leaves(from, ends)
    // The lead would step in by now, and a row that goes again would be gone.
    await sleep(10_000)
    const [, turn] = await leaves(from, ends, 1_000)
    await hasFiles(turn.id, [file])
    onlyAsked(words, TEAM)
    allHeard(words)
    steppedIn(words, [])
    return turn
  }

  await proves(
    'ask for a file: Bo makes it and says nothing, and keeps a row with it',
    async () => {
      const answer = (await talk()).find((row) => row.who === 'Bo' && row.words.includes(ORDER))
      const marker = '[FITS:couriers] [LEAVES:packing-list.txt]'
      const turn = await leavesFile(marker, LIST, 'Bo', 'packing-list.txt')
      await goesRed('the answer without a file', /its files are none/, () =>
        hasFiles(answer.id, ['packing-list.txt'])
      )
      return `“${turn.words}” ${await snapSettled('stall-file-no-words')}`
    }
  )

  await proves('ask for another: Cici makes it and passes, and keeps a row with it', async () => {
    const marker = '[FITS:shop site] [LEAVES_AND_PASSES:prices.txt]'
    const turn = await leavesFile(marker, PRICES, 'Cici', 'prices.txt')
    await goesRed('a message whose lead stepped in', /ana stepped in/, () => steppedIn(CAKE, []))
    return `“${turn.words}” ${await snapSettled('stall-file-and-passed')}`
  })
}

async function onlySome() {
  await proves('mention Bo: he is asked, and nobody else hears it', async () => {
    const from = await lastRow()
    await writeInGroup('bo', `[FITS:captions] [REPLY:60] ${DOOR}`)
    await leaves(from, [{ says: DOOR }, { who: 'Bo', says: DOOR }])
    await sleep(5_000)
    onlyAsked(DOOR, ['bo'])
    await goesRed('that he could pass', /had to answer/, () => allHeard(DOOR))
    await goesRed('a message that names nobody', /went to ana, bo, cici, not to bo/, () =>
      onlyAsked(ORDER, ['bo'])
    )
    return await snapSettled('stall-mention')
  })

  await proves('press Stop while they read it: nobody answers, and nobody steps in', async () => {
    const from = await send(`[FITS:couriers] [PASS_AFTER:40] [ANSWER_AFTER:40] ${CLOSE}`)
    await readBy('Ana, Bo and Cici are')
    await sleep(3_000)
    const before = asked(CLOSE).map((one) => one.who)
    if (before.length === 0) throw new Error('nobody was asked before Stop')
    await clickKey('crew-group-reading-stop')
    await pollGone('those who read it', READING, 15_000)
    const ends = [{ says: CLOSE }, { who: 'stopped', says: 'were stopped before the end.' }]
    await leaves(from, ends, 20_000)
    await sleep(12_000)
    const [, line] = await leaves(from, ends, 1_000)
    onlyAsked(CLOSE, before)
    steppedIn(CLOSE, [])
    await goesRed('the message that nobody took', /ana stepped in/, () => steppedIn(CAKE, []))
    return `“${line.words}” ${await snapSettled('stall-stopped')}`
  })
}

/** Fails unless `name` is at work in the chat with the person. */
async function atWork(name) {
  await clickKey(`crew-member-${name.toLowerCase()}`)
  await poll(`${name}'s page`, { key: 'crew-member-about', text: `About ${name}` }, 20_000)
  await composerFieldKey()
  await poll(`${name} at work`, { keyPrefix: 'crew-working-' }, 5_000)
}

async function busy() {
  await proves(
    'ask while Bo works in his own chat: he hears it there and answers here',
    async () => {
      await clickKey('crew-member-bo')
      await poll("Bo's page", { key: 'crew-member-about', text: 'About Bo' }, 20_000)
      await sendComposer(await waitForComposerReady(), '[DURATION:70] count the bags')
      await atWork('Bo')
      await openStall()
      const from = await send(`[FITS:couriers] [REPLY:70] ${VAN}`)
      await leaves(from, [{ says: VAN }, { who: 'Bo', says: VAN }], 40_000)
      onlyAsked(VAN, TEAM)
      allHeard(VAN)
      const answered = await snapSettled('stall-busy-answered')
      await atWork('Bo')
      const works = await snapSettled('stall-busy-own-chat')
      await goesRed('Cici, who rests', /timed out waiting for Cici at work/, () => atWork('Cici'))
      await atWork('Bo')
      await pollGone("Bo's work", { keyPrefix: 'crew-working-' }, 90_000)
      return `${answered}, ${works}`
    }
  )
}

async function onlyTheLead() {
  const pick = { key: 'crew-group-answers-pick', text: 'Who answers: Only Ana' }

  await proves('have only Ana answer, in the settings of Stall: nobody else is asked', async () => {
    await openStall()
    await clickKey('crew-group-about')
    await poll("the group's settings", { key: 'crew-group-about-page' }, 15_000)
    await goesRed('the choice before it is made', /timed out/, () => poll('', pick, 1_000))
    await openMenu('crew-group-answers-pick', 'crew-group-answers-menu')
    const choices = await snapSettled('stall-who-answers')
    await clickElement(await poll('Only Ana', { text: 'Only Ana', role: 'menuitemradio' }, 10_000))
    await poll('that only Ana answers', pick, 10_000)
    const settings = await snapSettled('stall-only-ana')
    await openStall()
    const from = await send(`[FITS:couriers] [REPLY:50] ${BOARD}`)
    await leaves(from, [{ says: BOARD }, { who: 'Ana', says: BOARD }])
    await sleep(8_000)
    onlyAsked(BOARD, ['ana'])
    await goesRed('that she could pass', /ana had to answer/, () => allHeard(BOARD))
    await goesRed('the message before', /went to ana, bo, cici, not to ana/, () =>
      onlyAsked(VAN, ['ana'])
    )
    return `${choices}, ${settings}, ${await snapSettled('stall-only-ana-answered')}`
  })

  await proves('find the word of who passes nowhere, also not in Detailed', async () => {
    await clickKey('crew-mode/1')
    await sleep(2_000)
    await noWord()
    const shots = [await snapSettled('stall-detailed')]
    await typeInto(FIELD, '<pass/>')
    await goesRed('a message box that has it', /the word is on screen/, noWord)
    await keyPress('a', ['ctrl'])
    await keyPress('Backspace')
    await pollGone('the word in the message box', { key: FIELD, contains: '<pass/>' }, 5_000)
    await noWord()
    for (const name of PEOPLE) {
      await clickKey(`crew-member-${name.toLowerCase()}`)
      await poll(`${name}'s page`, { key: 'crew-member-about', text: `About ${name}` }, 20_000)
      await waitForComposerReady()
      await sleep(1_500)
      await noWord()
    }
    await clickKey('crew-mode/0')
    for (const page of ['Activity', 'Today']) {
      await clickKey(`crew-nav-${page}`)
      await sleep(2_000)
      await noWord()
      shots.push(await snapSettled(`stall-no-word-${page.toLowerCase()}`))
    }
    return shots.join(', ')
  })

  await proves('restart the server and the app, and find the same rows', async () => {
    const rows = async () => (await talk()).map(({ id, who, words }) => ({ id, who, words }))
    /** Fails unless the talk has `wanted` and nothing else. */
    const same = async (wanted, timeoutMs) => {
      for (const deadline = Date.now() + timeoutMs; ; await sleep(300)) {
        const now = await rows()
        if (JSON.stringify(now) === JSON.stringify(wanted)) return
        if (Date.now() < deadline) continue
        const at = wanted.findIndex((row, n) => JSON.stringify(row) !== JSON.stringify(now[n]))
        throw new Error(
          `${now.length} rows, not ${wanted.length}; at ${at} there is ${JSON.stringify(now[at])}, not ${JSON.stringify(wanted[at])}`
        )
      }
    }
    await openStall()
    await groupAtRest()
    await sleep(1_000)
    const before = await rows()
    const asks = () => JSON.stringify(ALL.map((words) => asked(words).map((one) => one.who)))
    const askedBefore = asks()
    await server('off')
    await server('on')
    await restartApp()
    await resizeWindow(...WINDOW)
    await toCrew()
    await clickKey(ROW)
    await poll('the talk of Stall', { key: 'crew-group-transcript' }, 30_000)
    await same(before, 20_000)
    // A message that is still open for the host would be asked again by now.
    await sleep(10_000)
    await same(before, 1_000)
    if (asks() !== askedBefore) throw new Error(`asked again: ${asks()}, before ${askedBefore}`)
    await noWord()
    await goesRed('a talk with one row less', /rows, not/, () => same(before.slice(1), 1_000))
    const after = await snapSettled('stall-after-restart')
    await clickKey('crew-group-about')
    await poll('that still only Ana answers', pick, 20_000)
    return `${before.length} rows. ${after}`
  })
}

/** In Shop team, where Ana and Bo are: the talk of Stall is as long as it may be to be all in the tree. */
async function twoInARow() {
  await proves(
    'ask again while they still read the first message: Bo answers the one, Ana the other',
    async () => {
      await clickKey('crew-rail-group-shop-team')
      await poll('the talk of Shop team', { key: 'crew-group-transcript' }, 20_000)
      await groupAtRest()
      const team = ['ana', 'bo']
      const from = await send(
        `[FITS:couriers] [PASS_AFTER:15] [ANSWER_AFTER:15] [REPLY:60] ${KEYS}`
      )
      await readBy('Ana and Bo are')
      for (const end = Date.now() + 10_000; asked(KEYS).length < 2; await sleep(100))
        if (Date.now() > end) throw new Error('not both were asked')
      const next = await send(`[FITS:captions] [PASS_AFTER:2] [ANSWER_AFTER:2] [REPLY:60] ${SIGN}`)
      await poll('the second message', { role: 'text', contains: SIGN }, 10_000)
      const [first, second] = after(from, await talk())
      if (first?.id !== next || !second?.words.includes(SIGN))
        throw new Error(`the two messages do not stand alone: ${told(after(from, await talk()))}`)
      if (asked(SIGN).length > 0) throw new Error('they did not read the first message any more')
      // Each has a turn for both messages now, and is one reader all the same.
      await readBy('Ana and Bo are')
      await goesRed('a reader for each message', /timed out/, () =>
        pollWithin('', READING, { text: 'Ana, Bo, Ana and Bo are reading' }, 300)
      )
      const reading = await snapSettled('shop-team-two-messages')
      const ends = [
        { says: KEYS },
        { says: SIGN },
        { who: 'Bo', says: KEYS },
        { who: 'Ana', says: SIGN }
      ]
      await leaves(from, ends)
      await sleep(8_000)
      await leaves(from, ends, 1_000)
      for (const words of [KEYS, SIGN]) {
        onlyAsked(words, team)
        allHeard(words)
        steppedIn(words, [])
      }
      await goesRed('a second message that Bo takes', /the message left you, .*Ana/, () =>
        leaves(from, [...ends.slice(0, 3), { who: 'Bo', says: SIGN }], 1_000)
      )
      await goesRed('one that Ana alone hears', /went to ana, bo, not to ana/, () =>
        onlyAsked(SIGN, ['ana'])
      )
      return `${reading}, ${await snapSettled('shop-team-both-answered')}`
    }
  )
}

export async function everyoneHears() {
  await oneRole()
  await twoRolesOrNone()
  await filesOnly()
  await onlySome()
  await busy()
  await onlyTheLead()
  await twoInARow()
}
