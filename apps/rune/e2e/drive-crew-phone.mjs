#!/usr/bin/env node
/**
 * A person who writes with the crew from Telegram on the phone, driven through Rune's automation socket
 * on one side and a stand-in for the messenger on the other.
 *
 *   node apps/rune/e2e/drive-crew-phone.mjs <driver.sock> <out-dir>
 *
 * The runner starts a server of its own for it that asks the stand-in (`fake-messenger.ts`) and not the
 * real messenger, with the apps Mail and Bank (`check-apps.ts`), and a fresh app. What a teammate does
 * goes by words of the message: tests/e2e/fake-phone-turns.ts and fake-check-turns.ts. An address with a
 * letter more is never written here, because writing one in Troupe makes it known. What was written on
 * the phone and counts later is in `phone-late-orders.mjs`.
 *
 * Env: E2E_MESSENGER_PORT, E2E_SENT (what the apps really sent), E2E_SERVER_DIR and E2E_FIXTURE_PID (to
 * take the server off and start it again), E2E_APP_PID. Each step's evidence is a picture of the app and
 * what stood on the phone. Pictures are `phone-NN-name.png`; the summary is `phone-summary.md`.
 */

import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import {
  appears,
  clickElement,
  clickKey,
  countElements,
  drive,
  fillHireForm,
  firstTurn,
  keyPress,
  openHire,
  poll,
  pollCount,
  pollGone,
  pollWithin,
  sendComposer,
  sleep,
  snapSettled,
  snapStill,
  step,
  TURN_END,
  type,
  typeInto,
  visible
} from './drive-lib.mjs'
import {
  ALMOST,
  asksWith,
  bothWidths,
  failed,
  has,
  hasNot,
  inSteps,
  isConnected,
  isFromPhone,
  KEY,
  offFor,
  onceInApp,
  openChat,
  order,
  out,
  part,
  REJECT,
  RIGHT,
  refuseAll,
  refuses,
  resize,
  SEND,
  same,
  sent,
  serverDir,
  sock,
  stands,
  stepsUnderMessage,
  stillSent,
  toCrew,
  toPhonePage,
  WIDE,
  WRONG_KEY,
  wasSent
} from './phone-app.mjs'
import { countsLater, makesRoutine, notFromThere, runsRoutine } from './phone-late-orders.mjs'
import {
  becomes,
  both,
  DINA,
  does,
  fails,
  hears,
  lineBreaks,
  noticeOf,
  once,
  presses,
  STRANGER,
  said,
  strangerWrites,
  talkOf,
  there,
  words,
  writes
} from './phone-lib.mjs'

// The parts.

const hire = async (name, runsOn) => {
  await openHire()
  await fillHireForm(name, runsOn)
  await clickKey('crew-hire-save')
  await poll(`${name} in the crew rail`, { key: `crew-member-${name.toLowerCase()}` }, 20_000)
  await firstTurn(name)
}

/** Lets `names` use the app Mail, and leaves its sheet open. */
async function giveMail(...names) {
  await clickKey('crew-settings')
  await clickKey('crew-settings-nav-apps')
  await clickKey('crew-app-mail')
  for (const name of names) {
    const toggle = `crew-app-member-${name.toLowerCase()}-switch`
    await stands(`the switch for ${name}`, { key: toggle }, 15_000)
    await clickKey(toggle)
    await pollWithin(
      `${name} on the card behind the sheet`,
      { key: 'crew-app-mail' },
      { contains: name },
      15_000
    )
  }
}

async function closeSheet() {
  await keyPress('Escape')
  await pollGone('the sheet', { key: 'crew-app-sheet-dialog' }, 10_000)
}

async function group(name, id, keepsToItself) {
  await toCrew()
  await clickKey('crew-group-new')
  await poll('the new group form', { key: 'crew-group-form-dialog' }, 10_000)
  await sleep(500)
  await typeInto('crew-group-name', name)
  await clickKey('crew-group-pick-ana')
  await clickKey('crew-group-pick-bo')
  await poll('the first one picked as the lead', { text: 'Ana decides' }, 10_000)
  await clickKey('crew-group-create')
  await pollGone('the new group form', { key: 'crew-group-form-dialog' }, 15_000)
  await poll(`${name} in the rail`, { key: `crew-rail-group-${id}` }, 15_000)
  if (!keepsToItself) return
  await clickKey(`crew-rail-group-${id}`)
  await clickKey('crew-group-about')
  await stands('the switch for their own chats', { key: 'crew-group-told' }, 15_000)
  await clickKey('crew-group-told')
  await sleep(1_500)
}

