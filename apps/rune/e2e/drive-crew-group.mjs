#!/usr/bin/env node
/**
 * A group with routines of its own and a reply to one message in it, driven through Rune's automation
 * socket against the real host.
 *
 *   E2E_ASKED_LOG=<file> node apps/rune/e2e/drive-crew-group.mjs <driver.sock> <out-dir>
 *
 * The runner starts a server and an app of its own for it. `<file>` has a line for each prompt that a
 * teammate's AI got (ASKED_LOG in tests/e2e/fake-longrun-agent.ts), so the drive compares what stands
 * on screen with who was really asked. Ana leads both groups, so what goes to Bo did not get there by
 * itself. Each step also asks its own checks for something that is not so, and fails when they say yes
 * (`goesRed`); `group-summary.md` has what they said. A part that fails is told of, and the next one
 * still runs. Pictures are `group-NN-name.png`.
 */

import { existsSync, readFileSync } from 'node:fs'
import { basename, resolve } from 'node:path'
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
  nothingOfTheGroup,
  openHire,
  openMenu,
  poll,
  pollGone,
  pollStill,
  resizeWindow,
  restartApp,
  sleep,
  snapSettled,
  snapStill,
  step,
  tree,
  type,
  typeInto,
  visible,
  waitForComposerReady,
  writeInGroup
} from './drive-lib.mjs'

const [sock, outArg] = process.argv.slice(2)
const askedLog = process.env.E2E_ASKED_LOG
if (!sock || !outArg || !askedLog) {
  console.error('usage: E2E_ASKED_LOG=<file> drive-crew-group.mjs <driver.sock> <out-dir>')
  process.exit(2)
}

const WINDOW = [1440, 900]
const SHOP = 'shop-team'
const MONTH = 'month-end'
const PEOPLE = ['Ana', 'Bo']
const PLAN = { name: 'Plan for the week', message: '[REPLY:90] Say which days get a story.' }
const BEANS = { name: 'Weigh the beans', message: '[FAIL] Weigh the beans in the shop.' }
const WRONG = 'Something went wrong while Ana was working.'
const LINE = 'crew-routine-here-line-'
const WORD = 'crew-routine-panel-word-'
const PANEL = { key: 'crew-routine-panel-dialog' }
const failed = []
let reds = []

/** Runs a part of the journey. What goes wrong in it ends the part, and the journey at its end. */
async function part(name, steps) {
  try {
    await steps()
  } catch (error) {
    failed.push(`${name}: ${error.message}`)
    log(`PART FAIL ${name}`)
    for (let n = 0; n < 3; n += 1) await keyPress('Escape').catch(() => {})
    await resizeWindow(...WINDOW).catch(() => {})
  }
}

/** A step whose note also has what its checks said of what is not so. */
const proves = (name, steps) =>
  step(name, async () => {
    reds = []
    const pictures = await steps()
    return [pictures, ...reds.map((red) => `red for ${red}`)].join('; ')
  })

/** Fails when `check` is content with `what`, which is not so, or fails for another reason than `why`. */
async function goesRed(what, why, check) {
  try {
    await check()
  } catch (error) {
    if (!why.test(error.message)) throw error
    reds.push(`${what} (“${error.message.slice(0, 160)}”)`)
    return
  }
  throw new Error(`the check says yes to ${what}`)
}

const clock = (at) =>
  [at.getHours(), at.getMinutes()].map((part) => String(part).padStart(2, '0')).join(':')

/** Who got a prompt with `words` in it, one name for each prompt. */
function asked(words) {
  if (!existsSync(askedLog)) return []
  const prompts = readFileSync(askedLog, 'utf8').trim().split('\n').filter(Boolean)
  const those = prompts.map((line) => JSON.parse(line)).filter(({ text }) => text.includes(words))
  return those.map(({ home, text }) => ({ who: basename(home), text }))
}

/** Fails unless exactly `people` got a prompt with `words`, in that order. */
function onlyAsked(words, people) {
  const got = asked(words).map(({ who }) => who)
  if (String(got) !== String(people))
    throw new Error(`“${words}” went to ${got.join(', ') || 'nobody'}, not to ${people.join(', ')}`)
}

