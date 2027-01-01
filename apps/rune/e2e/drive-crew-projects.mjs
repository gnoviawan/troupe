#!/usr/bin/env node
/**
 * The projects that the crew knows, driven through Rune's automation socket against the real host.
 *
 *   E2E_ASKED_LOG=<file> E2E_CHATS=<json> node drive-crew-projects.mjs <driver.sock> <out-dir>
 *
 * The runner starts a server and an app of its own for it, with the projects Roastery and Cellar and
 * their chats (`project-chats.ts`, whose ids are in E2E_CHATS). The person lets the crew know Roastery
 * alone. What Ana's AI was really given stands in `<file>`, with the blocks of the host (ASKED_LOG in
 * tests/e2e/fake-longrun-agent.ts). Each step also asks its checks for something that is not so
 * (`goesRed`), and `projects-summary.md` has what they said. Pictures are `projects-NN-name.png`.
 */

import { resolve } from 'node:path'
import {
  appears,
  asked,
  clickElement,
  clickKey,
  drive,
  fillHireForm,
  findElement,
  firstTurn,
  goesRed,
  keyPress,
  openHire,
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
  snapStill,
  tree,
  visible,
  waitForComposerReady
} from './drive-lib.mjs'

const [sock, outArg] = process.argv.slice(2)
if (!sock || !outArg || !process.env.E2E_ASKED_LOG || !process.env.E2E_CHATS) {
  console.error('usage: drive-crew-projects.mjs <driver.sock> <out-dir>, by run-crew-e2e.sh')
  process.exit(2)
}

const chats = JSON.parse(process.env.E2E_CHATS)
const WINDOW = [1440, 900]
const PHONE = [390, 844]
const PAGE = { key: 'crew-projects-page' }
const ROASTERY = { key: 'crew-project-e2e-roastery' }
const NONE = { key: 'crew-projects-none' }
const SHEET = { key: 'crew-projects-sheet-dialog' }
/** All that there is of the project that was not picked, and of the one that the fixture makes. */
const NEVER = ['cellar', 'count the bottles', chats.bottles, 'shop-site']
const BEFORE = 'What is new with us?'
const KNOWS = 'And what goes on today?'
const AGAIN = 'How far are we?'
const GONE = 'Anything else?'

async function toCrew() {
  if (await appears({ key: 'crew-settings-back' }, 500)) await clickKey('crew-settings-back')
  if (await appears({ key: 'crew-rail' }, 2_000)) return
  await keyPress('2', ['ctrl', 'shift'])
  await poll('the Crew rail', { key: 'crew-rail' }, 20_000)
}

async function toProjects() {
  await toCrew()
  await clickKey('crew-settings')
  await clickKey('crew-settings-nav-projects')
  await poll('the page Projects', PAGE, 20_000)
}

/** Asks Ana in her own chat and waits for the answer. */
async function ask(words) {
  await toCrew()
  await clickKey('crew-member-ana')
  await poll("Ana's page", { key: 'crew-member-about', text: 'About Ana' }, 20_000)
  await sendComposer(await waitForComposerReady(), `[REPLY:40] ${words}`)
  await poll('her answer', { contains: `Replied to: [REPLY:40] ${words}` }, 60_000)
}

/** What the host added to the one prompt that has `words`. */
function toldWith(words) {
  const prompts = asked(words)
  if (prompts.length !== 1) throw new Error(`“${words}” made ${prompts.length} prompts`)
  return prompts[0].told.join('\n')
}

/** Fails unless Ana was given each of `parts` with the prompt that has `words`. */
function wasTold(words, parts) {
  const told = toldWith(words)
  const block = told.split('<troupe-projects>')[1]?.split('</troupe-projects>')[0] ?? 'nothing'
  for (const part of parts)
    if (!block.includes(part)) throw new Error(`Ana was not told ${part}; of projects: ${block}`)
  return block.trim()
}

/** Fails when Ana was ever given one of `words`, in small or capital letters. */
function neverTold(words) {
  const all = asked('')
    .filter((one) => one.who === 'ana')
    .map((one) => one.told.join('\n').toLowerCase())
  if (all.length === 0) throw new Error('Ana was never asked')
  const found = words.find((word) => all.some((told) => told.includes(word.toLowerCase())))
  if (found) throw new Error(`Ana was told of ${found}`)
}

/** Fails when the page on screen has one of `words`. */
async function notOnPage(words) {
  const elements = await tree()
  const page = findElement(elements, PAGE)
  if (!page) throw new Error('the page Projects is not on screen')
  const inside = elements.filter((el) => el.path.startsWith(`${page.path}/`))
  const all = inside.map((el) => `${visible(el.text)}\n${visible(el.label)}`.toLowerCase())
  const found = words.find((word) => all.some((said) => said.includes(word.toLowerCase())))
  if (found) throw new Error(`the page has ${found}`)
}

const KNOWN = [
  '"Roastery"',
  '/roastery"',
  'on branch "winter-menu"',
  '1 file changed',
  'AGENTS.md',
  '"Print the labels", Fake Longrun, works now',
  '"Fix the oven page", Fake Longrun, ended',
  chats.oven,
  chats.labels
]