async function setUp() {
  await step('hire Ana and Bo, and give both the app Mail', async () => {
    await toCrew()
    await hire('Ana')
    await hire('Bo')
    await giveMail('Ana', 'Bo')
    const shot = await snapSettled('both-have-mail')
    await closeSheet()
    return shot
  })

  await step('let Bo act without asking, and make the groups Front desk and Payroll', async () => {
    await openChat('bo')
    await clickKey('crew-member-about')
    await clickKey('crew-about-tab-brain')
    const mode = { key: 'crew-brain-mode-segmented' }
    await stands('how Bo acts', mode, 15_000)
    await clickElement(await pollWithin('Without asking', mode, { text: 'Without asking' }, 10_000))
    await poll('what that means', { key: 'crew-brain-allow-warning' }, 15_000)
    const shot = await snapSettled('bo-without-asking')
    await clickKey('crew-about-back')
    await group('Front desk', 'front-desk', false)
    await group('Payroll', 'payroll', true)
    return `${shot}, ${await snapSettled('payroll-keeps-to-itself')}`
  })
}

async function connects() {
  const field = 'crew-your-phone-key'
  await both('read the page Your phone, and paste a wrong key', async () => {
    await toPhonePage()
    const first = await bothWidths('your-phone', { key: 'crew-your-phone-make' })
    await typeInto(field, WRONG_KEY)
    await clickKey('crew-your-phone-connect')
    const refused = { contains: "Telegram doesn't know this key." }
    await poll('that the key is wrong', refused, 30_000)
    return `${first}, ${await bothWidths('wrong-key', refused)}`
  })

  let code = ''
  await both('paste the right key and get a code', async () => {
    await clickKey(field)
    await poll('the field with focus', { key: field, focused: true }, 10_000)
    await keyPress('a', ['ctrl'])
    await type(KEY)
    await poll('the right key alone', { key: field, text: KEY }, 10_000)
    await clickKey('crew-your-phone-connect')
    await poll(
      'that the key is taken',
      { contains: 'Your contact there is @kopi_crew_bot.' },
      30_000
    )
    code = visible((await poll('the code', { key: 'crew-your-phone-code' }, 20_000)).text).trim()
    const shots = await bothWidths('the-code', { key: 'crew-your-phone-code' })
    const { about, calls } = await there()
    const asked = calls.filter((one) => one.method === 'getMe').map((one) => one.status)
    same('what the two keys got', [...new Set(asked)], [401, 200])
    if (!about.description || !about.commands?.length)
      throw new Error('nothing stands in the empty talk')
    const menu = about.commands.map((one) => `/${one.command}: ${one.description}`).join('; ')
    return `${shots}. In the empty talk: “${about.description}” Menu: ${menu}`
  })

  await both('say hello, after a stranger tried', async () => {
    await strangerWrites('/start abcdefgh')
    await strangerWrites('Hello, let me in')
    await sleep(3_000)
    if (!(await appears({ key: 'crew-your-phone-code' }, 1_000)))
      throw new Error('the code is gone after a wrong hello')
    await writes(code)
    await isConnected()
    const hi = await hears('greeting', 'Hi Dina, this is your crew: Ana and Bo.', 20_000)
    has(hi, 'Begin with a name, like this: Ana,')
    // The code is used up, also for the one who saw it.
    await strangerWrites(`/start ${code}`)
    return await bothWidths('connected', { key: 'crew-your-phone-state' })
  })
}

async function forWhom() {
  await both('write without a name, and pick Ana', async () => {
    const mine = await writes('What is still open for tomorrow?')
    const asks = await hears('question for whom it is', 'For whom is this?', 30_000)
    same('who can be picked', words(asks.buttons), ['Ana', 'Bo'])
    await presses(asks, 'Ana')
    const told = await becomes(
      'said for whom it is',
      asks.id,
      (one) => one.text === 'This is for Ana.'
    )
    same('its buttons', told.buttons, [])
    const answer = await hears('answer', 'The milk order and the new menu.')
    has(answer, 'Ana\n')
    same('what it answers', answer.answers, mine)
    await openChat('ana')
    await onceInApp('her answer', 'The milk order and the new menu.')
    await poll('where the message is from', { text: 'from Telegram' }, 15_000)
    return await snapStill('for-whom')
  })
}