async function toCrew() {
  if (await appears({ key: 'crew-rail' }, 2_000)) return
  await keyPress('2', ['ctrl', 'shift'])
  await poll('the Crew rail', { key: 'crew-rail' }, 20_000)
}

/** What stands in the talk on screen, from the top: what a routine posted, a person wrote, who said what. */
async function talk() {
  const elements = await tree()
  const rows = elements.filter((el) => /^crew-group-(message|turn)-/.test(el.key ?? ''))
  rows.sort((a, b) => a.rect[1] - b.rect[1])
  return rows.map((row) => {
    const inside = elements.filter((el) => el.path.startsWith(`${row.path}/`))
    const words = inside.map((el) => visible(el.text).trim()).filter(Boolean)
    const labels = inside.map((el) => visible(el.label))
    const posted = labels.map((label) => /^Started by the routine “(.+)” · (.+)$/.exec(label))
    const by = posted.find(Boolean)
    const isTurn = row.key.startsWith('crew-group-turn-')
    return {
      id: row.key.replace(/^crew-group-(message|turn)-/, ''),
      who: isTurn ? (PEOPLE.find((name) => words.includes(name)) ?? 'somebody') : null,
      routine: by?.[1],
      at: by?.[2],
      words: words.join(' | ')
    }
  })
}

const told = (rows) =>
  rows
    .map((row) => `${row.routine ? `routine ${row.routine}` : (row.who ?? 'you')}: ${row.words}`)
    .join(' // ')
    .slice(0, 900)

/**
 * Waits until the end of the talk is `ends`: a line `{ routine }`, a turn `{ who, says }` or words of
 * the person `{ says }`. With `all` nothing else may stand in it.
 */
async function talkEnds(ends, { all = false, timeoutMs = 60_000 } = {}) {
  const fits = (row, want) =>
    row !== undefined &&
    row.routine === want.routine &&
    row.who === (want.who ?? null) &&
    row.words.includes(want.says ?? '')
  const deadline = Date.now() + timeoutMs
  for (;;) {
    const rows = await talk()
    const last = rows.slice(-ends.length)
    if ((!all || rows.length === ends.length) && ends.every((want, n) => fits(last[n], want)))
      return rows
    if (Date.now() >= deadline)
      throw new Error(`the talk does not end with ${JSON.stringify(ends)}; it has: ${told(rows)}`)
    await sleep(200)
  }
}

async function openShop() {
  await clickKey(`crew-rail-group-${SHOP}`)
  // The other group and a teammate's own chat have none.
  await poll('the talk of Shop team', { key: 'crew-group-transcript' }, 20_000)
}

const SHOWN = ['crew-routine-marker-', 'crew-group-message-', 'crew-group-turn-']

/** Fails when the page on screen has a line of a routine, something of a group, or one of `words`. */
async function nothingHere(words) {
  const elements = await tree()
  for (const keyPrefix of SHOWN)
    if (findElement(elements, { keyPrefix }))
      throw new Error(`something of the group: ${keyPrefix}`)
  await nothingOfTheGroup(words)
}

/** Looks in the other group and in the own chat of each teammate, in Detailed, which leaves nothing out. */
async function nowhereElse(words, picture) {
  const look = async (where) => {
    await sleep(1_500)
    await nothingHere(words).catch((error) => {
      throw new Error(`${where}: ${error.message}`)
    })
  }
  await clickKey(`crew-rail-group-${MONTH}`)
  // Only a talk in which nobody ever said anything has this.
  await poll('that nothing was said in Month-end', { key: 'crew-group-empty' }, 20_000)
  await look('Month-end')
  const shots = [await snapSettled(`${picture}-not-in-month-end`)]
  for (const name of PEOPLE) {
    await clickKey(`crew-member-${name.toLowerCase()}`)
    await poll(`${name}'s page`, { key: 'crew-member-about', text: `About ${name}` }, 20_000)
    await waitForComposerReady()
    await clickKey('crew-mode/1')
    await poll('the Copy row, which only Detailed has', { text: 'Copy' }, 15_000)
    await poll(`${name}'s first turn`, { contains: '[DONE after' }, 15_000)
    await look(`${name}'s own chat`)
    shots.push(await snapSettled(`${picture}-not-with-${name.toLowerCase()}`))
    await clickKey('crew-mode/0')
  }
  await openShop()
  await goesRed('Shop team itself', /something of the group/, () => nothingHere(words))
  for (const word of words) {
    const isIt = new RegExp(`something of the group: .*${word.replaceAll('?', '\\?')}`)
    await goesRed(`“${word}” there`, isIt, () => nothingOfTheGroup([word]))
  }
  return shots.join(', ')
}

