/** What the parts of the journey `group` share: its people, and what stands in a group's talk. */

import {
  appears,
  clickKey,
  fillHireForm,
  firstTurn,
  keyPress,
  leads,
  openHire,
  poll,
  pollGone,
  sleep,
  tree,
  typeInto,
  visible
} from './drive-lib.mjs'

export const WINDOW = [1440, 900]
/** Who can be in a group here. Each has another job, so a message can fit one of them. */
export const PEOPLE = ['Ana', 'Bo', 'Cici']

export async function toCrew() {
  if (await appears({ key: 'crew-rail' }, 2_000)) return
  await keyPress('2', ['ctrl', 'shift'])
  await poll('the Crew rail', { key: 'crew-rail' }, 20_000)
}

/**
 * What stands in the talk on screen, from the top: what a routine posted, a person wrote, who said what,
 * and who was `stopped` before they said anything. Those who still read a message have no row here. From
 * 25 rows on, those more than two windows away are not laid out and so are not in it.
 */
export async function talk() {
  const elements = await tree()
  const rows = elements.filter((el) => /^crew-group-(message|turn|stopped)-/.test(el.key ?? ''))
  rows.sort((a, b) => a.rect[1] - b.rect[1])
  return rows.map((row) => {
    const inside = elements.filter((el) => el.path.startsWith(`${row.path}/`))
    const words = inside.map((el) => visible(el.text).trim()).filter(Boolean)
    const labels = inside.map((el) => visible(el.label))
    const posted = labels.map((label) => /^Started by the routine “(.+)” · (.+)$/.exec(label))
    const by = posted.find(Boolean)
    const kind = /^crew-group-([a-z]+)-/.exec(row.key)[1]
    const said = PEOPLE.find((name) => words.includes(name)) ?? 'somebody'
    return {
      id: row.key.slice(`crew-group-${kind}-`.length),
      who: { message: null, turn: said, stopped: 'stopped' }[kind],
      routine: by?.[1],
      at: by?.[2],
      words: words.join(' | ')
    }
  })
}

export const told = (rows) =>
  rows
    .map((row) => `${row.routine ? `routine ${row.routine}` : (row.who ?? 'you')}: ${row.words}`)
    .join(' // ')
    .slice(0, 900)

/** Whether `row` of the talk is what `want` says, which is written as in `talkEnds`. */
export const fits = (row, want) =>
  row !== undefined &&
  row.routine === want.routine &&
  row.who === (want.who ?? null) &&
  row.words.includes(want.says ?? '')

/**
 * Waits until the end of the talk is `ends`: a line `{ routine }`, a turn `{ who, says }` or words of
 * the person `{ says }`. With `all` nothing else may stand in it.
 */
export async function talkEnds(ends, { all = false, timeoutMs = 60_000 } = {}) {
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

export async function hire(name, job) {
  await openHire()
  await fillHireForm(name, undefined, job)
  await clickKey('crew-hire-save')
  await poll(`${name} in the rail`, { key: `crew-member-${name.toLowerCase()}` }, 20_000)
  await firstTurn(name)
}

export async function createGroup(name, id, people = ['ana', 'bo']) {
  await clickKey('crew-group-new')
  await poll('the new group form', { key: 'crew-group-form-dialog' }, 10_000)
  await sleep(500)
  await typeInto('crew-group-name', name)
  for (const person of people) await clickKey(`crew-group-pick-${person}`)
  await poll('Ana as the lead', leads('Ana'), 10_000)
  await clickKey('crew-group-create')
  await pollGone('the new group form', { key: 'crew-group-form-dialog' }, 15_000)
  await poll(`${name} in the rail`, { key: `crew-rail-group-${id}` }, 10_000)
  await clickKey(`crew-rail-group-${id}`)
  await poll(`the talk of ${name}`, { key: 'crew-group-empty' }, 15_000)
}
