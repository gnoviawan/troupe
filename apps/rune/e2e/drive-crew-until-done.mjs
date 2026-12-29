#!/usr/bin/env node
/**
 * A teammate that goes on with a job until it is done, and that learns how somebody wants work done,
 * driven through Rune's automation socket.
 *
 *   node apps/rune/e2e/drive-crew-until-done.mjs <driver.sock> <out-dir>
 *
 * The runner starts a server of its own for it, with two AIs (E2E_SECOND_AGENT=1), and a fresh app.
 * The scripted turns are in tests/e2e/fake-crew-turns.ts. The journey has parts that do not need each
 * other: a part that fails is told of, and the next one still runs. Pictures are
 * `until-done-NN-name.png`; the summary is `until-done-summary.md`.
 */

import { resolve } from 'node:path'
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
  pollStill,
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
  waitForComposerReady,
  writeInGroup
} from './drive-lib.mjs'

const [sock, outArg] = process.argv.slice(2)
if (!sock || !outArg) {
  console.error('usage: drive-crew-until-done.mjs <driver.sock> <out-dir>')
  process.exit(2)
}

const GROUP = 'Shop team'
const failed = []

/** Runs a part of the journey. What goes wrong in it ends the part, and the journey at its end. */
async function part(name, steps) {
  try {
    await steps()
  } catch (error) {
    failed.push(`${name}: ${error.message}`)
    log(`PART FAIL ${name}`)
    // A sheet or a menu that is still open would take the presses of the next part.
    for (let n = 0; n < 3; n += 1) await keyPress('Escape').catch(() => {})
    await toCrew().catch(() => {})
  }
}

async function toCrew() {
  if (await appears({ key: 'crew-rail' }, 1_000)) return
  await keyPress('2', ['ctrl', 'shift'])
  await poll('the Crew rail', { key: 'crew-rail' }, 20_000)
}

/**
 * Goes to the end of the talk that is open, as a person has to: after a press on a card the talk
 * stays where it is, and Send does not bring it to its end.
 */
async function toEnd() {
  const arrow = { keyPrefix: 'chat-latest-', role: 'button' }
  for (let tries = 0; tries < 3; tries += 1) {
    if (!(await appears(arrow, 500))) return
    const at = findElement(await tree(), arrow)
    if (at) await clickElement(at)
    await sleep(1_000)
  }
  await pollGone('the arrow to the end of the talk', arrow, 5_000)
}

/** Opens a teammate's own chat in Crew at its end, and gives its composer. */
async function openChat(member) {
  await toCrew()
  await clickKey(`crew-member-${member}`)
  // The page of the one before has the same keys, and is there until this one is drawn.
  const name = member[0].toUpperCase() + member.slice(1)
  const about = { key: 'crew-member-about', text: `About ${name}` }
  await poll(`the page of ${name}`, about, 20_000)
  const base = await waitForComposerReady()
  await toEnd()
  return base
}

const openGroup = async () => {
  await toCrew()
  await clickKey('crew-rail-group-shop-team')
  await poll('the message box of the group', { key: 'crew-group-field' }, 20_000)
}

/** The card of a job, found by its title. */
const cardOf = (goal) => ({ keyPrefix: 'crew-work-', role: 'group', text: goal })

/** Waits until the card says one of `words`. */
const says = (goal, words, timeoutMs) =>
  pollWithin(
    `the card “${goal}” to say ${[words].flat().join(' or ')}`,
    cardOf(goal),
    [words].flat().map((contains) => ({ contains })),
    timeoutMs
  )

async function idOf(goal, timeoutMs = 60_000) {
  const card = await poll(`the card “${goal}”`, cardOf(goal), timeoutMs)
  return card.key.slice('crew-work-'.length)
}

/** Fails unless as many parts of the card have the word `word` as `count`. */
async function partsAre(goal, word, count) {
  const elements = await tree()
  const card = findElement(elements, cardOf(goal))
  const words = elements.filter(
    (el) => el.path.startsWith(`${card?.path}/`) && findElement([el], { key: 'word', text: word })
  )
  if (words.length !== count) throw new Error(`${words.length} parts say ${word}, not ${count}`)
}