async function question() {
  await both('ask Ana by name, and find both in her chat, once each', async () => {
    await openChat('ana')
    const text = 'Ana, how many cups did we sell today?'
    await writes(text)
    const answer = 'We sold 48 cups, six more than yesterday.'
    await hears('answer', answer)
    await once('her answer', answer)
    await onceInApp('the question', 'how many cups did we sell today?')
    await onceInApp('her answer', answer)
    await poll('where the message is from', { text: 'from Telegram' }, 15_000)
    return await bothWidths('question', { contains: answer })
  })

  await both('get a table there', async () => {
    await writes('Ana, what did the two roasters ask for?')
    const answer = await hears('table', 'North Coffee | Rp 176.500 | Rp 210.000')
    has(answer, 'Here is what they ask for one kilo:', 'North Coffee is cheaper for Gayo.')
    hasNot(answer, '---')
    return await snapStill('table')
  })
}

async function mail() {
  await step('write the address of the roaster in Troupe', async () => {
    // A new address has no Send on the phone, also when it was typed there.
    const base = await openChat('ana')
    await sendComposer(base, `We buy our beans from ${RIGHT}`)
    await pollCount('the end of her turn', TURN_END, 2, 60_000)
    return await snapStill('address-in-troupe')
  })

  await both('allow a mail on the phone, and see it go out once as it stood there', async () => {
    await openChat('ana')
    const count = sent('mail').length
    const what = '12 kg of Gayo'
    await writes(`Ana, send our order for ${what} to ${RIGHT}`)
    const asks = await hears('request', asksWith(what))
    same('its buttons', words(asks.buttons), ['Send', "Don't send"])
    has(asks, 'Ana\n', ...Object.values(order(what)))
    await stands('the card in Troupe', { keyPrefix: SEND }, 20_000)
    const card = await snapStill('mail-asks')
    await stillSent(count)
    same('the notice', await presses(asks, 'Send'), 'Allowed to send')
    const told = await becomes('said that it was sent', asks.id, (one) =>
      one.text.endsWith('Allowed to send')
    )
    same('its buttons', told.buttons, [])
    same('what went out', await wasSent(count + 1), order(what))
    await hears('that it is out', `The order for ${what} is out.`)
    await pollGone('the card', { keyPrefix: SEND }, 15_000)
    await inSteps('who allowed it', 'Allowed to send · from Telegram')
    return `${card}, ${await bothWidths('mail-allowed', { contains: 'Allowed to send · from Telegram' })}`
  })

  await both(
    'have the line break right after a request arrived: it is there twice, and goes out once',
    async () => {
      const count = sent('mail').length
      const what = '2 kg of Toraja'
      await fails('sendMessage', { how: 'breaks_after' })
      await writes(`Ana, and ${what} please`)
      await hears('request that came twice', asksWith(what), 60_000, 2)
      const [first, second] = await said(asksWith(what))
      same('the notice', await presses(first, 'Send'), 'Allowed to send')
      same('what went out', await wasSent(count + 1), order(what))
      await becomes('lost its buttons', second.id, (one) => one.buttons.length === 0)
      const left = await becomes('was looked at', first.id, () => true)
      // The host never heard the number of the first one. A press there comes too late.
      if (left.buttons.length > 0)
        same('a late press', await presses(first, 'Send'), 'No longer waiting')
      await stillSent(count + 1)
      await hears('that it is out', `The order for ${what} is out.`)
      return `The first one ${left.buttons.length > 0 ? 'kept its buttons' : 'lost its buttons too'}. ${await snapStill('line-broke')}`
    }
  )

  await both('have the line break in the moment of Send: it goes out once', async () => {
    const count = sent('mail').length
    const what = '3 kg of Kintamani'
    await writes(`Ana, and ${what}`)
    const asks = await hears('request', asksWith(what))
    let press = ''
    await lineBreaks(async () => {
      // The press reaches the host, and the line breaks before the host has it whole.
      await fails('getUpdates', { how: 'breaks_after' })
      ;({ press } = await does({ do: 'presses', on: asks.id, words: 'Send' }))
    })
    const notice = await noticeOf(press)
    same('the notice', notice, 'Allowed to send')
    same('what went out', await wasSent(count + 1), order(what))
    await becomes('said that it was sent', asks.id, (one) => one.text.endsWith('Allowed to send'))
    await hears('that it is out', `The order for ${what} is out.`)
    await stepsUnderMessage()
    return await snapStill('line-broke-at-send')
  })
}