async function hire(name) {
  await openHire()
  await fillHireForm(name)
  await clickKey('crew-hire-save')
  await poll(`${name} in the rail`, { key: `crew-member-${name.toLowerCase()}` }, 20_000)
  await firstTurn(name)
}

async function createGroup(name, id) {
  await clickKey('crew-group-new')
  await poll('the new group form', { key: 'crew-group-form-dialog' }, 10_000)
  await sleep(500)
  await typeInto('crew-group-name', name)
  await clickKey('crew-group-pick-ana')
  await clickKey('crew-group-pick-bo')
  await poll('Ana as the lead', { text: 'Ana decides' }, 10_000)
  await clickKey('crew-group-create')
  await pollGone('the new group form', { key: 'crew-group-form-dialog' }, 15_000)
  await poll(`${name} in the rail`, { key: `crew-rail-group-${id}` }, 10_000)
  await clickKey(`crew-rail-group-${id}`)
  await poll(`the talk of ${name}`, { key: 'crew-group-empty' }, 15_000)
}

/** Fills the form that "New routine" on the group's page opens, up to its button. `at` is a time of the day. */
async function fillRoutine({ name, message }, at) {
  await clickKey('crew-group-side-routine-add')
  await poll('the routine form', { key: 'crew-routine-dialog' }, 15_000)
  await sleep(1_000)
  await clickKey('crew-routine-rename')
  await typeInto('crew-routine-name', name)
  await keyPress('Enter')
  await poll('its name', { key: 'crew-routine-title', text: name }, 10_000)
  await typeInto('crew-routine-message', message)
  await clickKey('crew-routine-time')
  await poll('the time with focus', { key: 'crew-routine-time', focused: true }, 10_000)
  await keyPress('a', ['ctrl'])
  await type(at)
  await poll(`${at} in the form`, { key: 'crew-routine-time', text: at }, 10_000)
}

/** Saves the form and gives the id of the routine, by its line under "Routines here". */
async function saveRoutine(line) {
  await clickKey('crew-routine-save')
  await pollGone('the routine form', { key: 'crew-routine-dialog' }, 20_000)
  const row = await poll(`“${line}” under Routines here`, { keyPrefix: LINE, text: line }, 20_000)
  return row.key.slice(LINE.length)
}

const answers = (who) => ({ key: 'crew-routine-answers-pick', contains: `Who answers: ${who}` })