/** Presses a button of the card once the talk stands still, so that the press lands on it. */
async function pressCard(what, id) {
  const key = `crew-work-${what}-${id}`
  await pollStill(`the button ${key}`, { key }, 30_000)
  await clickKey(key)
}

/** Waits until the top of the card is in the part of the talk that is on screen. */
async function cardInView(goal, outer = { keyPrefix: 'chat-transcript-' }) {
  const deadline = Date.now() + 20_000
  for (;;) {
    const elements = await tree()
    const [card, talk] = [findElement(elements, cardOf(goal)), findElement(elements, outer)]
    if (card && talk) {
      const [top, begin, end] = [card.rect[1], talk.rect[1], talk.rect[1] + talk.rect[3]]
      if (top >= begin - 1 && top + 40 <= end) return
    }
    if (Date.now() >= deadline)
      throw new Error(
        `the card “${goal}” is not in view: card ${JSON.stringify(card?.rect)}, talk ${JSON.stringify(talk?.rect)}`
      )
    await sleep(150)
  }
}

/** Asks whether the host ever said `words` in the chat that is open, and requires `answer`. */
async function askTold(send, words, answer) {
  const said = {
    never: `Nobody told me of “${words}” in this chat.`,
    told: `I was told of “${words}” in this chat.`,
    before: `I was told of “${words}” in this chat, and it no longer counts.`
  }
  // The same may have been asked here before, so only a new answer counts.
  const answers = async () => {
    const elements = await tree()
    const count = (contains) => elements.filter((el) => findElement([el], { contains })).length
    return Object.fromEntries(Object.entries(said).map(([name, line]) => [name, count(line)]))
  }
  const before = await answers()
  await send(`[TOLD:${words}]`)
  const deadline = Date.now() + 60_000
  for (;;) {
    const now = await answers()
    const news = Object.keys(said).filter((name) => now[name] > before[name])
    if (news.includes(answer)) return
    if (news.length > 0) throw new Error(`asked for “${words}” the AI says: ${said[news[0]]}`)
    if (Date.now() >= deadline) throw new Error(`no answer to the question about “${words}”`)
    await sleep(150)
  }
}

const hire = async (name) => {
  await openHire()
  await fillHireForm(name)
  await clickKey('crew-hire-save')
  await poll(`${name} in the crew rail`, { key: `crew-member-${name.toLowerCase()}` }, 20_000)
  await firstTurn(name)
}

const SUPPLIERS = 'Find five bean suppliers'

