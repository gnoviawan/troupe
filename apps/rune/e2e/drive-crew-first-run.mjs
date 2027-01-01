#!/usr/bin/env node
/**
 * Crew's first run, driven through Rune's automation socket.
 *
 *   node apps/rune/e2e/drive-crew-first-run.mjs <driver.sock> <out-dir> [--restarted]
 *
 * The runner starts a server that never finished onboarding (E2E_FIRST_RUN=1)
 * and a fresh app. The first call goes from the welcome screen to a hired crew;
 * after the runner restarts the app, `--restarted` checks onboarding stays away.
 * Screenshots are `first-run-NN-name.png`; the summary is `first-run-summary.md`.
 */

import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { connect, session } from '../../../scripts/rune/drive.mjs'

const [sock, outArg, mode] = process.argv.slice(2)
if (!sock || !outArg) {
  console.error('usage: drive-crew-first-run.mjs <driver.sock> <out-dir> [--restarted]')
  process.exit(2)
}
const restarted = mode === '--restarted'
const out = resolve(outArg)
mkdirSync(out, { recursive: true })
const logPath = join(out, 'first-run-drive.log')
const summaryPath = join(out, 'first-run-summary.md')
let sequence = restarted ? 20 : 0

const ANSWER =
  'Kopi Arunika, we roast and sell coffee beans online and on WhatsApp. Emails, customer chats, Instagram and matching payments.'

const sleep = (ms) => new Promise((done) => setTimeout(done, ms))
const log = (line) => appendFileSync(logPath, `${line}\n`)

let driver
async function cmd(command) {
  const reply = await driver.send(command)
  log(`${JSON.stringify(command)} -> ${JSON.stringify(reply)}`)
  if (!reply.ok) throw new Error(`${command.cmd} failed: ${reply.error ?? JSON.stringify(reply)}`)
  return reply
}

async function tree() {
  const reply = await driver.send({ cmd: 'tree' })
  if (!reply.ok) throw new Error(`tree failed: ${reply.error ?? 'unknown error'}`)
  return reply.elements ?? []
}

// The accessibility tree carries invisible bidi isolates around some runs.
const visible = (value) => (value ?? '').replace(/\p{Cf}/gu, '')

function find(elements, match) {
  return elements.find(
    (el) =>
      (!match.key || el.key === match.key) &&
      (!match.role || el.role === match.role) &&
      (match.focused === undefined || el.focused === match.focused) &&
      (match.text === undefined ||
        visible(el.text) === match.text ||
        visible(el.label) === match.text) &&
      (!match.starts || visible(el.text).startsWith(match.starts))
  )
}

/** Waits until `match` is on screen, or gone with `gone`. */
async function poll(description, match, { timeoutMs = 15_000, gone = false } = {}) {
  const deadline = Date.now() + timeoutMs
  for (;;) {
    try {
      const found = find(await tree(), match)
      if (Boolean(found) !== gone) return found
    } catch (error) {
      log(`poll ${description}: tree not ready: ${error.message}`)
    }
    if (Date.now() >= deadline)
      throw new Error(`timed out waiting for ${description}${gone ? ' to go' : ''}`)
    await sleep(150)
  }
}

/** Clicks `key`, again while the driver says that something moving covers it. */
async function clickKey(key) {
  await poll(`key ${key}`, { key })
  const deadline = Date.now() + 10_000
  for (;;) {
    try {
      await cmd({ cmd: 'click', key })
      return
    } catch (error) {
      if (!error.message.includes('is covered by') || Date.now() >= deadline) throw error
      await sleep(150)
    }
  }
}

/**
 * Waits until the agent rows stop moving. The saved agents show first; the
 * host's catalog lands later and puts its own rows above them.
 */
async function agentRowsSettled() {
  await poll('the catalog rows', { key: 'agent-codex-acp' }, { timeoutMs: 45_000 })
  const deadline = Date.now() + 30_000
  let last = ''
  let since = Date.now()
  while (Date.now() - since < 1_500) {
    if (Date.now() >= deadline) throw new Error('the agent rows kept moving for 30 s')
    await sleep(150)
    const rows = JSON.stringify(
      (await tree()).filter((el) => el.key?.startsWith('agent-')).map((el) => [el.key, el.rect])
    )
    if (rows !== last) {
      last = rows
      since = Date.now()
    }
  }
}

/**
 * Takes the shot again until two in a row are the same, so a slow runner does
 * not leave a screen half faded. A blinking caret can keep them apart: the last
 * shot stands then, and the log says so.
 */
