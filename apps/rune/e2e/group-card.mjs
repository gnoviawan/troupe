/**
 * A card in a teammate's answer in a group, for the journey `group`. The fake agent draws it
 * (`[CARD]`, tests/e2e/fake-group-turns.ts) for Bo, who does not lead: a press that reached only the
 * group would be answered by Ana.
 */

import {
  appears,
  asked,
  clickElement,
  clickKey,
  goesRed,
  groupAtRest,
  keyPress,
  onlyAsked,
  poll,
  pollGone,
  pollStill,
  proves,
  sleep,
  snapSettled,
  typeInto,
  writeInGroup
} from './drive-lib.mjs'
import { talkEnds, toCrew } from './group-lib.mjs'

const SHOP = 'crew-rail-group-shop-team'
const FIELD = 'crew-group-field'
const BUTTON = { text: 'Start on this' }
const LIST = { role: 'combobox', contains: 'How many' }
const WORDS = 'Start on the first story'
const HALF = 'half a thought'
const OF_AI = 'An AI wrote the words of the message below'
const CARDS = { key: 'openui-cards-switch' }

/** Turns cards on, which is a setting of this device that is off at first. */
async function cardsOn() {
  await toCrew()
  await clickKey('crew-settings')
  await clickKey('crew-settings-nav-general')
  await clickKey('page-experimental')
  await poll('the switch for cards', CARDS, 15_000)
  await clickKey(CARDS.key)
  const shot = await snapSettled('cards-on')
  await clickKey('settings-back')
  await pollGone('the settings', CARDS, 15_000)
  if (await appears({ key: 'crew-settings-back' }, 1_000)) await clickKey('crew-settings-back')
  await toCrew()
  await clickKey(SHOP)
  await poll('the talk of Shop team', { key: FIELD }, 20_000)
  return shot
}

export async function aCard() {
  await proves('turn cards on and have Bo answer with one', async () => {
    const shot = await cardsOn()
    await writeInGroup('bo', '[CARD] What is left for Saturday?')
    await groupAtRest()
    await pollStill('the button of the card', BUTTON, 30_000)
    return `${shot}, ${await snapSettled('card')}`
  })

  await proves('open the list in it and see that it stays, then take one', async () => {
    await clickElement(await pollStill('the list', LIST, 10_000))
    const other = { text: 'Three pictures' }
    await poll('what is in the list', other, 10_000)
    await sleep(2_000)
    const open = await snapSettled('card-list-open')
    await clickElement(await poll('the list, still open', other, 1_000))
    await pollGone('the other one, as the list is closed', { text: 'One picture' }, 10_000)
    await poll('what was taken', other, 5_000)
    return `${open}, ${await snapSettled('card-list-taken')}`
  })

  await proves('press its button: Bo, who drew it, gets the words, as of an AI', async () => {
    await typeInto(FIELD, HALF)
    onlyAsked(WORDS, [])
    await clickElement(await pollStill('the button', BUTTON, 10_000))
    await talkEnds([{ says: WORDS }, { who: 'Bo', says: WORDS }])
    await groupAtRest()
    onlyAsked(WORDS, ['bo'])
    const isTold = (words) => {
      if (!asked(words).every(({ told }) => told.join('\n').includes(OF_AI)))
        throw new Error(`nothing says that an AI wrote “${words}”`)
    }
    isTold(WORDS)
    await goesRed('a message that the person typed', /nothing says/, () =>
      isTold('What is left for Saturday?')
    )
    const notSent = { contains: 'was not sent' }
    await goesRed('a notice that it was not sent', /timed out/, () => poll('', notSent, 1_000))
    await poll('what was in the box', { key: FIELD, text: HALF }, 5_000)
    const shot = await snapSettled('card-pressed')
    await clickKey(FIELD)
    await keyPress('a', ['ctrl'])
    await keyPress('Backspace')
    return shot
  })
}