async function untilDone() {
  let base = ''
  let id = ''

  await step('see Ana end at 2 of 5 and offer to go on', async () => {
    base = await openChat('ana')
    await sendComposer(base, 'Find five bean suppliers for our shop. [JOB:suppliers]')
    id = await idOf(SUPPLIERS)
    await says(SUPPLIERS, 'Not done yet, 2 of 5.')
    await says(SUPPLIERS, 'Ana can keep going until it is done.')
    await says(SUPPLIERS, 'Each one uses your plan like a message you send.')
    await partsAre(SUPPLIERS, 'Done', 2)
    await partsAre(SUPPLIERS, 'Not yet', 3)
    await poll('her answer over it', { contains: '2 of 5 are done: Aceh Highland' }, 10_000)
    return await snapStill('job-offer')
  })

  await step('press Keep going and see the first round', async () => {
    await pressCard('go', id)
    await says(SUPPLIERS, '2 of 5 · round 1 of 10', 30_000)
    await poll('Stop on the card', { key: `crew-work-stop-${id}` }, 10_000)
    await poll('that Ana works', { keyPrefix: 'crew-working-' }, 10_000)
    return await snapSettled('job-round-1')
  })

  await step('write in the middle of the round and be answered before the next', async () => {
    await sendComposer(base, 'Is Toraja Utara one of them? [DURATION:6]')
    await poll('the message that waits', { keyPrefix: `${base}-queue-row-` }, 10_000)
    // Its list opens over the box, and the round has seconds left.
    await sleep(700)
    const waits = await snapSettled('job-message-waits')
    await says(SUPPLIERS, '3 of 5 · goes on after your message', 60_000)
    const first = await snapSettled('job-message-first')
    // Its own end: her first turn took 2 s, and is not in the tree when it is far off screen.
    const ends = [{ contains: 'over 6s]' }, { contains: 'over 7s]' }]
    await pollAny('the end of the answer to the message', ends, 60_000)
    // The answer to the person stands before the second round began to answer.
    if (await countElements({ contains: 'New: Bajawa Union' }))
      throw new Error('the second round answered before the message was')
    return `${waits}, ${first}`
  })

  await step('close the app between two rounds and find the job at work', async () => {
    await restartApp()
    await resizeWindow(1200, 1050)
    await pollAny('a workspace', [{ key: 'crew-rail' }, { key: 'code-crew-section' }], 60_000)
    base = await openChat('ana')
    // Nobody pressed anything: the computer began the round while no app was open, or right after.
    await says(SUPPLIERS, ['3 of 5 · round 2 of 10', '4 of 5 ·'], 60_000)
    return await snapSettled('job-after-restart')
  })

  await step('find the job on Today and go from its row to the card', async () => {
    await clickKey('crew-nav-Today')
    const row = { key: `crew-today-row-job-${id}` }
    const now = { key: 'crew-today-working-now' }
    await pollWithin('the job under Working now', now, { contains: SUPPLIERS }, 20_000)
    await pollWithin('how far it is', row, [{ text: '3 of 5' }, { text: '4 of 5' }], 10_000)
    // Not still: the mark of a job at work turns all the time, and the job must not end meanwhile.
    const today = await snapSettled('job-today-working')
    await pollStill('the row of the job', row, 20_000)
    await clickKey(row.key)
    await cardInView(SUPPLIERS)
    return `${today}, ${await snapSettled('job-from-today')}`
  })

  await step('see the job done, 5 of 5, and read an earlier round and a proof', async () => {
    await says(SUPPLIERS, 'Done, 5 of 5 · 3 rounds', 90_000)
    await partsAre(SUPPLIERS, 'Done', 5)
    await poll('the whole result', { contains: 'All 5 are here: Aceh Highland' }, 20_000)
    const done = await snapStill('job-done')
    if (await countElements({ contains: 'New: Kintamani Growers.' }))
      throw new Error('the first round stands in the talk, beside its row on the card')
    await says(SUPPLIERS, 'What Ana did · 2 earlier rounds')
    await pressCard('earlier', id)
    await poll('the first round', { contains: 'New: Kintamani Growers.' }, 10_000)
    const wrote = 'New: Bajawa Union. You wrote in between, and I answered that first.'
    await poll('that the second round was told of the message', { contains: wrote }, 10_000)
    const rounds = await snapStill('job-earlier-rounds')
    await pressCard('earlier', id)
    await pollStill('the first part', { key: `crew-work-part-${id}-0` }, 20_000)
    await clickKey(`crew-work-part-${id}-0`)
    await says(SUPPLIERS, 'suppliers/aceh-highland.md')
    return `${done}, ${rounds}, ${await snapStill('job-proof')}`
  })
}

const REVIEWS = 'Answer the open shop reviews'

/** The button over the talk that leads back to a card out of view. */
const away = (id) => ({ key: `crew-apart-work-${id}` })