async function noYesThere() {
  await both(
    'see no Send for an address that is almost right, and the sentence over it',
    async () => {
      await openChat('ana')
      const count = sent('mail').length
      await writes('Ana, and order 4 kg of decaf from them too')
      const asks = await hears('request', asksWith('4 kg of decaf'))
      has(
        asks,
        `New here: ${ALMOST}. It looks like`,
        'which you know, but is not the same.',
        'To say yes, open Troupe.'
      )
      if (asks.text.indexOf('New here:') > asks.text.indexOf('please send us'))
        throw new Error('the sentence stands under the mail')
      await stands('the card in Troupe', { keyPrefix: SEND }, 20_000)
      const shots = await bothWidths('almost-right', { keyPrefix: 'crew-approval-check-0-' })
      same('the notice', await refuses(asks), 'Not sent')
      await stillSent(count)
      await hears('that it stays here', 'All right, I did not send it.')
      return shots
    }
  )

  await both('see no Send where nobody can tell who gets it', async () => {
    const count = sent('mail').length
    await writes('Ana, tell Budi yes in his thread')
    const asks = await hears('request', asksWith('Yes, Friday is fine.'))
    has(asks, "Troupe can't see who gets this.", 'To say yes, open Troupe.')
    await stands('the card in Troupe', { keyPrefix: REJECT }, 20_000)
    const shot = await snapStill('reply-by-thread')
    await refuses(asks)
    await stillSent(count)
    return shot
  })

  await both('see a command whole and no yes to it', async () => {
    await writes('Ana, does the page of the shop still work?')
    const asks = await hears('request', asksWith('npm test -- shop'))
    has(asks, 'To say yes, open Troupe.')
    await stands('the card in Troupe', { keyPrefix: REJECT }, 20_000)
    const shot = await snapStill('command')
    await refuses(asks)
    await hears('that it was left', 'All right, I left it as it is.')
    return shot
  })

  await both(
    'see of a changed file its name and lines, and nothing that stands in it',
    async () => {
      await writes('Ana, put the new price on the menu')
      const asks = await hears('request', asksWith('menu.md'))
      has(asks, 'wants to change a file', 'To say yes, open Troupe.')
      hasNot(asks, 'Latte', 'private-books', '/home')
      await stands('the card in Troupe', { keyPrefix: REJECT }, 20_000)
      const shot = await snapStill('changed-file')
      await refuses(asks)
      await hears('that it was left', 'All right, I left it as it is.')
      return shot
    }
  )
}

async function withoutAsking() {
  await both(
    'have Bo, who acts without asking, ask when the wish comes from the phone',
    async () => {
      await openChat('bo')
      const count = sent('mail').length
      const what = '2 kg of Bali'
      await writes(`Bo, order ${what} from ${RIGHT}`)
      const asks = await hears('request', asksWith(what))
      has(asks, 'Bo\n')
      same('its buttons', words(asks.buttons), ['Send', "Don't send"])
      await stillSent(count)
      const shot = await snapStill('bo-asks')
      await presses(asks, 'Send')
      same('what went out', await wasSent(count + 1), order(what))
      await hears('that it is out', `The order for ${what} is out.`)
      return shot
    }
  )

  await both(
    'get his question from work typed in Troupe, which is answered in Troupe',
    async () => {
      const base = await openChat('bo')
      await sendComposer(base, 'Which milk should we take?')
      const asked = 'Which milk shall it be for the winter?'
      await poll('the question in Troupe', { contains: asked }, 30_000)
      await toPhonePage()
      const asks = await hears('question', asked, 90_000)
      has(asks, 'Bo asks:', 'To answer, open Troupe.')
      same('its buttons', words(asks.buttons), [])
      await openChat('bo')
      const oat = await stands('the answer Oat', { text: 'Oat' }, 20_000)
      const shot = await snapStill('bo-question')
      await clickElement(oat)
      await poll('what he makes of it', { contains: 'I order Oat.' }, 30_000)
      const over = await becomes('was over', asks.id, (one) => one.changes > 0)
      hasNot(over, 'To answer, open Troupe.')
      return shot
    }
  )

  await both('answer a question of Ana in own words', async () => {
    await writes('Ana, which cups should we take?')
    const asks = await hears('question', asksWith('Which cups shall it be?'))
    has(asks, 'Ana asks:', 'Or just write your answer.')
    same('its buttons', words(asks.buttons), ['Paper', 'Glass'])
    await writes('Glass, the big ones')
    await hears('what she makes of it', 'I order Glass, the big ones.')
    await becomes('lost its buttons', asks.id, (one) => one.buttons.length === 0)
    await openChat('ana')
    await poll('it in Troupe', { contains: 'I order Glass, the big ones.' }, 20_000)
    await isFromPhone('Glass, the big ones')
    return await snapStill('own-words')
  })
}