async function made() {
  // Twelve hours away, so that only the drive starts it.
  const at = clock(new Date(Date.now() + 12 * 60 * 60_000))
  let id = ''

  await proves("make a routine for Shop team on the group's page, which Bo answers", async () => {
    await clickKey(`crew-rail-group-${SHOP}`)
    await poll('that it has none yet', { text: 'No routines yet.' }, 20_000)
    await fillRoutine(PLAN, at)
    await poll('that Ana would answer', answers('Ana decides'), 10_000)
    await openMenu('crew-routine-answers-pick', 'crew-routine-answers-menu')
    await clickElement(await poll('Bo in the menu', { text: 'Bo', role: 'menuitemradio' }, 10_000))
    await poll('that Bo answers', answers('Bo'), 10_000)
    const form = await snapSettled('routine-form')
    id = await saveRoutine(`Daily ${at} · Bo`)
    return `${form}, ${await snapSettled('routine-saved')}`
  })

  await proves(
    "read it back after a restart: the group's page, its settings, Schedule",
    async () => {
      await restartApp()
      await resizeWindow(...WINDOW)
      await toCrew()
      await clickKey(`crew-rail-group-${SHOP}`)
      const line = { key: LINE + id, text: `Daily ${at} · Bo` }
      await poll("it on the group's page", line, 30_000)
      await goesRed('another time', /timed out/, () =>
        poll('', { ...line, text: 'Daily 08:00 · Bo' }, 1_000)
      )
      const page = await snapSettled('routine-read-back')
      await clickKey('crew-group-about')
      await poll("the group's settings", { key: 'crew-group-about-page' }, 15_000)
      await poll('it in the settings', line, 15_000)
      await clickKey(`crew-rail-group-${MONTH}`)
      await poll('that Month-end has none', { text: 'No routines yet.' }, 20_000)
      await goesRed('Month-end', /timed out/, () => poll('', { key: line.key }, 1_000))
      await clickKey('crew-nav-Schedule')
      const row = (group) => ({
        key: `crew-schedule-daily-${id}`,
        contains: `${PLAN.name}, ${group},`
      })
      await poll('it on Schedule, for Shop team', row('Shop team'), 20_000)
      await goesRed('Month-end on Schedule', /timed out/, () => poll('', row('Month-end'), 1_000))
      const schedule = await snapStill('routine-on-schedule')
      await clickKey(`crew-schedule-daily-${id}`)
      await poll('its panel', PANEL, 15_000)
      const when = { key: 'crew-routine-panel-when', contains: 'Shop team · ' }
      const said = visible((await poll('whose it is', when, 10_000)).text)
      if (!said.includes(at) || !said.includes('Bo answers'))
        throw new Error(`the panel says: ${said}`)
      await poll('what it posts', { key: 'crew-routine-panel-message', text: PLAN.message }, 10_000)
      await poll('that it has not run', { text: "It hasn't run yet." }, 20_000)
      return `${page}, ${schedule}, ${await snapSettled('routine-panel')}`
    }
  )

  await proves('run it now and find the answer of Bo in Shop team, once', async () => {
    onlyAsked(PLAN.message, [])
    await clickKey('crew-routine-panel-run')
    const word = await poll('the finished run', { keyPrefix: WORD, text: 'Done' }, 90_000)
    const runs = await countElements({ keyPrefix: WORD })
    if (runs !== 1) throw new Error(`one press made ${runs} runs`)
    const panel = await snapSettled('routine-ran')
    await clickKey(`crew-routine-panel-run-${word.key.slice(WORD.length)}`)
    await pollGone('the panel', PANEL, 15_000)
    const both = (who) => [{ routine: PLAN.name }, { who, says: 'Say which days get a story.' }]
    await talkEnds(both('Bo'), { all: true, timeoutMs: 30_000 })
    // A second answer or a second post would be here by now.
    await sleep(8_000)
    await talkEnds(both('Bo'), { all: true, timeoutMs: 1_000 })
    onlyAsked(PLAN.message, ['bo'])
    const brief = { all: true, timeoutMs: 1_000 }
    await goesRed('Ana as who answered', /the talk does not end/, () =>
      talkEnds(both('Ana'), brief)
    )
    const other = [{ routine: BEANS.name }, both('Bo')[1]]
    await goesRed('another routine', /the talk does not end/, () => talkEnds(other, brief))
    await goesRed('Ana as who was asked', /went to bo, not to ana/, () =>
      onlyAsked(PLAN.message, ['ana'])
    )
    return `${panel}, ${await snapSettled('routine-answered')}`
  })

  await proves("find nothing of it in Month-end, in Ana's own chat and in Bo's", () =>
    nowhereElse(['Say which days', PLAN.name], 'routine')
  )
}

