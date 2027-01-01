/**
 * Two parts of the journey `phone` (`drive-crew-phone.mjs`): what is typed on the phone and may decide
 * nothing by itself, and an order left there for work that begins later. Whoever has the phone and not
 * the computer could write both.
 */

import {
  appears,
  clickElement,
  clickKey,
  poll,
  pollGone,
  pollStill,
  sendComposer,
  sleep,
  snapSettled,
  snapStill,
  typeInto
} from './drive-lib.mjs'
import {
  asksWith,
  has,
  openChat,
  RIGHT,
  readsOnTo,
  refuses,
  SEND,
  same,
  sent,
  stands,
  stillSent,
  toPhonePage,
  wasSent
} from './phone-app.mjs'
import { becomes, both, hears, words, writes } from './phone-lib.mjs'

/** Gives the teammate whose page is open a routine for every day. */
export async function makesRoutine(message) {
  await clickKey('crew-member-about')
  await clickKey('crew-about-tab-routines')
  await clickKey('crew-routine-new')
  await poll('the routine dialog', { key: 'crew-routine-dialog' }, 10_000)
  await sleep(500)
  await typeInto('crew-routine-message', message)
  await clickKey('crew-routine-save')
  await pollGone('the routine dialog', { key: 'crew-routine-dialog' }, 15_000)
}

/** Starts the one routine there is on the page About, where no talk is in view. */
export async function runsRoutine() {
  const more = await stands('the row menu', { keyPrefix: 'crew-routine-more-' }, 15_000)
  await clickElement(more)
  await clickElement(await poll('Run now', { text: 'Run now', role: 'menuitem' }, 10_000))
}

export async function notFromThere() {
  await both('find an address new that was only typed there, with no Send', async () => {
    await openChat('ana')
    const count = sent('mail').length
    const address = 'sari@beans.example'
    await writes(`Ana, send our order for 6 kg of Java to ${address}`)
    const asks = await hears('request', asksWith('6 kg of Java'))
    has(asks, `New here: ${address}. You wrote it in Telegram.`, 'To say yes, open Troupe.')
    await stands('the card in Troupe', { keyPrefix: SEND }, 20_000)
    const shot = await snapStill('typed-address')
    await refuses(asks)
    await stillSent(count)
    return shot
  })

  await both('see no Send where a template decides what goes out', async () => {
    const count = sent('mail').length
    await writes('Ana, send the roaster our welcome letter')
    const asks = await hears('request', asksWith('Welcome to Kopi Arunika'))
    has(asks, RIGHT, 'To say yes, open Troupe.')
    await stands('the card in Troupe', { keyPrefix: SEND }, 20_000)
    const shot = await snapStill('template')
    await refuses(asks)
    await stillSent(count)
    return shot
  })

  await both('have a skill from the phone wait for a yes in Troupe', async () => {
    await writes('Ana, one more thing. Write the price first on every label')
    await hears('that she asks for it', 'I would like to do it like this every time. May I?')
    await poll('the suggestion', { contains: 'Ana suggests a skill' }, 30_000)
    const check = await pollStill('Check it', { keyPrefix: 'crew-talk-skill-check-' }, 20_000)
    const card = await snapStill('skill-waits')
    await clickKey(check.key)
    await poll('the sheet', { key: 'crew-skill-sheet-dialog' }, 10_000)
    const why = 'You wrote it in Telegram, so it waits for your yes here.'
    await poll('why it waits', { contains: why }, 10_000)
    await pollStill('Keep it', { key: 'crew-skill-keep' }, 20_000)
    const sheet = await snapStill('skill-waits-why')
    await clickKey('crew-skill-keep')
    await pollGone('the sheet', { key: 'crew-skill-sheet-dialog' }, 20_000)
    return `${card}, ${sheet}`
  })

  await both('answer in Troupe what Ana asks, once she runs commands without asking', async () => {
    const base = await openChat('ana')
    await sendComposer(base, 'Does the page of the shop still work?')
    const yes = await stands('Allow', { keyPrefix: SEND, text: 'Allow' }, 30_000)
    const id = yes.key.slice(SEND.length)
    await clickKey(`crew-approval-rule-switch-${id}`)
    await sleep(500)
    const rule = await snapStill('rule-for-commands')
    await clickKey(yes.key)
    await poll('that it ran', { contains: 'It works.' }, 30_000)
    await sendComposer(base, 'Which cups should we take?')
    const asked = 'Which cups shall it be?'
    await poll('the question in Troupe', { contains: asked }, 30_000)
    await toPhonePage()
    const asks = await hears('question', asked, 90_000)
    has(asks, 'Ana asks:', 'To answer, open Troupe.')
    same('its buttons', words(asks.buttons), [])
    await openChat('ana')
    await clickElement(await stands('the answer Paper', { text: 'Paper' }, 20_000))
    await poll('what she makes of it', { contains: 'I order Paper.' }, 30_000)
    await becomes('was over', asks.id, (one) => one.changes > 0)
    return rule
  })
}