async function stuck() {
  let id = ''

  await step('see the card between two rounds that bring nothing new', async () => {
    const base = await openChat('ana')
    await sendComposer(base, 'Answer the open reviews on our shop page. [JOB:reviews]')
    id = await idOf(REVIEWS)
    await pressCard('go', id)
    await says(REVIEWS, '1 of 3 · round 1 of 10', 30_000)
    await poll('that Ana works', { keyPrefix: 'crew-working-' }, 10_000)
    await pollGone('that Ana works', { keyPrefix: 'crew-working-' }, 30_000)
    // Nobody works now, and the card alone says that it goes on.
    await says(REVIEWS, '1 of 3 · round 1 of 10', 3_000)
    return await snapSettled('stuck-between-rounds')
  })

  await step('see that Ana is stuck after three rounds', async () => {
    await says(REVIEWS, 'Ana is stuck', 90_000)
    await says(REVIEWS, '3 rounds brought nothing new. 1 of 3 so far.')
    await says(REVIEWS, 'Try 5 more rounds')
    return await snapStill('stuck-card')
  })

  await step('lose the card behind a long answer and come back to it by its button', async () => {
    await sendComposer(await waitForComposerReady(), 'Tell me more about Toraja. [REPLY:6000]')
    await poll('the long answer', { contains: 'the reader scrolls back' }, 60_000)
    const said = { ...away(id), contains: `${REVIEWS}, 1 of 3, needs you` }
    await poll('the button over the talk', said, 20_000)
    const lost = await snapStill('stuck-card-away')
    await clickKey(said.key)
    await cardInView(REVIEWS)
    await pollGone('the button over the talk', away(id), 10_000)
    return `${lost}, ${await snapStill('stuck-card-back')}`
  })

  await step('find it in Needs you on Today and go from there to the card', async () => {
    // From the end of the talk, where the card is out of view.
    await clickElement(
      await pollStill('the way to the end', { keyPrefix: 'chat-latest-', role: 'button' }, 10_000)
    )
    await poll('the button over the talk again', away(id), 15_000)
    await clickKey('crew-nav-Today')
    await pollWithin('the job in Needs you', { key: 'crew-waiting' }, { contains: REVIEWS }, 20_000)
    const today = await snapStill('stuck-today')
    const look = { key: `crew-today-answer-job-${id}` }
    await pollStill('Look on Today', look, 20_000)
    await clickKey(look.key)
    await cardInView(REVIEWS)
    return `${today}, ${await snapStill('stuck-from-today')}`
  })

  await step('find the same card in Code and press Stop here', async () => {
    await keyPress('1', ['ctrl', 'shift'])
    await poll('the Crew section in Code', { key: 'code-crew-section' }, 20_000)
    await clickKey('crew-member-ana')
    await poll("Ana's card over the chat", { key: 'code-crew-card-ana' }, 30_000)
    // The talk opens at its end, where the button leads to the card as it does in Crew.
    await pollStill('the button over the talk in Code', away(id), 20_000)
    await clickKey(away(id).key)
    await cardInView(REVIEWS)
    await pollGone('the button over the talk', away(id), 15_000)
    await says(REVIEWS, 'Stop here')
    const code = await snapStill('stuck-code')
    await pressCard('stop', id)
    await says(REVIEWS, 'Stopped by you at 1 of 3', 20_000)
    const stopped = await snapStill('stuck-stopped')
    await toCrew()
    return `${code}, ${stopped}`
  })
}

const STOCK = 'Count the stock'

async function stopWithSubAgent() {
  await step('stop Ana in the chat while a sub-agent of the round works', async () => {
    const base = await openChat('ana')
    await sendComposer(base, 'Count the stock of the shop. [JOB:stock]')
    const id = await idOf(STOCK)
    await pressCard('go', id)
    await pollAny(
      'the sub-agent',
      [{ contains: 'Somebody counts the cups for me' }, { contains: 'SUBAGENT_FAILED=' }],
      90_000
    )
    if (await countElements({ contains: 'SUBAGENT_FAILED=' }))
      throw new Error('the sub-agent did not start; its answer is in the talk')
    const works = await snapSettled('sub-agent-works')
    // Stop has the place of Send while nothing is typed.
    await poll('Stop in the message box', { key: `${base}-send`, text: 'Stop Ana' }, 10_000)
    await clickKey(`${base}-send`)
    await says(STOCK, 'Stopped by you at 1 of 3', 60_000)
    // The sub-agent ends after 12 s and tells Ana so. That must begin no round.
    await sleep(25_000)
    await says(STOCK, 'Stopped by you at 1 of 3', 1_000)
    return `${works}, ${await snapSettled('sub-agent-stopped')}`
  })
}