async function fails() {
  let id = ''
  let turn = ''
  let before = 0

  await proves(
    'make one that starts by the clock, and see it fail by the name of Ana',
    async () => {
      await openShop()
      before = (await talk()).length
      // Far enough for a slow form, and the next whole minute.
      const due = new Date(Math.ceil((Date.now() + 100_000) / 60_000) * 60_000)
      await fillRoutine(BEANS, clock(due))
      await poll('that Ana answers, who leads', answers('Ana decides'), 10_000)
      id = await saveRoutine(`Daily ${clock(due)} · Ana`)
      if (Date.now() >= due.getTime())
        throw new Error('the form took longer than the time it is for')
      onlyAsked(BEANS.message, [])
      const both = (who, says) => [{ routine: BEANS.name }, { who, says }]
      const rows = await talkEnds(both('Ana', WRONG), { timeoutMs: 240_000 })
      const [line, ended] = rows.slice(-2)
      const late = clock(new Date(due.getTime() + 60_000))
      if (rows.length !== before + 2)
        throw new Error(`the run left more than two rows: ${told(rows)}`)
      if (line.at !== clock(due) && line.at !== late)
        throw new Error(`it was due at ${clock(due)} and stands at ${line.at}`)
      turn = ended.id
      await poll('Try again', { key: `crew-group-retry-${turn}`, text: 'Try again' }, 10_000)
      onlyAsked(BEANS.message, ['ana'])
      const brief = { timeoutMs: 1_000 }
      const bo = both('Bo', WRONG.replace('Ana', 'Bo'))
      await goesRed('Bo as who failed', /the talk does not end/, () => talkEnds(bo, brief))
      const well = `crew-group-retry-${rows[before - 1].id}`
      await goesRed('Try again on the answer that came', /timed out/, () =>
        poll('', { key: well }, 1_000)
      )
      const shot = await snapSettled('routine-failed')
      await clickKey(`crew-routine-here-${id}`)
      await poll('its panel', PANEL, 15_000)
      await poll('that the run failed', { keyPrefix: WORD, text: 'Failed' }, 20_000)
      const panel = await snapSettled('routine-failed-panel')
      await keyPress('Escape')
      await pollGone('the panel', PANEL, 15_000)
      return `${shot}, ${panel}`
    }
  )

  await proves('find nothing of the failure in Month-end and in the own chats', () =>
    nowhereElse(['Weigh the beans', 'Something went wrong'], 'failure')
  )

  await proves('press Try again and get the answer of Ana', async () => {
    const again = { key: `crew-group-retry-${turn}` }
    await clickKey((await pollStill('Try again', again, 20_000)).key)
    await talkEnds([{ who: 'Ana', says: 'It worked this time.' }])
    await pollGone('Try again', again, 15_000)
    await sleep(3_000)
    const rows = await talk()
    // The answer takes the place of what failed, and the routine posts nothing a second time.
    if (rows.length !== before + 2 || rows.some((row) => row.id === turn))
      throw new Error(`Try again left ${told(rows)}`)
    if (rows.at(-2).routine !== BEANS.name) throw new Error(`Try again left ${told(rows)}`)
    onlyAsked(BEANS.message, ['ana', 'ana'])
    return await snapSettled('routine-tried-again')
  })
}

const box = async (match) => findElement(await tree(), match)?.rect

/** Fails unless all of `key` is in the part of the talk that is on screen. */
async function inView(key, timeoutMs) {
  const deadline = Date.now() + timeoutMs
  for (;;) {
    const row = await box({ key })
    const page = await box({ key: 'crew-group-transcript' })
    if (row && page && row[1] >= page[1] && row[1] + row[3] <= page[1] + page[3]) return
    if (Date.now() >= deadline)
      throw new Error(`${key} is not in view: ${JSON.stringify({ row, page })}`)
    await sleep(100)
  }
}