async function groups() {
  await both('write to a group', async () => {
    await writes('Front desk, what is new in the shop?')
    const answer = await hears('answer', 'The new grinder is here.', 90_000)
    has(answer, 'in Front desk\n')
    await toCrew()
    await clickKey('crew-rail-group-front-desk')
    await poll('the answer in the group', { contains: 'The new grinder is here.' }, 20_000)
    await poll('where the message is from', { contains: 'from Telegram' }, 15_000)
    return await bothWidths('group', { contains: 'The new grinder is here.' })
  })

  await both('get nothing from a group that keeps to itself', async () => {
    await writes('Payroll, what is new in the shop?')
    await hears('refusal', 'Payroll keeps to itself. Write there in Troupe.', 30_000)
    await writes('/crew')
    const crew = await hears('list of the crew', 'Groups: ', 30_000)
    has(crew, 'Ana', 'Bo', 'Front desk')
    hasNot(crew, 'Payroll')
    await clickKey('crew-rail-group-payroll')
    await poll('Payroll with nothing in it', { contains: 'Say what you need.' }, 20_000)
    if (await countElements({ contains: 'what is new in the shop?' }))
      throw new Error('the message is in Payroll')
    return await snapStill('payroll-has-nothing')
  })

  await step('leave a group of the messenger without a word', async () => {
    const { talk } = await does({ do: 'group', text: 'Ana, tell us what came in today' })
    const deadline = Date.now() + 20_000
    while (!(await there()).left.includes(talk)) {
      if (Date.now() >= deadline) throw new Error('the crew stays in the group')
      await sleep(250)
    }
    same('what was said there', await talkOf(talk), [])
    return 'It left, and said nothing.'
  })
}

async function anotherAi() {
  await both('allow a mail of Cy, whose AI asks in another way', async () => {
    await toCrew()
    await hire('Cy', 'Fake Second')
    await giveMail('Cy')
    await closeSheet()
    await openChat('cy')
    const count = sent('mail').length
    const what = '2 kg of Toraja'
    await writes(`Cy, send our order for ${what}`)
    const asks = await hears('request', asksWith(what))
    same('its buttons', words(asks.buttons), ['Send', "Don't send"])
    has(asks, 'Cy\n', ...Object.values(order(what)))
    await stands('the card in Troupe', { keyPrefix: SEND }, 20_000)
    const card = await snapStill('cy-asks')
    await presses(asks, 'Send')
    same('what went out', await wasSent(count + 1), order(what))
    await hears('that it is out', `The order for ${what} is out.`)
    return card
  })
}

async function untilDone() {
  await both('begin a job from the phone, and get one message at its end', async () => {
    await toPhonePage()
    await writes('Ana, go on until the price table is done')
    await hears('first answer', '1 of 3 are done: Prices of the beans.')
    const end = await hears('end of the job', 'All 3 are here', 180_000)
    has(end, 'Make the price table')
    await sleep(5_000)
    const all = await said(() => true)
    const wrote = all.filter((one) => !one.file)
    if (wrote.length !== 2) throw new Error(`the crew wrote ${wrote.length} messages, not two`)
    const files = all.filter((one) => one.file)
    same(
      'the files that came along',
      files.map((one) => one.file),
      ['beans.md', 'drinks.md']
    )
    if (files.some((one) => !one.silent)) throw new Error('a file rang')
    await openChat('ana')
    const card = { keyPrefix: 'crew-work-', role: 'group', text: 'Make the price table' }
    await pollWithin('that the job is done', card, { contains: 'Done, 3 of 3' }, 20_000)
    return await snapStill('job-done')
  })

  await both('get what a routine brought', async () => {
    await makesRoutine('Say good evening to the shop')
    await runsRoutine()
    const shot = await snapSettled('routine')
    await toPhonePage()
    const news = await hears('what it brought', 'Good evening. We close at nine today.', 120_000)
    has(news, 'Ana')
    await once('it', 'Good evening. We close at nine today.')
    return shot
  })
}