/** The own chat's skills: a correction, Undo, a suggestion that is kept, its use, a gift, the switch. */
async function skills() {
  let base = ''
  const learned = { keyPrefix: 'crew-learned-undo-' }

  await step('correct Ana and see under her answer what she learned', async () => {
    base = await openChat('ana')
    await sendComposer(base, 'Always put the total on top. [LEARN:invoices]')
    await poll('what she learned', { contains: 'Learned: “Monthly invoices”' }, 60_000)
    const line = await snapStill('skill-learned')
    const change = (await pollStill('Undo', learned, 20_000)).key.slice(learned.keyPrefix.length)
    await clickKey(`crew-learned-one-${change}-open`)
    await poll('why', { contains: 'Because you wrote: “Always put the total on top.”' }, 10_000)
    await poll('a step', { contains: 'List what was bought, one line each.' }, 10_000)
    return `${line}, ${await snapStill('skill-learned-open')}`
  })

  await step('press Undo and see it taken back', async () => {
    await clickKey((await pollStill('Undo', learned, 20_000)).key)
    await poll('that it is taken back', { contains: 'Taken back: “Monthly invoices”' }, 20_000)
    return await snapStill('skill-taken-back')
  })

  await step('check the second one of the day in its sheet and keep it', async () => {
    await sendComposer(base, 'Write the price first on every label. [LEARN:labels]')
    await poll('the suggestion', { contains: 'Ana suggests a skill' }, 60_000)
    const check = await pollStill('Check it', { keyPrefix: 'crew-talk-skill-check-' }, 20_000)
    const card = await snapStill('skill-suggested')
    await clickKey(check.key)
    await poll('the sheet', { key: 'crew-skill-sheet-dialog' }, 10_000)
    await pollStill('Keep it', { key: 'crew-skill-keep' }, 20_000)
    const sheet = await snapStill('skill-sheet')
    await clickKey('crew-skill-keep')
    await pollGone('the sheet', { key: 'crew-skill-sheet-dialog' }, 20_000)
    await poll('that it is kept', { contains: 'You kept this skill.' }, 10_000)
    return `${card}, ${sheet}, ${await snapStill('skill-kept')}`
  })

  await step('see in Detailed which skill Ana followed', async () => {
    await sendComposer(base, 'Make a label for the Gayo. [FOLLOW:labels]')
    await poll('her answer', { contains: 'Done in 2 steps, as you want it.' }, 60_000)
    await clickKey('crew-mode/1')
    await poll('the skill in the steps', { contains: 'Followed a skill · Shelf labels' }, 20_000)
    const detailed = await snapStill('skill-followed')
    await clickKey('crew-mode/0')
    return detailed
  })

  const aboutSkills = async () => {
    await clickKey('crew-member-about')
    await clickKey('crew-about-tab-abilities')
    await poll('the skills in About', { key: 'crew-about-skills-card' }, 20_000)
  }

  await step("give the skill to Bo from Ana's About", async () => {
    await aboutSkills()
    const inCard = { key: 'crew-about-skills-card' }
    await pollWithin('the kept skill', inCard, { text: 'Shelf labels' }, 10_000)
    const all = await tree()
    const card = findElement(all, inCard)
    const rows = all.filter((el) => el.path.startsWith(`${card?.path}/`))
    if (findElement(rows, { contains: 'Monthly invoices' }))
      throw new Error('the skill that was taken back is in About')
    const about = await snapStill('skill-about')
    const toggle = { keyPrefix: 'crew-skill-switch-', text: 'Shelf labels' }
    const id = (await pollStill('its switch', toggle, 10_000)).key.slice(toggle.keyPrefix.length)
    // The name, not the switch that is called the same.
    const name = { role: 'text', text: 'Shelf labels' }
    await clickElement(await pollWithin('its name', { key: `crew-skill-${id}` }, name, 10_000))
    await poll('the sheet', { key: 'crew-skill-sheet-dialog' }, 10_000)
    await pollStill('the menu of the skill', { key: 'crew-skill-more' }, 20_000)
    await clickKey('crew-skill-more')
    const give = { role: 'menuitem', contains: 'Give to a teammate' }
    await clickElement(await pollStill('Give to a teammate', give, 10_000))
    await pollStill('Bo in the list', { key: 'crew-skill-give-to-bo' }, 10_000)
    await clickKey('crew-skill-give-to-bo')
    const who = await snapSettled('skill-give')
    await clickKey('crew-skill-give-go')
    await poll('that Bo has it', { contains: 'Bo has it too.' }, 20_000)
    const has = await snapSettled('skill-given')
    await keyPress('Escape')
    await pollGone('the sheet', { key: 'crew-skill-sheet-dialog' }, 10_000)
    return `${about}, ${who}, ${has}`
  })

  await step('switch the skill off for Ana, who then has none of it', async () => {
    await askInOwnChat('ana', 'Shelf labels', 'told')
    await aboutSkills()
    const toggle = await pollStill(
      'the switch',
      { keyPrefix: 'crew-skill-switch-', text: 'Shelf labels' },
      10_000
    )
    await clickKey(toggle.key)
    await sleep(1_500)
    const off = await snapStill('skill-off')
    await askInOwnChat('ana', 'Shelf labels', 'before')
    return `${off}, ${await snapSettled('skill-off-told')}`
  })

  await step("find Bo's copy in his About, and that he is told of it", async () => {
    await openChat('bo')
    await aboutSkills()
    const inCard = { key: 'crew-about-skills-card' }
    await pollWithin('the skill', inCard, { text: 'Shelf labels' }, 10_000)
    await pollWithin('who gave it', inCard, { contains: 'From Ana' }, 10_000)
    const about = await snapStill('skill-from-ana')
    await askInOwnChat('bo', 'Shelf labels', 'told')
    return about
  })
}