async function reply() {
  const first = 'Which shelf is empty?'
  const between = 'What do we tell the suppliers?'
  const answer = 'And who fills it up again?'
  let shelf = ''
  let from = 0

  await proves('let Bo answer, and then Ana, who leads', async () => {
    await openShop()
    // Longer than a quote, so that no name is in what the reply quotes.
    await writeInGroup('bo', `[REPLY:320] ${first}`)
    shelf = (await talkEnds([{ says: first }, { who: 'Bo', says: first }])).at(-1).id
    await groupAtRest()
    // It begins as Bo's does, so the press on the quote has to tell the two apart by who said it.
    await typeInto('crew-group-field', `[REPLY:600] ${between}`)
    await clickKey('crew-group-send')
    await talkEnds([{ says: between }, { who: 'Ana', says: between }])
    await groupAtRest()
    onlyAsked(first, ['bo'])
    onlyAsked(between, ['ana'])
    return await snapSettled('before-the-reply')
  })

  await proves('reply to the message of Bo: he is asked, and nobody else', async () => {
    from = (await talk()).length
    await clickKey((await pollStill('Reply', { key: `crew-reply-${shelf}` }, 20_000)).key)
    const strip = { key: 'crew-reply-strip', contains: 'Reply to Bo: the reader scrolls back' }
    await poll('what it answers, over the box', strip, 10_000)
    await typeInto('crew-group-field', `[REPLY:60] ${answer}`)
    const written = await snapSettled('reply-written')
    await clickKey('crew-group-send')
    await talkEnds([{ says: answer }, { who: 'Bo', says: answer }])
    await pollGone('the strip', { key: 'crew-reply-strip' }, 10_000)
    await groupAtRest()
    // Ana would have answered by now.
    await sleep(8_000)
    const rows = await talk()
    if (rows.length !== from + 2) throw new Error(`the reply left ${told(rows.slice(from))}`)
    onlyAsked(answer, ['bo'])
    const [{ text }] = asked(answer)
    if (!text.includes('> Bo: the reader scrolls back') || text.includes('@'))
      throw new Error(`Bo was asked: ${text}`)
    // Without Reply the same box asks Ana, so the check tells the two apart.
    await goesRed('the message without Reply', /went to ana, not to bo/, () =>
      onlyAsked(between, ['bo'])
    )
    return `${written}, ${await snapSettled('reply-answered')}`
  })

  await proves('see the quote over the words, and press it to get to the message', async () => {
    const id = (await talk())[from].id
    const quote = {
      key: `crew-quote-${id}`,
      role: 'button',
      contains: 'Show what Bo said: the reader'
    }
    await poll('the quote', quote, 10_000)
    const quotes = await countElements({ keyPrefix: 'crew-quote-' })
    if (quotes !== 1) throw new Error(`${quotes} messages have a quote`)
    await goesRed('a quote of Ana', /timed out/, () =>
      poll('', { ...quote, contains: 'Show what Ana said' }, 1_000)
    )
    // So low that the answered message is over the top, and the quote is not.
    await resizeWindow(WINDOW[0], 750)
    await sleep(1_500)
    await pollStill('the quote', quote, 15_000)
    await inView(quote.key, 0)
    const said = `crew-group-turn-${shelf}`
    await goesRed('the place before the press', /not in view/, () => inView(said, 0))
    const low = await snapSettled('quote')
    await clickKey(quote.key)
    await poll('the mark on the message', { key: 'crew-marked' }, 5_000)
    await inView(said, 10_000)
    const there = await snapSettled('quote-pressed')
    await resizeWindow(...WINDOW)
    return `${low}, ${there}`
  })

  await proves('find nothing of the reply in Month-end and in the own chats', () =>
    nowhereElse([answer, first], 'reply')
  )
}

async function journey() {
  await resizeWindow(...WINDOW)
  await sleep(400)
  await step('hire Ana and Bo and make two groups of them, which Ana leads', async () => {
    await toCrew()
    for (const name of PEOPLE) await hire(name)
    await createGroup('Month-end', MONTH)
    await createGroup('Shop team', SHOP)
    return await snapSettled('groups')
  })
  await part('a routine of the group', made)
  await part('a run that fails', fails)
  await part('a reply', reply)
  if (failed.length > 0) throw new Error(`${failed.length} part(s) failed. ${failed.join('; ')}`)
}

const title = 'Rune Crew: a routine of a group, and a reply in it'
await drive({ sock, out: resolve(outArg), prefix: 'group-', title }, journey)