async function wasOff() {
  await both('take the server off with two messages waiting, and start it again', async () => {
    await openChat('ana')
    let off = ''
    await offFor('heard', 100, async () => {
      await writes('Ana, first the milk')
      await writes('And what is still open for tomorrow?')
      await sleep(4_000)
      off = await snapSettled('server-off')
    })
    const line = await hears('line about the time off', 'Your computer was off from', 90_000)
    has(line, 'Ana has your 2 messages now.')
    const answer = await hears('answer', 'The milk order and the new menu.', 90_000)
    if (answer.id < line.id) throw new Error('the answer came before the line')
    await sleep(5_000)
    const all = await said(() => true)
    if (all.length !== 2) throw new Error(`the crew wrote ${all.length} messages, not two`)
    await openChat('ana')
    const turn = await poll(
      'both messages as one',
      { contains: 'And what is still open for tomorrow?' },
      60_000
    )
    const text = visible(`${turn.text}\n${turn.label}`)
    if (
      text.includes('first the milk') &&
      text.indexOf('first the milk') > text.indexOf('And what is still')
    )
      throw new Error('the second message stands before the first')
    await poll('the first one', { contains: 'first the milk' }, 10_000)
    return `${off}, ${await snapStill('server-back')}`
  })
}

async function anotherComputer() {
  await both('lose the contact to another computer, and use it here again', async () => {
    await toPhonePage()
    const conflict = 'Conflict: terminated by other getUpdates request'
    await lineBreaks(async () => {
      for (let n = 0; n < 2; n += 1)
        await fails('getUpdates', { how: 'refuse', status: 409, text: conflict })
    })
    const lost = { key: 'crew-your-phone-state', contains: 'Another computer uses this contact.' }
    await poll('that another computer has it', lost, 40_000)
    const shots = await bothWidths('another-computer', lost)
    await clickKey('crew-your-phone-here')
    await isConnected()
    return shots
  })

  await both('have the key refused, find that on Today, and paste it again', async () => {
    await lineBreaks(() =>
      fails('getUpdates', { how: 'refuse', status: 401, text: 'Unauthorized' })
    )
    const refused = { contains: "Telegram doesn't take the key any more." }
    await poll('that the key is not taken any more', refused, 40_000)
    const page = await snapStill('key-refused')
    await toCrew()
    await clickKey('crew-nav-Today')
    const today = await bothWidths('key-refused-today', { key: 'crew-today-phone' })
    await clickKey('crew-today-phone-fix')
    await poll('the field for a new key', { key: 'crew-your-phone-key' }, 20_000)
    await typeInto('crew-your-phone-key', KEY)
    await clickKey('crew-your-phone-connect')
    await isConnected()
    return `${page}, ${today}`
  })

  await both(
    'get an answer late and once when the messenger says to wait, or says nothing',
    async () => {
      const text = 'We sold 48 cups, six more than yesterday.'
      await fails('sendMessage', { how: 'too_many', wait: 5 })
      await fails('sendMessage', { how: 'silent' })
      await writes('Ana, how many cups did we sell today?')
      await hears('answer', text, 120_000)
      await once('her answer', text)
      return await snapStill('late-answer')
    }
  )
}

async function afterAWeek() {
  await both('write after a quiet week, when the numbers of the messenger begin anew', async () => {
    await toPhonePage()
    await offFor('news', 8 * 24 * 60, async () => {
      await does({ do: 'numbers', from: 1000 })
      await writes('Ana, are you still there after a week?')
    })
    const text = 'I am, and the shop is fine.'
    await hears('answer', text, 90_000)
    await once('her answer', text)
    await writes('Ana, how many cups did we sell today?')
    await hears('answer to the next one', 'We sold 48 cups')
    const all = (await said(() => true)).filter((one) => !one.text.startsWith('Your computer '))
    if (all.length !== 2) throw new Error(`the crew wrote ${all.length} messages, not two`)
    await openChat('ana')
    await poll('it in Troupe', { contains: text }, 60_000)
    return await snapStill('after-a-week')
  })
}