async function askInOwnChat(member, words, answer) {
  const base = await openChat(member)
  await askTold((text) => sendComposer(base, text), words, answer)
}

const askAnaInGroup = (words, answer) => askTold((text) => writeInGroup('ana', text), words, answer)

const PRICES = 'Make the price table'
const MENU = 'Write the new menu'

/** A group that keeps to itself. */
async function privateGroup() {
  await step('make the group Shop team, which keeps to itself', async () => {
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
    await clickKey('crew-rail-group-shop-team')
    await clickKey('crew-group-about')
    await pollStill('the switch for their own chats', { key: 'crew-group-told' }, 15_000)
    await clickKey('crew-group-told')
    await sleep(1_500)
    return await snapStill('group-keeps-to-itself')
  })

  await step('see a job of the group through its last look to its last answer', async () => {
    await clickKey('crew-nav-Today')
    await openGroup()
    await typeInto('crew-group-field', 'Make the price table for the shop. [JOB:prices]')
    await clickKey('crew-group-send')
    const id = await idOf(PRICES)
    await says(PRICES, 'Not done yet, 1 of 3.')
    const offer = await snapStill('group-job-offer')
    await pressCard('go', id)
    await says(PRICES, '3 of 3 · Ana checks it once more', 90_000)
    const look = await snapSettled('group-job-last-look')
    await says(PRICES, "Done, 3 of 3. 1 is only Ana's word.", 60_000)
    await partsAre(PRICES, 'Done · not checked', 1)
    await poll(
      'the last answer',
      { contains: 'I looked at each once more. All 3 are here' },
      20_000
    )
    if (await countElements({ contains: 'New: Prices of the drinks.' }))
      throw new Error('the first round stands in the talk, beside its row on the card')
    await says(PRICES, 'What Ana did · 2 earlier rounds')
    return `${offer}, ${look}, ${await snapStill('group-job-done')}`
  })

  await step('give Bo another AI while a job of the group goes on, and see it done', async () => {
    await writeInGroup('bo', 'Write the new menu. [JOB:menu]')
    const id = await idOf(MENU)
    await pressCard('go', id)
    await says(MENU, '1 of 3 · round 1 of 10', 30_000)
    await clickKey('crew-member-bo')
    await clickKey('crew-member-about')
    await clickKey('crew-about-tab-brain')
    await clickKey('crew-brain-change')
    await clickKey('crew-runs-on')
    const other = { role: 'menuitemradio', text: 'Fake Second' }
    await clickElement(await poll('the other AI', other, 10_000))
    const pick = await snapSettled('other-ai')
    await clickKey('crew-hire-save')
    await pollGone('the form', { key: 'crew-hire-dialog' }, 30_000)
    const runs = { key: 'crew-brain-agent' }
    await pollWithin('the other AI on his page', runs, { contains: 'Fake Second' }, 20_000)
    await openGroup()
    await says(MENU, 'Done, 3 of 3 · 2 rounds', 150_000)
    // The job went on in a new chat, and its first round is behind the row as ever.
    await says(MENU, 'What Bo did · 1 earlier round')
    if (await countElements({ contains: 'New: Tea.' }))
      throw new Error('the first round stands in the talk, beside its row on the card')
    await poll('the whole menu', { contains: 'All 3 are here: Coffee, Tea, Cakes' }, 20_000)
    const done = await snapStill('other-ai-done')
    // Detailed names what he thinks with now, also beside what he said before.
    await clickKey('crew-mode/1')
    await poll('the other AI beside his name', { contains: 'Fake Second' }, 15_000)
    const detailed = await snapStill('other-ai-detailed')
    await clickKey('crew-mode/0')
    return `${pick}, ${done}, ${detailed}`
  })

  await step('let Ana note and learn something in the group', async () => {
    await writeInGroup('ana', '[REMEMBER:Rent goes up in May]')
    await poll('the note', { contains: 'Remembered: “Rent goes up in May”' }, 60_000)
    await writeInGroup('ana', 'Count the notes before the coins. [LEARN:till]')
    const line = 'Learned: “Counting the till” · only for Shop team'
    await poll('what she learned', { contains: line }, 60_000)
    const shot = await snapStill('group-learned')
    // The other half of the proof: here she is told, so the question finds what there is.
    await askAnaInGroup('Counting the till', 'told')
    await askAnaInGroup('Rent goes up in May', 'told')
    return `${shot}, ${await snapStill('group-told')}`
  })

  await step('find nothing of the group in what Ana is told in her own chat', async () => {
    for (const words of ['Counting the till', 'Rent goes up in May', PRICES])
      await askInOwnChat('ana', words, 'never')
    if (findElement(await tree(), cardOf(PRICES)))
      throw new Error("the job of the group has a card in Ana's own chat")
    return await snapStill('own-chat-knows-nothing')
  })

  await step('see the card of the group and the own chat at phone width', async () => {
    await openGroup()
    await resizeWindow(390, 844)
    await poll('the message box', { key: 'crew-group-field' }, 15_000)
    return await snapStill('phone-group')
  })
}

async function journey() {
  await resizeWindow(1200, 1050)
  await sleep(400)
  await step('hire Ana and Bo', async () => {
    await toCrew()
    await hire('Ana')
    await hire('Bo')
    return await snapSettled('hired')
  })
  await part('a job until it is done', untilDone)
  await part('a job that is stuck', stuck)
  await part('Stop with a sub-agent at work', stopWithSubAgent)
  await part('skills', skills)
  await part('a group that keeps to itself', privateGroup)
  if (failed.length > 0) throw new Error(`${failed.length} part(s) failed. ${failed.join('; ')}`)
}

const title = 'Rune Crew: until it is done, and skills'
await drive({ sock, out: resolve(outArg), prefix: 'until-done-', title }, journey)