async function snap(name) {
  const file = `first-run-${String(++sequence).padStart(2, '0')}-${name}.png`
  const path = join(out, file)
  let last = null
  for (let tries = 0; tries < 8; tries += 1) {
    await sleep(500)
    await cmd({ cmd: 'snap', path })
    const shot = readFileSync(path)
    if (last?.equals(shot)) return file
    last = shot
  }
  log(`snap ${name}: the screen never held still`)
  return file
}

function record(status, name, started, note) {
  if (!existsSync(summaryPath))
    writeFileSync(
      summaryPath,
      '\n# Rune Crew first run\n\n| | Step | Time | Evidence |\n|---|---|---:|---|\n'
    )
  const words = String(note ?? '').replaceAll('|', '\\|')
  appendFileSync(summaryPath, `| ${status} | ${name} | ${Date.now() - started} ms | ${words} |\n`)
  log(`STEP ${status} ${name}`)
}

async function step(name, fn) {
  const started = Date.now()
  try {
    record('PASS', name, started, await fn())
  } catch (error) {
    try {
      writeFileSync(
        join(out, 'failure-first-run-tree.json'),
        `${JSON.stringify(await tree(), null, 2)}\n`
      )
      await snap('failure')
    } catch (captureError) {
      // A dead driver leaves no shot; the app log carries the failure.
      log(`failure capture failed: ${captureError.message}`)
    }
    record('FAIL', name, started, error.message)
    throw error
  }
}

async function firstRun() {
  await step('open on the welcome screen with Crew picked', async () => {
    await poll('the Crew card', { key: 'onboarding-choose-crew' }, { timeoutMs: 60_000 })
    await poll('the crew to load', { text: 'Loading…' }, { gone: true, timeoutMs: 30_000 })
    await poll('Continue with Crew', { text: 'Continue with Crew' })
    return await snap('welcome')
  })

  await step('connect the fake agent', async () => {
    await clickKey('onboarding-start')
    await poll('the AI step', { key: 'onboarding-ai' })
    // The runner can have others ready and Troupe may start on one of those, so
    // the fake one is picked by hand, by key, once the rows hold still.
    await agentRowsSettled()
    await clickKey('agent-fake-longrun')
    await poll('Continue with the fake agent', { text: 'Continue with Fake Longrun' })
    const shot = await snap('ai')
    await clickKey('onboarding-continue')
    await poll('Master Crew', { key: 'onboarding-meet' }, { timeoutMs: 20_000 })
    return shot
  })

  await step('tell Master Crew about the business', async () => {
    const asked = await snap('meet')
    await clickKey('crew-meet-answer')
    await poll('the answer field to take focus', { key: 'crew-meet-answer', focused: true })
    await cmd({ cmd: 'type', text: ANSWER })
    await poll('the whole answer', { key: 'crew-meet-answer', text: ANSWER })
    await clickKey('crew-meet-suggest')
    await poll('Master Crew and four people', { text: 'Hire 5' })
    await poll('the agent they are hired on', { starts: 'Everyone thinks with Fake Longrun ' })
    return `${asked}, ${await snap('suggested')}`
  })

  await step('switch Raka off and hire the rest', async () => {
    await poll('Raka among the people', { text: 'Raka · Instagram' })
    await clickKey('crew-meet-switch-3')
    await poll('one fewer hire', { text: 'Hire 4' })
    await clickKey('crew-meet-hire')
    await poll('the apps step', { key: 'onboarding-apps' }, { timeoutMs: 60_000 })
    await poll('the phone row', { key: 'crew-alerts-phone' })
    return await snap('apps')
  })

  await step('open Crew with everyone hired in the rail', async () => {
    await clickKey('crew-apps-open')
    for (const id of ['master-crew', 'leo', 'mia', 'bima'])
      await poll(`${id} in the rail`, { key: `crew-member-${id}` })
    if (find(await tree(), { key: 'crew-member-raka' })) throw new Error('Raka was hired anyway')
    await poll('onboarding', { key: 'onboarding' }, { gone: true })
    await poll('Today', { key: 'crew-today' })
    return await snap('crew')
  })
}

async function afterRestart() {
  await step('stay out of onboarding after a restart', async () => {
    await poll('the crew in the rail', { key: 'crew-member-master-crew' }, { timeoutMs: 60_000 })
    if (find(await tree(), { key: 'onboarding' })) throw new Error('onboarding came back')
    return await snap('restarted')
  })
}

let failure = null
try {
  driver = session(await connect(sock, { timeoutMs: 60_000 }))
  await (restarted ? afterRestart() : firstRun())
} catch (error) {
  failure = error
  log(error.stack ?? error.message)
} finally {
  try {
    driver?.close()
  } catch {
    // already closed
  }
}
if (failure) {
  console.error(failure.stack ?? failure.message)
  process.exit(1)
}
console.log(`Rune Crew first run ${restarted ? 'restart ' : ''}passed; artifacts in ${out}`)