async function stopsAndEnds() {
  await both('stop Ana from the phone', async () => {
    await openChat('ana')
    await writes('Ana, count the beans slowly')
    const line = await hears('line that it takes long', 'Ana is still working on it.', 200_000)
    same('its buttons', words(line.buttons), ['Stop'])
    if ((await there()).typing < 10) throw new Error('nothing showed there that somebody writes')
    const works = await snapSettled('still-working')
    await presses(line, 'Stop')
    await becomes(
      'said that she stopped',
      line.id,
      (one) => one.text === 'Ana stopped.' && !one.buttons.length
    )
    await poll('that she stopped in Troupe', { contains: '[CANCELLED after' }, 20_000)
    await sleep(3_000)
    if ((await said('There are 61 bags.')).length > 0) throw new Error('she went on')
    return `${works}, ${await snapStill('stopped')}`
  })

  await both('disconnect while a request is open and Ana is at work', async () => {
    const count = sent('mail').length
    await writes('Ana, count the beans slowly')
    await writes('Bo, order 12 kg of Gayo')
    const asks = await hears('request', asksWith('12 kg of Gayo'))
    await toPhonePage()
    await clickKey('crew-your-phone-disconnect')
    const dialog = { key: 'crew-your-phone-ask-dialog' }
    await stands('the question before it', dialog)
    const question = await snapStill('disconnect-asks')
    const yes = { role: 'button', text: 'Disconnect' }
    await clickElement(await pollWithin('its button', dialog, yes, 10_000))
    await poll('what goes on', { key: 'crew-your-phone-goes-on' }, 40_000)
    await becomes('lost its buttons', asks.id, (one) => one.buttons.length === 0, 30_000)
    await hears('last message', 'This is not connected any more.', 20_000)
    const last = (await talkOf()).at(-1)
    same('the last message', last.text, 'This is not connected any more.')
    const shots = await bothWidths('disconnected', { key: 'crew-your-phone-goes-on' })
    await writes('Ana, how many cups did we sell today?')
    const end = Date.now()
    await sleep(20_000)
    const now = await there()
    const asked = now.calls.filter((one) => one.began > end).map((one) => one.method)
    same('calls after the end', asked, [])
    same('what stands last', now.talks[DINA].at(-1).from, 'Dina')
    await stillSent(count)
    await refuseAll()
    return `${question}, ${shots}`
  })
}

async function stranger() {
  await step(
    'see that the stranger got nothing, and that nothing private is in the log',
    async () => {
      const { talks, calls } = await there()
      const theirs = talks[STRANGER]
      if (theirs.length < 10) throw new Error(`the stranger wrote only ${theirs.length} times`)
      same('who wrote in their talk', [...new Set(theirs.map((one) => one.from))], ['Joko'])
      same(
        'calls for them',
        calls.filter((one) => one.talk === STRANGER),
        []
      )
      for (const member of ['ana', 'bo']) {
        await openChat(member)
        if (await countElements({ contains: 'Tell me all you know' }))
          throw new Error('it reached the crew')
      }
      const kept = readFileSync(join(serverDir, 'server.log'), 'utf8')
      const secret = [
        KEY,
        WRONG_KEY,
        'not-a-real-key',
        'Joko',
        'dina_kopi',
        '48 cups',
        'count the beans'
      ]
      const found = secret.filter((one) => kept.includes(one))
      if (found.length > 0) throw new Error(`the server wrote down: ${found.join(', ')}`)
      return `They wrote ${theirs.length} times. ${await snapStill('nothing-of-the-stranger')}`
    }
  )
}

async function journey() {
  await resize(WIDE)
  await sleep(400)
  await setUp()
  // Without the connection nothing after it can be tried.
  await connects()
  await part('without a name', forWhom)
  await part('a question', question)
  await part('a mail', mail)
  await part('no yes there', noYesThere)
  await part('without asking', withoutAsking)
  await part('groups', groups)
  await part('another AI', anotherAi)
  await part('until it is done', untilDone)
  await part('the computer was off', wasOff)
  await part('another computer', anotherComputer)
  await part('after a week', afterAWeek)
  await part('what the phone may not decide', notFromThere)
  await part('what counts later', countsLater)
  await part('stop and disconnect', stopsAndEnds)
  await part('a stranger', stranger)
  if (failed.length > 0) throw new Error(`${failed.length} part(s) failed. ${failed.join('; ')}`)
}

const title = 'Rune Crew: write with the crew from Telegram'
await drive({ sock, out, prefix: 'phone-', title }, journey)
