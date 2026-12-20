#!/usr/bin/env node
/**
 * The Crew live journey, driven through Rune's automation socket.
 *
 *   node apps/rune/e2e/drive-crew.mjs <driver.sock> <out-dir>
 *
 * The runner starts the isolated server fixture and the real desktop app; this
 * script only drives the app. It clicks keyed controls where Rune exposes one
 * and otherwise clicks the centre of the element carrying the visible label —
 * never a hard-coded point.
 */

import { execFile } from 'node:child_process'
import { appendFileSync, mkdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { promisify } from 'node:util'
import { connect, session } from '../../../scripts/rune/drive.mjs'

const execFileAsync = promisify(execFile)
const [sock, outArg] = process.argv.slice(2)
if (!sock || !outArg) {
  console.error('usage: drive-crew.mjs <driver.sock> <out-dir>')
  process.exit(2)
}
const out = resolve(outArg)
mkdirSync(out, { recursive: true })
const logPath = join(out, 'drive.log')
const summaryPath = join(out, 'summary.md')
const steps = []
let sequence = 0

const sleep = (ms) => new Promise((done) => setTimeout(done, ms))
const log = (line) => appendFileSync(logPath, `${line}\n`)

let driver
async function cmd(command, { logResult = true } = {}) {
  const reply = await driver.send(command)
  if (logResult && command.op !== 'tree')
    log(`${JSON.stringify(command)} -> ${JSON.stringify(reply)}`)
  if (!reply.ok) throw new Error(`${command.op} failed: ${reply.error ?? JSON.stringify(reply)}`)
  return reply
}

async function tree() {
  const reply = await driver.send({ op: 'tree' })
  if (!reply.ok) throw new Error(`tree failed: ${reply.error ?? 'unknown error'}`)
  return reply.tree ?? []
}

function area(el) {
  return Math.max(1, el.rect?.width ?? 1) * Math.max(1, el.rect?.height ?? 1)
}

function findElement(elements, match) {
  const candidates = elements.filter((el) => {
    if (match.key && el.key !== match.key) return false
    if (match.keyPrefix && !el.key?.startsWith(match.keyPrefix)) return false
    if (match.keySuffix && !el.key?.endsWith(match.keySuffix)) return false
    if (match.text !== undefined && el.text !== match.text && el.label !== match.text) return false
    if (match.contains) {
      const haystack = `${el.text ?? ''}\n${el.label ?? ''}`
      if (!haystack.includes(match.contains)) return false
    }
    return true
  })
  candidates.sort((a, b) => area(a) - area(b))
  return candidates[0]
}

async function poll(description, match, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs
  let lastCount = 0
  for (;;) {
    try {
      const elements = await tree()
      lastCount = elements.length
      const found = findElement(elements, match)
      if (found) return found
    } catch (error) {
      log(`poll ${description}: tree not ready: ${error.message}`)
    }
    if (Date.now() >= deadline)
      throw new Error(`timed out waiting for ${description} (${lastCount} elements in last tree)`)
    await sleep(150)
  }
}

async function pollGone(description, match, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs
  for (;;) {
    const elements = await tree()
    if (!findElement(elements, match)) return
    if (Date.now() >= deadline) throw new Error(`timed out waiting for ${description} to disappear`)
    await sleep(150)
  }
}

async function clickKey(key) {
  await poll(`key ${key}`, { key }, 10_000)
  await cmd({ op: 'click', key })
}

async function keyPress(key, mods = {}) {
  await cmd({ op: 'key', key, mods })
}

async function type(text) {
  await cmd({ op: 'type', text })
}

async function snap(name) {
  const file = `${String(++sequence).padStart(2, '0')}-${name}.png`
  await cmd({ op: 'snap', path: join(out, file) })
  return file
}

async function resizeWindow(width, height) {
  const found = await execFileAsync('xdotool', ['search', '--name', '^Troupe'])
  const id = found.stdout.trim().split(/\s+/).find(Boolean)
  if (!id) throw new Error('xdotool found no Troupe window')
  await execFileAsync('xdotool', ['windowsize', id, String(width), String(height)])
}

async function step(name, fn) {
  const started = Date.now()
  try {
    const note = await fn()
    steps.push({ name, status: 'pass', note: note ?? '', ms: Date.now() - started })
    log(`STEP PASS ${name}`)
  } catch (error) {
    let failureShot = ''
    try {
      failureShot = await snap('failure')
    } catch {
      // A dead driver leaves no shot; the logs carry the failure.
    }
    steps.push({
      name,
      status: 'fail',
      note: `${error.message}${failureShot ? `; ${failureShot}` : ''}`,
      ms: Date.now() - started
    })
    log(`STEP FAIL ${name}: ${error.stack ?? error.message}`)
    throw error
  }
}

async function fillHireForm() {
  await clickKey('crew-hire-name')
  await type('Ana')
  await clickKey('crew-hire-title')
  await type('Customer care')
  await clickKey('crew-hire-role')
  await keyPress('a', { ctrl: true })
  await type('Answer customer questions clearly, verify the facts, and escalate risky cases.')
  await clickKey('crew-hire-agent-fake-longrun')
}

async function composerFieldKey() {
  const field = await poll(
    'the member chat composer field',
    { keyPrefix: 'composer-chat-', keySuffix: '-field' },
    25_000
  )
  return field.key
}

async function waitForComposerReady() {
  const key = await composerFieldKey()
  return key.replace(/-field$/, '')
}

async function writeSummary(finalError) {
  const rows = steps
    .map(
      (s) =>
        `| ${s.status === 'pass' ? '✅' : '❌'} | ${s.name} | ${s.ms} ms | ${String(s.note).replaceAll('|', '\\|')} |`
    )
    .join('\n')
  writeFileSync(
    summaryPath,
    `# Rune Crew live E2E\n\n` +
      `Result: **${finalError ? 'FAIL' : 'PASS'}**\n\n` +
      `| | Step | Time | Evidence |\n|---|---|---:|---|\n${rows}\n` +
      `${finalError ? `\nFailure: \`${String(finalError.message ?? finalError).replaceAll('`', "'")}\`\n` : ''}\n` +
      `Screenshots are beside this file; the raw driver exchange is in \`drive.log\`.\n`
  )
}

async function run() {
  driver = session(await connect(sock, { timeoutMs: 60_000 }))
  await cmd({ op: 'ping' })

  await step('switch to Crew and land on the zero-member Today page', async () => {
    await keyPress('2', { ctrl: true, shift: true })
    await poll('the zero-member crew empty state', { text: 'No one on your crew yet' }, 30_000)
    return await snap('crew-today-zero')
  })

  await step('open Hire from the zero state', async () => {
    await clickKey('crew-hire-first')
    await poll('the Hire sheet', { text: 'Hire a teammate' })
    return await snap('hire-sheet')
  })

  await step('fill name, title, role, and the fake agent', async () => {
    await fillHireForm()
    return await snap('hire-filled')
  })

  await step('save the hire and see Ana in the rail', async () => {
    await clickKey('crew-hire-save')
    await poll('Ana in the crew rail', { text: 'Ana' }, 20_000)
    return await snap('member-in-rail')
  })

  await step("open Ana's home chat", async () => {
    await waitForComposerReady()
    return await snap('member-chat')
  })

  await step('send “hello” and receive the fake agent reply', async () => {
    const base = await waitForComposerReady()
    await clickKey(`${base}-field`)
    await type('hello')
    await clickKey(`${base}-send`)
    await poll('a streamed fake-agent chunk', { contains: 'chunk-1' }, 20_000)
    await poll('the completed fake-agent reply', { contains: '[DONE after' }, 20_000)
    return await snap('member-chat-reply')
  })

  await step('toggle Detailed and Simple', async () => {
    await clickKey('crew-mode-Detailed')
    const detailed = await snap('member-detailed')
    await clickKey('crew-mode-Simple')
    const simple = await snap('member-simple')
    return `${detailed}, ${simple}`
  })

  await step('pause Ana and show the paused mark', async () => {
    await clickKey('crew-member-pause')
    await poll('the Paused mark', { contains: ' · Paused' }, 10_000)
    return await snap('member-paused')
  })

  await step('resume Ana', async () => {
    await clickKey('crew-member-pause')
    await pollGone('the Paused mark', { contains: ' · Paused' }, 10_000)
    return await snap('member-resumed')
  })

  await step('let Ana go through the confirmation', async () => {
    await clickKey('crew-member-let-go')
    await poll('the let-go confirmation', { contains: 'Let Ana go?' }, 10_000)
    const confirm = await snap('let-go-confirm')
    await clickKey('crew-let-go-confirm')
    await poll(
      'the zero-member crew state after letting go',
      { text: 'No one on your crew yet' },
      15_000
    )
    return confirm
  })

  await step('hire the same name again and see the suggested id', async () => {
    await clickKey('crew-hire-first')
    await poll('the Hire sheet again', { text: 'Hire a teammate' })
    await fillHireForm()
    await clickKey('crew-hire-save')
    await poll('the previously-let-go suggested-id error', { contains: 'was let go' }, 10_000)
    await poll('the retry-as-suggested-id action', { key: 'crew-hire-retry-id' }, 10_000)
    return await snap('suggested-id')
  })

  await step('retry with the suggested id so a member exists for the phone pass', async () => {
    await clickKey('crew-hire-retry-id')
    await poll('Ana in the rail after the suggested-id retry', { text: 'Ana' }, 20_000)
    await waitForComposerReady()
    return await snap('member-rehired')
  })

  await step('resize to a 390×844 phone window and show the member list drawer', async () => {
    await resizeWindow(390, 844)
    await poll('the phone Crew chrome', { key: 'crew-phone-menu' }, 15_000)
    await clickKey('crew-phone-menu')
    await poll('the rehired member row in the phone drawer', { key: 'crew-row-ana-2' }, 10_000)
    return await snap('phone-member-list')
  })

  await step('open the member chat at phone width', async () => {
    await clickKey('crew-row-ana-2')
    await waitForComposerReady()
    return await snap('phone-member-chat')
  })
}

let failure = null
try {
  await run()
} catch (error) {
  failure = error
} finally {
  try {
    driver?.close()
  } catch {
    // already closed
  }
  await writeSummary(failure)
}
if (failure) {
  console.error(failure.stack ?? failure.message)
  process.exit(1)
}
console.log(`Rune Crew live E2E passed; artifacts in ${out}`)
