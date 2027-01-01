/**
 * The phone of the journey `phone`: what the person writes and presses in the messenger, and what stands
 * in their talk. Behind it is `fake-messenger.ts`.
 */

import { sleep, step } from './drive-lib.mjs'

/** The person who is connected, and one who is not. */
export const DINA = 4001
export const STRANGER = 666

const standIn = `http://127.0.0.1:${process.env.E2E_MESSENGER_PORT}/stand-in`

export async function there() {
  return (await fetch(standIn)).json()
}

/** Does something on the phone or with its line. */
export async function does(what) {
  const answer = await fetch(standIn, { method: 'POST', body: JSON.stringify(what) })
  const said = await answer.json()
  if (!answer.ok) throw new Error(`the phone can't do that: ${said.error}`)
  return said
}

export const talkOf = async (who = DINA) => (await there()).talks[who] ?? []

/** How much of the talk stood there when the step began. */
let before = 0

/** Dina writes. Gives the number of her message. */
export const writes = async (text, more = {}) =>
  (await does({ do: 'writes', text, ...more })).message

export const words = (buttons) =>
  buttons.map((button) => button.words).filter((one) => one !== 'Open Troupe')

/** The messages of the crew since the step began that `test` holds for. */
export async function said(test) {
  const holds = typeof test === 'string' ? (one) => one.text.includes(test) : test
  return (await talkOf()).slice(before).filter((one) => one.from === 'crew' && holds(one))
}

/** Waits until `count` of them are there, and gives the last. */
export async function hears(what, test, timeoutMs = 60_000, count = 1) {
  const deadline = Date.now() + timeoutMs
  for (;;) {
    const found = await said(test)
    if (found.length >= count) return found.at(-1)
    if (Date.now() >= deadline)
      throw new Error(
        `on the phone there is no ${what} after ${timeoutMs / 1000} s: ${await onPhone()}`
      )
    await sleep(250)
  }
}

/** Requires that `test` holds for one message, also a while later. */
export async function once(what, test, forMs = 4_000) {
  await sleep(forMs)
  const found = await said(test)
  if (found.length !== 1)
    throw new Error(`${what} is there ${found.length} times: ${await onPhone()}`)
}

/** Waits until message `id` is as `test` wants it. */
export async function becomes(what, id, test, timeoutMs = 20_000) {
  const deadline = Date.now() + timeoutMs
  for (;;) {
    const message = (await talkOf()).find((one) => one.id === id)
    if (test(message)) return message
    if (Date.now() >= deadline)
      throw new Error(`message ${id} never ${what}: ${JSON.stringify(message)}`)
    await sleep(200)
  }
}

/** Presses the button `button` of `message`, and gives the notice that came of it. */
export async function presses(message, button) {
  const { press } = await does({ do: 'presses', on: message.id, words: button })
  return noticeOf(press)
}

export async function noticeOf(press) {
  const deadline = Date.now() + 20_000
  for (;;) {
    const notice = (await there()).notices.find((one) => one.press === press)
    if (notice) return notice.words
    if (Date.now() >= deadline) throw new Error('nothing came of a press after 20 s')
    await sleep(200)
  }
}

/** What stands on the phone since the step began, for the summary. */
export async function onPhone() {
  const lines = (await talkOf()).slice(before).map((one) => {
    const buttons = one.buttons.map((button) => `\`[${button.words}]\``).join(' ')
    const file = one.file ? `(file ${one.file}) ` : ''
    const text = one.text.length > 700 ? `${one.text.slice(0, 700)}…` : one.text
    const quiet = one.from === 'crew' && one.silent ? ' _(without a sound)_' : ''
    return `**${one.from === 'crew' ? 'Crew' : one.from}:** ${file}${text}${buttons && `\n${buttons}`}${quiet}`
  })
  return lines.join('\n').replaceAll('\n', '<br>') || 'nothing'
}

/** A step, with what stood on the phone beside what it gives. */
export const both = (name, steps) =>
  step(name, async () => {
    before = (await talkOf()).length
    const note = await steps()
    return `${note}<br><br>On the phone:<br>${await onPhone()}`
  })

/** Ends the look for news that waits now, so that the next one gets what was set for it. */
export async function lineBreaks(whileAway = async () => {}) {
  await does({ do: 'away', is: true })
  await sleep(300)
  await whileAway()
  await does({ do: 'away', is: false })
}

export const fails = (method, fault) => does({ do: 'fails', method, fault })

/** Nobody may hear of any of these. */
export const strangerWrites = (text) => does({ do: 'writes', who: 'stranger', text })