async function journey() {
  await resizeWindow(...WINDOW)
  await sleep(400)
  await proves(
    'hire Ana and ask her, before any project is picked: she knows of none',
    async () => {
      await toCrew()
      await openHire()
      await fillHireForm('Ana')
      await clickKey('crew-hire-save')
      await poll('Ana in the rail', { key: 'crew-member-ana' }, 20_000)
      await firstTurn('Ana')
      await ask(BEFORE)
      neverTold(['<troupe-projects>', 'roastery', chats.oven, ...NEVER])
      return ''
    }
  )

  await proves('pick Roastery on the page Projects, and not Cellar', async () => {
    await toProjects()
    await poll('that there is none', NONE, 20_000)
    const none = await snapSettled('none')
    await clickKey('crew-projects-add-open')
    await poll('the sheet', SHEET, 10_000)
    await poll('Cellar to pick', { key: 'crew-projects-pick-e2e-cellar' }, 10_000)
    await sleep(500)
    await clickKey('crew-projects-pick-e2e-roastery')
    const add = { key: 'crew-projects-add-go', contains: 'Add 1 project' }
    await poll('the button for one', add, 10_000)
    const sheet = await snapSettled('sheet')
    await clickKey('crew-projects-add-go')
    await pollGone('the sheet', SHEET, 15_000)
    await pollWithin('what goes on there', ROASTERY, { text: '1 chat at work' }, 30_000)
    await notOnPage(NEVER)
    await goesRed('Roastery as one that is not there', /the page has roastery/, () =>
      notOnPage(['roastery'])
    )
    const wide = await snapStill('picked')
    await resizeWindow(...PHONE)
    await sleep(1_000)
    await poll('Roastery at phone width', ROASTERY, 20_000)
    const phone = await snapStill('picked-phone')
    await resizeWindow(...WINDOW)
    await sleep(1_000)
    return `${none}, ${sheet}, ${wide}, ${phone}`
  })

  await proves(
    'ask Ana again: she is given Roastery with its chats, and nothing of the others',
    async () => {
      await ask(KNOWS)
      const block = wasTold(KNOWS, KNOWN)
      neverTold(NEVER)
      await goesRed('the prompt before', /of projects: nothing/, () => wasTold(BEFORE, KNOWN))
      await goesRed('a chat of Cellar', /was not told Count/, () =>
        wasTold(KNOWS, ['Count the bottles'])
      )
      await goesRed('Roastery as one she never heard of', /told of roastery/, () =>
        neverTold(['roastery'])
      )
      return `${await snapSettled('asked')}. She was given: ${block.replaceAll('\n', ' / ')}`
    }
  )

  await proves('take Roastery away, and bring it back with Undo', async () => {
    await toProjects()
    await poll('Roastery', ROASTERY, 15_000)
    await clickKey('crew-project-take-e2e-roastery')
    await poll('the notice', { text: 'Your crew no longer knows Roastery' }, 10_000)
    await poll('that there is none', NONE, 5_000)
    await goesRed('Roastery, which was taken away', /timed out/, () => poll('', ROASTERY, 300))
    const taken = await snap('taken')
    await clickElement(await poll('Undo', { text: 'Undo', role: 'button' }, 2_000))
    await pollWithin('Roastery again', ROASTERY, { text: '1 chat at work' }, 15_000)
    await pollGone('that there is none', NONE, 5_000)
    return `${taken}, ${await snapSettled('back')}`
  })

  await proves('restart the server and the app: the crew still knows Roastery', async () => {
    await server('off')
    await server('on')
    await restartApp()
    await resizeWindow(...WINDOW)
    await toProjects()
    await poll('Roastery', ROASTERY, 30_000)
    await notOnPage(NEVER)
    const page = await snapStill('after-restart')
    await toCrew()
    await clickKey('crew-member-ana')
    await poll('what she said before', { contains: `Replied to: [REPLY:40] ${KNOWS}` }, 30_000)
    // Her chat is opened anew, and a message box that is clicked meanwhile does not take the focus.
    await sleep(3_000)
    await ask(AGAIN)
    // The chat that worked was stopped with the server, which is news.
    wasTold(AGAIN, ['"Roastery"', chats.labels])
    neverTold(NEVER)
    return page
  })

  await proves('take it away for good: Ana is told so, and no name', async () => {
    await toProjects()
    await clickKey('crew-project-take-e2e-roastery')
    await poll('that there is none', NONE, 15_000)
    await sleep(2_000)
    await ask(GONE)
    wasTold(GONE, ['no longer count'])
    const told = toldWith(GONE)
    if (/roastery/i.test(told)) throw new Error(`Ana is still told of Roastery: ${told}`)
    await goesRed('the prompt before', /was not told no longer count/, () =>
      wasTold(AGAIN, ['no longer count'])
    )
    return await snapSettled('taken-for-good')
  })
}

const title = 'Rune Crew: the projects the crew knows'
await drive({ sock, out: resolve(outArg), prefix: 'projects-', title }, journey)