export async function countsLater() {
  const last = '9 kg of Java'
  const because = "Bo asks because you haven't seen what was written in Telegram."
  const since = "Bo asked because you hadn't seen what was written in Telegram."
  const way = { keyPrefix: 'crew-approval-read-' }

  await both(
    'have a routine of Bo, who acts without asking, send two mails by itself',
    async () => {
      await openChat('bo')
      await sleep(2_000)
      await makesRoutine('Order the beans for the week')
      const count = sent('mail').length
      await runsRoutine()
      has({ text: (await wasSent(count + 2)).subject }, last)
      return await snapSettled('routine-by-itself')
    }
  )

  await both(
    'have it ask after messages nobody has seen, until all of them were read',
    async () => {
      const count = sent('mail').length
      await writes('Bo, how many cups did we sell today?')
      await hears('answer', 'We sold 48 cups')
      // These push the first one out of sight.
      for (let n = 1; n < 4; n += 1) {
        await writes('Bo, what did the two roasters ask for?')
        await hears('table', 'North Coffee is cheaper for Gayo.', 60_000, n)
      }
      await runsRoutine()
      await clickKey('crew-nav-Today')
      await stands('the card on Today', { keyPrefix: SEND }, 40_000)
      await poll('why he asks', { contains: because }, 10_000)
      await stands('the way to it', way, 10_000)
      const today = await snapStill('unseen-asks')

      // The rail opens the end of the talk, where the first message is not in sight.
      await openChat('bo')
      await sleep(2_000)
      const end = await snapStill('unseen-end-of-talk')
      await clickKey((await stands('the way in the talk', way, 10_000)).key)
      await sleep(1_500)
      const first = await poll('the first one', { text: 'Bo, how many cups did we sell today?' })
      if (first.rect[1] < 44 || first.rect[1] > 700)
        throw new Error('the first one is not in sight')
      const read = await snapStill('unseen-first')
      await stillSent(count)
      await readsOnTo({ keyPrefix: SEND })
      await pollGone('the way to it', way, 10_000)
      await poll('why he asked', { contains: since }, 5_000)
      const all = await snapStill('unseen-all-read')
      await clickKey((await stands('Send', { keyPrefix: SEND }, 20_000)).key)
      // The look freed the turn, so the second mail needs no yes.
      has({ text: (await wasSent(count + 2)).subject }, last)
      return `${today}, ${end}, ${read}, ${all}`
    }
  )

  await both('have the routine send by itself again', async () => {
    const count = sent('mail').length
    await clickKey('crew-member-about')
    await clickKey('crew-about-tab-routines')
    await runsRoutine()
    has({ text: (await wasSent(count + 2)).subject }, last)
    if (await appears({ keyPrefix: SEND }, 1_000)) throw new Error('he still asks')
    return await snapSettled('seen-by-itself')
  })
}
