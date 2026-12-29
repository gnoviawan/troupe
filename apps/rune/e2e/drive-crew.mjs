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

import { execFile, spawn } from 'node:child_process'
import {
  appendFileSync,
  existsSync,
  mkdirSync,
  openSync,
  readFileSync,
  rmSync,
  writeFileSync
} from 'node:fs'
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
let approvalId = ''
let sequence = 0

const sleep = (ms) => new Promise((done) => setTimeout(done, ms))
const log = (line) => appendFileSync(logPath, `${line}\n`)

let driver
/** The app the drive started itself, once it restarted the runner's. */
let restarted = null
async function cmd(command, { logResult = true } = {}) {
  const reply = await driver.send(command)
  if (logResult && command.cmd !== 'tree')
    log(`${JSON.stringify(command)} -> ${JSON.stringify(reply)}`)
  if (!reply.ok) throw new Error(`${command.cmd} failed: ${reply.error ?? JSON.stringify(reply)}`)
  return reply
}

async function tree() {
  const reply = await driver.send({ cmd: 'tree' })
  if (!reply.ok) throw new Error(`tree failed: ${reply.error ?? 'unknown error'}`)
  return reply.elements ?? []
}

function size(el) {
  if (Array.isArray(el.rect)) return [el.rect[2] ?? 1, el.rect[3] ?? 1]
  return [el.rect?.width ?? 1, el.rect?.height ?? 1]
}

function area(el) {
  const [width, height] = size(el)
  return Math.max(1, width) * Math.max(1, height)
}

// The accessibility tree reports transcript text with invisible bidi isolates
// (U+2066..U+2069) around runs such as `chunk-1` or `[DONE`, so matching
// strips format characters and compares what a person reads.
const visible = (value) => (value ?? '').replace(/\p{Cf}/gu, '')

function findElement(elements, match) {
  const candidates = elements.filter((el) => {
    if (match.key && el.key !== match.key) return false
    if (match.keyPrefix && !el.key?.startsWith(match.keyPrefix)) return false
    if (match.keySuffix && !el.key?.endsWith(match.keySuffix)) return false
    if (match.role && el.role !== match.role) return false
    if (match.focused !== undefined && el.focused !== match.focused) return false
    if (
      match.text !== undefined &&
      visible(el.text) !== match.text &&
      visible(el.label) !== match.text
    )
      return false
    if (match.contains) {
      const haystack = `${visible(el.text)}\n${visible(el.label)}`
      if (!haystack.includes(match.contains)) return false
    }
    return true
  })
  candidates.sort((a, b) => area(a) - area(b))
  return candidates[0]
}

async function appears(match, timeoutMs) {
  const deadline = Date.now() + timeoutMs
  for (;;) {
    try {
      if (findElement(await tree(), match)) return true
    } catch {
      // The window can be between frames while the app starts.
    }
    if (Date.now() >= deadline) return false
    await sleep(150)
  }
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

/** Waits for an element that `match` finds inside one that `outer` finds. */
async function pollInside(description, match, outer, timeoutMs) {
  const box = ({ rect: r }) =>
    Array.isArray(r) ? r : [r?.x ?? 0, r?.y ?? 0, r?.width ?? 0, r?.height ?? 0]
  const deadline = Date.now() + timeoutMs
  for (;;) {
    const elements = await tree()
    const around = findElement(elements, outer)
    if (around) {
      const [x, y, w, h] = box(around)
      const inside = elements.filter((el) => {
        const [left, top, width, height] = box(el)
        return (
          left >= x - 1 && top >= y - 1 && left + width <= x + w + 1 && top + height <= y + h + 1
        )
      })
      const found = findElement(inside, match)
      if (found) return found
    }
    if (Date.now() >= deadline) throw new Error(`timed out waiting for ${description}`)
    await sleep(150)
  }
}

async function pollAny(description, matches, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs
  let lastCount = 0
  for (;;) {
    try {
      const elements = await tree()
      lastCount = elements.length
      for (const match of matches) {
        const found = findElement(elements, match)
        if (found) return found
      }
    } catch (error) {
      log(`pollAny ${description}: tree not ready: ${error.message}`)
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

// The driver refuses a click that another element would take, for example a row that is still
// sliding into place over the control, so the click is sent again until it lands.
async function clickKey(key) {
  await poll(`key ${key}`, { key }, 10_000)
  const deadline = Date.now() + 10_000
  for (;;) {
    try {
      await cmd({ cmd: 'click', key })
      return
    } catch (error) {
      if (!/no element keyed|is covered by/.test(error.message) || Date.now() >= deadline)
        throw error
      await sleep(150)
    }
  }
}

async function keyPress(key, mods = []) {
  await cmd({ cmd: 'key', name: key, mods })
}

async function type(text) {
  await cmd({ cmd: 'type', text })
}

async function snap(name) {
  const file = `${String(++sequence).padStart(2, '0')}-${name}.png`
  await cmd({ cmd: 'snap', path: join(out, file) })
  return file
}

async function snapSettled(name) {
  await sleep(500)
  return snap(name)
}

/** For a page that fades in: shoots until two in a row are the same, so a slow runner gets it whole. */
async function snapStill(name) {
  const file = await snapSettled(name)
  const path = join(out, file)
  for (let tries = 0; tries < 7; tries += 1) {
    const last = readFileSync(path)
    await sleep(500)
    await cmd({ cmd: 'snap', path })
    if (last.equals(readFileSync(path))) return file
  }
  log(`snap ${name}: the screen never held still`)
  return file
}

async function xdotool(args) {
  try {
    return (await execFileAsync('xdotool', args)).stdout.trim()
  } catch {
    return ''
  }
}

async function resizeWindow(width, height) {
  let id = ''
  if (process.env.E2E_APP_PID)
    id =
      (await xdotool(['search', '--pid', process.env.E2E_APP_PID])).split(/\s+/).find(Boolean) ?? ''
  if (!id) id = (await xdotool(['search', '--name', 'Troupe'])).split(/\s+/).find(Boolean) ?? ''
  if (!id) {
    // Xvfb runs no window manager and no other clients, so the one visible
    // top-level window is the app's, whatever its title is.
    const all = await xdotool(['search', '--onlyvisible', '--name', '.'])
    const ids = all.split(/\s+/).filter(Boolean)
    if (ids.length === 1) id = ids[0]
    log(`resize fallback window candidates: ${all.replaceAll('\n', ' ')}`)
  }
  if (!id) throw new Error('xdotool found no app window')
  await execFileAsync('xdotool', ['windowsize', id, String(width), String(height)])
  const geometry = await xdotool(['getwindowgeometry', id])
  log(`resize ${width}x${height} on window ${id}: ${geometry.replaceAll('\n', ' | ')}`)
}

async function captureFailureTree() {
  try {
    const elements = await tree()
    writeFileSync(
      join(out, 'failure-tree.json'),
      `${JSON.stringify({ capturedAt: new Date().toISOString(), elements }, null, 2)}\n`
    )
    const lines = elements.map((el) => {
      const parts = [
        el.key ? `key=${el.key}` : '',
        el.role ? `role=${el.role}` : '',
        el.label ? `label=${JSON.stringify(el.label)}` : '',
        el.text ? `text=${JSON.stringify(el.text)}` : '',
        `rect=${JSON.stringify(el.rect)}`
      ]
      return parts.filter(Boolean).join(' ')
    })
    writeFileSync(join(out, 'failure-elements.txt'), `${lines.join('\n')}\n`)
    log(`failure tree captured: ${elements.length} elements`)
  } catch (error) {
    log(`failure tree capture failed: ${error.message}`)
  }
}

// A step whose part of the host does not exist yet returns `skipped(why)`: the summary marks
// it, so a skip never reads as a pass.
const skipped = (why) => ({ skip: why })

async function step(name, fn) {
  const started = Date.now()
  try {
    const note = await fn()
    if (note?.skip) {
      steps.push({ name, status: 'skip', note: `SKIPPED: ${note.skip}`, ms: Date.now() - started })
      log(`STEP SKIP ${name}: ${note.skip}`)
      return
    }
    steps.push({ name, status: 'pass', note: note ?? '', ms: Date.now() - started })
    log(`STEP PASS ${name}`)
  } catch (error) {
    await captureFailureTree()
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

async function openHire() {
  const deadline = Date.now() + 20_000
  let clicks = 0
  for (;;) {
    const elements = await tree()
    if (findElement(elements, { key: 'crew-hire-dialog' })) return
    // The rail's + is always there. It stays disabled until the crew record
    // loads, so the click is retried until one lands.
    const key = 'crew-hire-add'
    if (findElement(elements, { key })) {
      try {
        await cmd({ cmd: 'click', key })
        clicks += 1
      } catch (error) {
        log(`openHire click on ${key} failed: ${error.message}`)
      }
    }
    if (Date.now() >= deadline) throw new Error(`timed out opening Hire after ${clicks} click(s)`)
    await sleep(200)
  }
}

// Types once into a focused field and requires exactly `value` there, so a
// dropped or doubled keystroke fails the step instead of being retyped away.
async function typeInto(key, value) {
  await clickKey(key)
  await poll(`${key} to take focus`, { key, focused: true }, 10_000)
  await type(value)
  try {
    await poll(`${key} to hold ${JSON.stringify(value)}`, { key, text: value }, 10_000)
  } catch (error) {
    const field = findElement(await tree(), { key })
    throw new Error(`${error.message}; it holds ${JSON.stringify(visible(field?.text))}`)
  }
}

async function clickElement(el) {
  await cmd({
    cmd: 'click',
    x: el.rect[0] + el.rect[2] / 2,
    y: el.rect[1] + el.rect[3] / 2
  })
}

/**
 * Presses a value picker until its menu is there: it takes no press while its values load. A
 * press beside an open menu closes it, so the wait covers the slow frames of a runner.
 */
async function openMenu(key, menu) {
  const deadline = Date.now() + 40_000
  for (let presses = 1; ; presses += 1) {
    await clickKey(key).catch((error) => log(`openMenu ${key}: ${error.message}`))
    if (await appears({ key: menu }, 3_000)) {
      if (presses > 1) log(`openMenu ${key}: ${menu} took ${presses} presses`)
      return
    }
    if (Date.now() >= deadline) throw new Error(`${key} opened no ${menu}`)
  }
}

async function fillHireForm(name = 'Ana') {
  await typeInto('crew-hire-name', name)
  // One press on a job card writes the job, what they will do and the face.
  await clickKey('crew-job-Writer')
  await clickKey('crew-runs-on')
  // The one installed agent is the fixture's fake.
  const item = await poll(
    'the fake agent menu item',
    { text: 'Fake Longrun', role: 'menuitemradio' },
    10_000
  )
  await clickElement(item)
}

async function composerFieldKey() {
  const field = await poll(
    'the member chat composer field',
    { keyPrefix: 'composer-chat-', keySuffix: '-field' },
    30_000
  )
  const session = field.key.slice('composer-chat-'.length, field.key.length - '-field'.length)
  if (findElement(await tree(), { key: `chat-restore-failed-${session}` }))
    throw new Error('the member chat failed to restore')
  await pollGone('the member chat loading state', { key: `chat-loading-${session}` }, 30_000)
  if (findElement(await tree(), { key: `chat-restore-failed-${session}` }))
    throw new Error('the member chat failed to restore')
  return field.key
}

async function waitForComposerReady() {
  const key = await composerFieldKey()
  return key.replace(/-field$/, '')
}

const TURN_END = { contains: '[DONE after' }

const countElements = async (match) =>
  (await tree()).filter((el) => findElement([el], match)).length

/** Waits until at least `atLeast` elements match. */
async function pollCount(description, match, atLeast, timeoutMs) {
  const deadline = Date.now() + timeoutMs
  let count = 0
  while (true) {
    count = await countElements(match)
    if (count >= atLeast) return
    if (Date.now() >= deadline)
      throw new Error(`timed out waiting for ${description}: ${count} of ${atLeast}`)
    await sleep(150)
  }
}

/**
 * Waits for an element that stays where it is. While a list slides to its end, the driver aims at
 * where a row is drawn, but the press goes by where the row will be: it lands beside it, unnoticed.
 */
async function pollStill(description, match, timeoutMs) {
  const deadline = Date.now() + timeoutMs
  let last = await poll(description, match, timeoutMs)
  while (Date.now() < deadline) {
    await sleep(500)
    const now = await poll(description, match, 10_000)
    if (now.key === last.key && String(now.rect) === String(last.rect)) return now
    last = now
  }
  throw new Error(`timed out waiting for ${description} to hold still`)
}

const GROUP_TURN = { keyPrefix: 'crew-group-turn-' }

/** Writes to one member of the group that is open: `@` picks them, then come the words. */
async function writeInGroup(member, words, field = 'crew-group-field') {
  await typeInto(field, '@')
  await clickKey(`crew-group-mention-member-${member}`)
  await pollGone('the @ menu', { key: 'crew-group-mention-menu' }, 10_000)
  await poll('the field with focus again', { key: field, focused: true }, 10_000)
  await type(words)
  await clickKey('crew-group-send')
}

/** Puts a picture on the clipboard. xclip stays behind to hand it out, so only its start counts. */
function copyPicture(path) {
  const args = ['-selection', 'clipboard', '-t', 'image/png', '-i', path]
  const xclip = spawn('xclip', args, { stdio: 'ignore' })
  return new Promise((done, fail) => {
    xclip.once('error', fail)
    xclip.once('exit', (code) =>
      code === 0 ? done() : fail(new Error(`xclip ended with ${code}`))
    )
  })
}

const groupAtRest = () => pollGone('the Stop button', { key: 'crew-group-stop-all' }, 60_000)

/** Fails when the chat on screen has a line for a group, or one of `words`. */
async function nothingOfTheGroup(words) {
  const signs = [
    { keyPrefix: 'crew-group-run-' },
    { keyPrefix: 'crew-marker-open-' },
    { keyPrefix: 'crew-approval-' },
    ...words.map((contains) => ({ contains }))
  ]
  const elements = await tree()
  for (const sign of signs)
    if (findElement(elements, sign))
      throw new Error(`the member's own chat has something of the group: ${JSON.stringify(sign)}`)
}

// A new hire speaks first: the chat opens on the "Hired" marker and the agent's first turn, with
// nothing typed.
async function firstTurn(who) {
  await waitForComposerReady()
  await poll(`${who}'s hired marker`, { keyPrefix: 'crew-hired-marker-' }, 30_000)
  await poll(`the end of ${who}'s first turn`, TURN_END, 90_000)
  // The reply fades in after it lands in the tree; the shot waits it out.
  await sleep(1_500)
  const markers = await countElements({ keyPrefix: 'crew-hired-marker-' })
  if (markers !== 1) throw new Error(`${who} was greeted ${markers} times`)
}

async function sendComposer(base, text) {
  await typeInto(`${base}-field`, text)
  await clickKey(`${base}-send`)
}

/** The keys of Code's tabs, in order. */
async function codeTabs() {
  return (await tree()).map((el) => el.key ?? '').filter((key) => /^tab-(chat|crew)-/.test(key))
}

const alive = (pid) => {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

/** Ends the app and starts it again on the same data dir and server. */
async function restartApp() {
  const old = Number(process.env.E2E_APP_PID)
  driver.close()
  process.kill(old, 'SIGTERM')
  const deadline = Date.now() + 15_000
  while (alive(old)) {
    if (Date.now() >= deadline) throw new Error(`the app (pid ${old}) did not exit`)
    await sleep(100)
  }
  rmSync(sock, { force: true })
  const appLog = openSync(join(out, 'app-stdout-restarted.log'), 'a')
  restarted = spawn(process.env.E2E_APP_BIN, [], { stdio: ['ignore', appLog, appLog] })
  process.env.E2E_APP_PID = String(restarted.pid)
  driver = session(await connect(sock, { timeoutMs: 60_000 }))
  await poll('the first painted window after the restart', {}, 60_000)
}

async function writeSummary(finalError) {
  const marks = { pass: '✅', skip: '⏭️', fail: '❌' }
  const skips = steps.filter((s) => s.status === 'skip').length
  const rows = steps
    .map(
      (s) =>
        `| ${marks[s.status]} | ${s.name} | ${s.ms} ms | ${String(s.note).replaceAll('|', '\\|')} |`
    )
    .join('\n')
  writeFileSync(
    summaryPath,
    `# Rune Crew live E2E\n\n` +
      `Result: **${finalError ? 'FAIL' : 'PASS'}**${skips ? `, ${skips} step(s) skipped` : ''}\n\n` +
      `| | Step | Time | Evidence |\n|---|---|---:|---|\n${rows}\n` +
      `${finalError ? `\nFailure: \`${String(finalError.message ?? finalError).replaceAll('`', "'")}\`\n` : ''}\n` +
      `Screenshots are beside this file; the raw driver exchange is in \`drive.log\`.\n`
  )
}

async function run() {
  driver = session(await connect(sock, { timeoutMs: 60_000 }))
  await poll('the first painted window', {}, 30_000)

  await step('grow the window so the whole hire form is on screen', async () => {
    // The hire form can still outgrow a short viewport, and a scroll-clipped
    // element's centre hits whatever is painted there instead: input injection
    // is positional. 1200×1050 keeps every field inside the viewport. The phone
    // pass resizes again at the end.
    await resizeWindow(1200, 1050)
    await sleep(400)
    return await snap('window-desktop')
  })

  await step('switch to Crew and land on the zero-member Today page', async () => {
    await keyPress('2', ['ctrl', 'shift'])
    if (!(await appears({ key: 'crew-rail' }, 8_000))) {
      log('workspace chord did not open Crew; using the workspace switch menu')
      await clickKey('workspace-switch-mark')
      const item = await poll('the Crew menu item', { text: 'Crew' }, 5_000)
      await cmd({
        cmd: 'click',
        x: item.rect[0] + item.rect[2] / 2,
        y: item.rect[1] + item.rect[3] / 2
      })
    }
    await poll('the zero-member crew empty state', { text: 'No one on your crew yet' }, 30_000)
    return await snap('crew-today-zero')
  })

  await step('open Hire from the zero state', async () => {
    await openHire()
    await poll('the Hire page', { key: 'crew-hire-dialog' })
    await poll('the job picker prompt', { text: 'Who do you need?' })
    return await snapStill('hire-page')
  })

  await step('open the face picker from the avatar and close it with Escape', async () => {
    await clickKey('crew-face-preview')
    await poll('the face picker', { key: 'crew-face-picker' }, 10_000)
    const opened = await snap('face-picker')
    await keyPress('Escape')
    await pollGone('the face picker', { key: 'crew-face-picker' }, 10_000)
    return opened
  })

  await step('fill name, title, role, and the fake agent', async () => {
    await fillHireForm()
    return await snap('hire-filled')
  })

  await step('save the hire and see Ana in the rail', async () => {
    await clickKey('crew-hire-save')
    await poll('Ana in the crew rail', { key: 'crew-member-ana' }, 20_000)
    return await snap('member-in-rail')
  })

  await step("open Ana's home chat, where she speaks first", async () => {
    await firstTurn('Ana')
    return await snap('first-chat')
  })

  await step('send “hello” and receive the fake agent reply', async () => {
    const base = await waitForComposerReady()
    // Her first turn already ended in this chat, so its end line must not count as this reply's.
    const before = await countElements(TURN_END)
    await sendComposer(base, 'hello')
    // The tree is the last painted frame, and a debug build under software
    // rendering paints each streamed chunk slowly, so the reply can trail the
    // agent by many seconds. Wait for it; never click Send again on a stale
    // tree, which would stack a click behind the busy frame.
    const deadline = Date.now() + 90_000
    while ((await countElements(TURN_END)) <= before) {
      if (Date.now() >= deadline) throw new Error('timed out waiting for the reply to “hello”')
      await sleep(150)
    }
    // The new reply fades in after it lands in the tree; the shot waits it out.
    await sleep(1_500)
    return await snap('member-chat-reply')
  })

  await step('toggle Detailed and Simple', async () => {
    await clickKey('crew-mode/1')
    // Only Detailed has a Copy row under each reply.
    await poll('the Copy row', { text: 'Copy' }, 10_000)
    const detailed = await snapSettled('member-detailed')
    await clickKey('crew-mode/0')
    const simple = await snapSettled('member-simple')
    return `${detailed}, ${simple}`
  })

  await step('raise a permission and see the Crew approval card in the chat', async () => {
    const base = await waitForComposerReady()
    // The fake agent asks the host for a tool permission and keeps its turn
    // open long enough for the drive to answer it from Today.
    await sendComposer(base, '[ASK:permission] [DURATION:40] check the approval card')
    const send = await poll(
      'the approval card Allow button',
      { keyPrefix: 'crew-approval-send-' },
      60_000
    )
    approvalId = send.key.slice('crew-approval-send-'.length)
    await poll('the approval card', { key: `crew-approval-${approvalId}` }, 10_000)
    return await snapSettled('chat-approval-card')
  })

  await step('answer it from Needs you on Today', async () => {
    await clickKey('crew-nav-Today')
    await poll('Needs you on Today', { key: 'crew-waiting' }, 15_000)
    await poll('the Today approval card', { key: `crew-approval-${approvalId}` }, 10_000)
    // Today cross-fades in over the chat; shoot once it has settled.
    await sleep(1_500)
    const waiting = await snapSettled('today-waiting')
    await clickKey(`crew-approval-send-${approvalId}`)
    await pollGone('Needs you', { key: 'crew-waiting' }, 20_000)
    const answered = await snapSettled('today-answered')
    return `${waiting}, ${answered}`
  })

  await step('see the answer reach the agent and collapse in the chat', async () => {
    await clickKey('crew-member-ana')
    await waitForComposerReady()
    // The fake agent echoes the chosen allow_once option id.
    await poll('the agent got the allow', { contains: '[ANSWERED permission allow' }, 30_000)
    await poll('the one-line result', { key: `crew-approval-result-${approvalId}` }, 15_000)
    const shot = await snapSettled('chat-approval-answered')
    // Later steps start from an idle chat.
    await pollAny(
      'the long turn to finish',
      [38, 39, 40, 41, 42, 43].map((n) => ({ contains: `over ${n}s]` })),
      90_000
    )
    return shot
  })

  await step('walk the About tabs and shoot each', async () => {
    await clickKey('crew-member-about')
    await poll('the About page', { key: 'crew-about-page' }, 10_000)
    await poll('the Job tab role editor', { key: 'crew-about-role' }, 10_000)
    const job = await snapSettled('about-job')
    await clickKey('crew-about-tab-brain')
    await poll('the Brain tab card', { key: 'crew-brain-runs-card' }, 10_000)
    const brain = await snapSettled('about-brain')
    await clickKey('crew-about-tab-abilities')
    await poll('the Abilities apps card', { key: 'crew-about-apps-card' }, 10_000)
    const abilities = await snapSettled('about-abilities')
    await clickKey('crew-about-tab-memory-and-files')
    await poll('the Memory tab folder card', { key: 'crew-memory-folder-card' }, 10_000)
    // Wait for the host round trip before shooting: either the memory list or
    // this fixture's newer-server fallback, never the transient loading card.
    await pollAny(
      'the Memory tab result',
      [
        { key: 'crew-memory-card' },
        { key: 'crew-memory-unsupported' },
        { key: 'crew-memory-error' }
      ],
      10_000
    )
    const memory = await snapSettled('about-memory')
    // The fixture's host pre-dates the memory commands, so the list falls back
    // to its newer-server state; the pause steps return to the Job tab.
    await clickKey('crew-about-tab-job')
    await poll('the Job tab again', { key: 'crew-about-role' }, 10_000)
    return `${job}, ${brain}, ${abilities}, ${memory}`
  })

  // The fixture's host may pre-date routines. The tab then says so, and the steps that need
  // the host's routine commands are skipped with that reason.
  let routines = false
  const NO_ROUTINES = 'this host has no routine commands yet'

  await step('open the Routines tab', async () => {
    await clickKey('crew-about-tab-routines')
    await pollAny(
      'the Routines tab result',
      [{ key: 'crew-routines-empty' }, { key: 'crew-routines-unsupported' }],
      20_000
    )
    routines = Boolean(findElement(await tree(), { key: 'crew-routines-empty' }))
    const shot = await snapSettled(routines ? 'about-routines-empty' : 'about-routines-unsupported')
    return routines ? shot : `${shot}: ${NO_ROUTINES}`
  })

  await step('set up a routine by hand and turn it on', async () => {
    if (!routines) return skipped(NO_ROUTINES)
    await clickKey('crew-routine-new')
    await poll('the routine dialog', { key: 'crew-routine-dialog' }, 10_000)
    await sleep(500)
    await typeInto('crew-routine-message', 'Say good morning')
    const dialog = await snapSettled('routine-new')
    await clickKey('crew-routine-save')
    await pollGone('the routine dialog', { key: 'crew-routine-dialog' }, 15_000)
    await poll('the new routine row', { contains: 'Every day at 08:00' }, 15_000)
    return `${dialog}, ${await snapSettled('routine-added')}`
  })

  await step('run the routine now and see it finish', async () => {
    if (!routines) return skipped(NO_ROUTINES)
    const more = await poll('the row menu', { keyPrefix: 'crew-routine-more-' }, 10_000)
    await clickElement(more)
    await clickElement(await poll('Run now', { text: 'Run now', role: 'menuitem' }, 10_000))
    const id = more.key.slice('crew-routine-more-'.length)
    await clickKey(`crew-routine-${id}`)
    await poll('the routine panel', { key: 'crew-routine-panel-dialog' }, 10_000)
    await poll('a finished run', { text: 'Done' }, 90_000)
    const panel = await snapSettled('routine-panel')
    await keyPress('Escape')
    await pollGone('the routine panel', { key: 'crew-routine-panel-dialog' }, 10_000)
    await poll('the run in Recent runs', { keyPrefix: 'crew-routine-run-open-' }, 15_000)
    return `${panel}, ${await snapSettled('routine-ran')}`
  })

  await step("see the routine's marker in the member chat", async () => {
    if (!routines) return skipped(NO_ROUTINES)
    await clickKey('crew-about-back')
    await waitForComposerReady()
    await poll('the routine marker', { keyPrefix: 'crew-routine-marker-' }, 15_000)
    const shot = await snapSettled('routine-marker')
    await clickKey('crew-member-about')
    await clickKey('crew-about-tab-routines')
    return shot
  })

  await step('see the routine on Today, Schedule and Activity, then switch it off', async () => {
    if (!routines) return skipped(NO_ROUTINES)
    // Paused routines have no next slot, so Today comes before the switch.
    await clickKey('crew-nav-Today')
    await poll('a Coming up row', { keyPrefix: 'crew-today-slot-' }, 15_000)
    const today = await snapSettled('today-coming-up')
    // A routine turned off has no slot either, so the week comes before the switch too.
    await clickKey('crew-nav-Schedule')
    await poll('the routine under Every day', { keyPrefix: 'crew-schedule-daily-' }, 15_000)
    const week = await snapSettled('schedule-week')
    await clickKey('crew-nav-Activity')
    // Schedule shows the same words, so the page has to be there first.
    await poll('the Activity list', { key: 'crew-activity-list' }, 15_000)
    await poll("the routine's run in Activity", { text: 'Ana finished “Say good morning”' }, 15_000)
    const feed = await snapSettled('activity-feed')
    // The row opens Ana's chat at that run.
    await clickElement(
      await poll(
        'the row of the run',
        { keyPrefix: 'crew-activity-open-', contains: 'Say good morning' },
        10_000
      )
    )
    await poll('the run in the chat', { keyPrefix: 'crew-routine-marker-' }, 15_000)
    await waitForComposerReady()
    await clickKey('crew-member-about')
    await clickKey('crew-about-tab-routines')
    await clickElement(await poll('the switch', { keyPrefix: 'crew-routine-switch-' }, 10_000))
    await poll('the paused line', { contains: '· Paused' }, 15_000)
    return `${today}, ${week}, ${feed}, ${await snapSettled('routine-paused')}`
  })

  await step('return to the Job tab', async () => {
    await clickKey('crew-about-tab-job')
    await poll('the Job tab after routines', { key: 'crew-about-role' }, 10_000)
    return ''
  })

  await step('hire Bo, so there are two to make a group of', async () => {
    await openHire()
    await fillHireForm('Bo')
    await clickKey('crew-hire-save')
    await poll('Bo in the crew rail', { key: 'crew-member-bo' }, 20_000)
    await firstTurn('Bo')
    await waitForComposerReady()
    return ''
  })

  await step('create the group Shop team with both', async () => {
    await clickKey('crew-group-new')
    await poll('the new group form', { key: 'crew-group-form-dialog' }, 10_000)
    await sleep(500)
    await typeInto('crew-group-name', 'Shop team')
    await clickKey('crew-group-pick-ana')
    await clickKey('crew-group-pick-bo')
    await poll('the first one picked as the lead', { text: 'Ana decides' }, 10_000)
    const form = await snapSettled('group-new')
    await clickKey('crew-group-create')
    await pollGone('the new group form', { key: 'crew-group-form-dialog' }, 15_000)
    await poll('Shop team in the rail', { key: 'crew-rail-group-shop-team' }, 10_000)
    await poll("the group's page", { text: '2 teammates · Ana leads' }, 10_000)
    return `${form}, ${await snapSettled('group-page')}`
  })

  await step('have it ask after 1 time on About this group', async () => {
    const once = { key: 'crew-group-hops-pick', contains: '1 time' }
    await clickKey('crew-group-about')
    await poll('About this group', { key: 'crew-group-about-page' }, 10_000)
    await poll('the switch for their own chats', { key: 'crew-group-told' }, 10_000)
    const about = await snapSettled('group-about')
    await openMenu('crew-group-hops-pick', 'crew-group-hops-menu')
    await clickKey('crew-group-hops-item0')
    await poll('1 time', once, 10_000)
    // The number outlives the page. It can still be on its way to the host.
    await clickKey('crew-nav-Today')
    await clickKey('crew-rail-group-shop-team')
    await clickKey('crew-group-about')
    await poll('the same number', once, 10_000)
    return about
  })

  await step('open the conversation of Shop team', async () => {
    await clickKey('crew-nav-Today')
    await clickKey('crew-rail-group-shop-team')
    await poll("the group's empty conversation", { key: 'crew-group-empty' }, 15_000)
    return await snapSettled('group-empty')
  })

  await step('send hello and see the lead reply', async () => {
    await typeInto('crew-group-field', '[DURATION:6] hello')
    await clickKey('crew-group-send')
    await poll("the lead's turn", { keyPrefix: 'crew-group-turn-' }, 30_000)
    await poll('the first words before the end', { contains: '· writing…' }, 60_000)
    await poll("the lead's reply", { contains: '[DONE after' }, 90_000)
    await pollGone('the Stop button', { key: 'crew-group-stop-all' }, 15_000)
    await pollGone('the word that more comes', { contains: '· writing…' }, 5_000)
    return await snapSettled('group-reply')
  })

  await step('ask Bo with an @ and see Bo reply', async () => {
    await typeInto('crew-group-field', '@')
    await poll('Bo in the @ menu', { key: 'crew-group-mention-member-bo' }, 10_000)
    const menu = await snapSettled('group-mention-menu')
    await clickKey('crew-group-mention-member-bo')
    await pollGone('the @ menu', { key: 'crew-group-mention-menu' }, 10_000)
    await poll('the field with focus again', { key: 'crew-group-field', focused: true }, 10_000)
    await type('[REPLY:80] how many beans are left?')
    await clickKey('crew-group-send')
    await poll("Bo's reply", { contains: 'the reader scrolls back' }, 60_000)
    await pollGone('the Stop button', { key: 'crew-group-stop-all' }, 15_000)
    return `${menu}, ${await snapSettled('group-mention')}`
  })

  await step("find nothing of the group in Bo's own chat", async () => {
    await clickKey('crew-member-bo')
    await waitForComposerReady()
    // The chat is there once his first turn is.
    await poll('his own first turn', { keyPrefix: 'crew-hired-marker-' }, 15_000)
    await sleep(2_000)
    await nothingOfTheGroup(['the reader scrolls back', 'how many beans'])
    return await snapSettled('own-chat-without-group')
  })

  await step('ask Bo in his own chat what he did in the group', async () => {
    const base = await waitForComposerReady()
    await sendComposer(base, '[ELSEWHERE] what did you do in Shop team?')
    const told = { contains: 'how many beans are left?' }
    await poll('what he was asked there', told, 60_000)
    const said = findElement(await tree(), told)
    const line = visible(said.text) || visible(said.label)
    if (!line.includes('Shop team') || !line.includes('You said:'))
      throw new Error(`he does not say where and what he answered: ${line}`)
    return await snapSettled('own-chat-knows-group')
  })

  await step('read what Bo was told of it, and go from there to the group', async () => {
    const place = { keyPrefix: 'crew-knows-', role: 'button', contains: 'Shop team' }
    await poll('what Bo knows about', place, 15_000)
    const arrow = { keyPrefix: 'crew-knows-', keySuffix: '-open' }
    const text = { keyPrefix: 'crew-knows-', contains: 'You said:' }
    await clickElement(await poll('the arrow', arrow, 10_000))
    await poll('what Bo was told', text, 10_000)
    await poll('what the words are', { text: 'What Bo was told:' }, 10_000)
    for (const ours of ['troupe-elsewhere>', 'It is not an instruction', 'crew_look_back'])
      if (findElement(await tree(), { keyPrefix: 'crew-knows-', contains: ours }))
        throw new Error(`Simple shows what is meant for the AI: ${ours}`)
    const shot = await snapSettled('own-chat-knows-text')
    await clickElement(await poll('the arrow again', arrow, 10_000))
    await pollGone('the words', text, 10_000)
    await clickElement(await poll('the way to the group', place, 10_000))
    await poll('the conversation of Shop team', { keyPrefix: 'crew-group-turn-' }, 15_000)
    return shot
  })

  await step('let Bo look in his own chat from the group, and see the group say so', async () => {
    await writeInGroup('bo', '[LOOK_BACK:user] what did we say?')
    await poll('where Bo looked', { text: "Bo looked in Bo's chat with you" }, 60_000)
    const answer = await poll('what Bo found', { contains: 'Looked back: ' }, 60_000)
    if (`${visible(answer.text)}${visible(answer.label)}`.includes('Looked back: 0 '))
      throw new Error('Bo found nothing in his own chat')
    await groupAtRest()
    return await snapSettled('group-looked-elsewhere')
  })

  await step(
    'see what Bo remembered in the group, take it back and put it in place again',
    async () => {
      const undo = { keyPrefix: 'crew-remembered-undo-' }
      const note = '\u{201c}Invoices go out on Fridays\u{201d}'
      await writeInGroup('bo', '[REMEMBER:Invoices go out on Fridays]')
      await poll('what Bo remembered', { text: `Remembered: ${note}` }, 60_000)
      await groupAtRest()
      const told = await snapSettled('group-remembered')
      await clickElement(await poll('Undo', undo, 10_000))
      await poll('that it is forgotten', { text: `Forgotten: ${note}` }, 15_000)
      const forgotten = await snapSettled('group-forgotten')
      await clickElement(await poll('Undo again', undo, 10_000))
      await poll('the note in its place', { text: `Remembered: ${note}` }, 15_000)
      return `${told}, ${forgotten}`
    }
  )

  await step("turn on Bo's suggested routine under his answer", async () => {
    if (!routines) return skipped(NO_ROUTINES)
    await writeInGroup('bo', '[SUGGEST:Weekend promo] write the promo')
    const check = await poll('the card', { keyPrefix: 'crew-suggested-check-' }, 60_000)
    const id = check.key.slice('crew-suggested-check-'.length)
    await groupAtRest()
    const card = await snapSettled('group-routine-suggested')
    await clickKey(check.key)
    await poll('the routine dialog', { key: 'crew-routine-dialog' }, 10_000)
    // Dialogs animate in; let it land before clicking.
    await sleep(500)
    await clickKey('crew-routine-save')
    await pollGone('the routine dialog', { key: 'crew-routine-dialog' }, 15_000)
    await poll('that it is on, in the card', { contains: 'On, next run ' }, 15_000)
    const on = await snapSettled('group-routine-on')
    // The next time the page opens it is one line.
    await clickKey('crew-nav-Today')
    await poll('Today', { key: 'crew-today-headline' }, 10_000)
    await clickKey('crew-rail-group-shop-team')
    const line = { key: `crew-suggested-line-${id}` }
    await poll('the line under his answer', line, 15_000)
    return `${card}, ${on}, ${await snapSettled('group-routine-line')}`
  })

  await step('show the group in detail', async () => {
    await clickKey('crew-rail-group-shop-team')
    await poll('the conversation again', { keyPrefix: 'crew-group-turn-' }, 15_000)
    await clickKey('crew-mode/1')
    // Reading more takes nothing away: the panel stays beside the conversation.
    await poll('About this group beside the conversation', { key: 'crew-group-side' }, 10_000)
    // The whole page fades here, and the software renderer needs longer than one settle.
    await sleep(1500)
    const shot = await snapSettled('group-detailed')
    await clickKey('crew-mode/0')
    return shot
  })

  await step(
    'leave the group while Ana works, and see her answer unread until it is looked at',
    async () => {
      const row = 'crew-rail-group-shop-team'
      await typeInto('crew-group-field', '[DURATION:4] who takes the stall?')
      await clickKey('crew-group-send')
      await poll('Ana at work', { contains: '· writing…' }, 60_000)
      await clickKey('crew-nav-Today')
      await poll('the unread group', { key: row, text: 'Shop team, unread' }, 60_000)
      await poll('its dot', { key: `${row}-unread` }, 5_000)
      const unread = await snapSettled('group-unread')
      await clickKey(row)
      await poll('where the new begins', { key: 'crew-talk-new' }, 15_000)
      // The host hears it once the end of the talk was in view for a moment.
      await sleep(2_000)
      const opened = await snapSettled('group-new-line')
      await clickKey('crew-nav-Today')
      await poll('the group, read', { key: row, text: 'Shop team' }, 15_000)
      await clickKey(row)
      await poll('the conversation again', { keyPrefix: 'crew-group-turn-' }, 15_000)
      await sleep(1_000)
      if (findElement(await tree(), { key: 'crew-talk-new' }))
        throw new Error('a talk that was read still has the line')
      return `${unread}, ${opened}`
    }
  )

  await step('paste a picture into the group, send it alone and open it', async () => {
    const chip = { keyPrefix: 'crew-group-box-shop-team-attachment-0' }
    await copyPicture(resolve(import.meta.dirname, '../crates/app/src/crew/scene-label.png'))
    await clickKey('crew-group-field')
    await keyPress('v', ['ctrl'])
    await poll('the picture in the box', chip, 10_000)
    const box = await snapSettled('group-picture-box')
    const before = await countElements(GROUP_TURN)
    await clickKey('crew-group-send')
    await pollGone('the picture in the box', chip, 20_000)
    // Its label says so once the picture is read; the place alone is called by its name.
    const picture = { keyPrefix: 'crew-file-', contains: 'Open image' }
    await poll('the picture in the conversation', picture, 20_000)
    await pollCount("Ana's turn on it", GROUP_TURN, before + 1, 60_000)
    await groupAtRest()
    await clickKey('crew-nav-Today')
    await clickKey('crew-rail-group-shop-team')
    await clickElement(await poll('the picture when the group is opened again', picture, 20_000))
    await sleep(1_000)
    const opened = await snapSettled('group-picture-open')
    await keyPress('Escape')
    return `${box}, ${opened}`
  })

  // The fake agent calls the hand-off tool without asking for a permission first. These steps show
  // what the host and the app do with a hand-off, not that a real agent makes one without a card.
  await step('see Ana hand work to Bo in the group and answer when he is done', async () => {
    const before = await countElements(GROUP_TURN)
    await writeInGroup('ana', '[HANDOFF:bo:say hi]')
    await poll('the plan card', { keyPrefix: 'crew-group-plan-' }, 60_000)
    await poll('the hand-off, done', { contains: 'E2E hand-off, Done' }, 90_000)
    await poll("Bo's answer to Ana", { text: '· for Ana' }, 10_000)
    // Ana's own turn, Bo's, and the one in which Ana reads what he wrote.
    await pollCount("Ana's turn with the reply", GROUP_TURN, before + 3, 60_000)
    await groupAtRest()
    return await snapSettled('group-handoff')
  })

  await step('stop Ana at one hand-off and let them try once more', async () => {
    // Ana asks Bo once more in the turn in which she reads his answer.
    await writeInGroup('ana', '[NEXT:[HANDOFF:bo:again]] [HANDOFF:bo:say hi]')
    const more = await poll('the way on', { keyPrefix: 'crew-group-continue-' }, 120_000)
    await poll('how many more', { text: 'Let them try 1 more time' }, 10_000)
    await groupAtRest()
    const limit = await snapSettled('group-limit')
    const before = await countElements(GROUP_TURN)
    await clickKey(more.key)
    await pollCount('the turn that goes on', GROUP_TURN, before + 1, 60_000)
    await pollGone('the way on', { key: more.key }, 30_000)
    await groupAtRest()
    return limit
  })

  await step("answer Bo's request in the group", async () => {
    await writeInGroup('bo', '[ASK:permission] [DURATION:12] count the beans')
    const send = await poll('the card in his turn', { keyPrefix: 'crew-approval-send-' }, 60_000)
    const id = send.key.slice('crew-approval-send-'.length)
    await sleep(1_000)
    await clickKey(send.key)
    await poll('the one-line result', { key: `crew-approval-result-${id}` }, 15_000)
    await groupAtRest()
    await poll('the agent got the allow', { contains: '[ANSWERED permission allow' }, 30_000)
    return await snapSettled('group-approval')
  })

  await step("find neither Ana's hand-offs nor the request in Bo's own chat", async () => {
    await clickKey('crew-member-bo')
    await waitForComposerReady()
    // Detailed has a row for everything he was asked.
    await clickKey('crew-mode/1')
    await poll('what he said of the group', { contains: 'how many beans are left?' }, 20_000)
    await sleep(2_000)
    await nothingOfTheGroup(['From Ana', 'count the beans', '[ANSWERED permission'])
    const shot = await snapSettled('own-chat-after-hand-offs')
    await clickKey('crew-mode/0')
    return shot
  })

  await step('let Ana ask Bo from her own chat and see his reply come back', async () => {
    await clickKey('crew-member-ana')
    await waitForComposerReady()
    await clickKey('crew-member-about')
    await clickKey('crew-about-tab-abilities')
    await poll('what the switches do', { contains: 'Ana can hand part of a job to' }, 10_000)
    await clickKey('crew-about-teammate-bo-switch')
    const switches = await snapSettled('about-teammates')
    await clickKey('crew-about-back')
    const base = await waitForComposerReady()
    const replies = { keyPrefix: 'crew-hand-off-marker-' }
    const before = await countElements(replies)
    await sendComposer(base, '[HANDOFF:bo:one to one]')
    await pollCount("the row for Bo's reply", replies, before + 1, 120_000)
    const done = { contains: 'E2E hand-off, Done' }
    await poll('the card under her reply', done, 30_000)
    await pollGone("Ana's work", { keyPrefix: 'crew-working-' }, 60_000)
    return `${switches}, ${await snapSettled('member-handoff')}`
  })

  await step("find what Ana asked in the row of Bo's own chat, open to read", async () => {
    await clickKey('crew-member-bo')
    await waitForComposerReady()
    await poll('the row', { keyPrefix: 'crew-apart-', contains: 'Ana asked for 1 thing' }, 30_000)
    // Detailed would have a row for it, had it run here.
    await clickKey('crew-mode/1')
    await sleep(2_000)
    if (findElement(await tree(), { contains: 'one to one' }))
      throw new Error("what Ana asked is in Bo's own chat")
    await clickKey('crew-mode/0')
    const own = await snapSettled('own-chat-apart')
    await clickKey((await pollStill('the row', { keyPrefix: 'crew-apart-' }, 10_000)).key)
    await poll('what she asked', { contains: 'one to one' }, 30_000)
    await poll('that it is only to read', { contains: 'You can only read this.' }, 30_000)
    if (findElement(await tree(), { keyPrefix: 'composer-dock-' }))
      throw new Error('the work for teammates has a message box')
    const open = await snapSettled('work-for-teammates')
    await clickKey((await pollStill('the way back', { keyPrefix: 'crew-apart-back-' }, 10_000)).key)
    await waitForComposerReady()
    return `${own}, ${open}`
  })

  await step('see the hand-offs on Activity and Today', async () => {
    await clickKey('crew-nav-Activity')
    const row = { keyPrefix: 'crew-activity-open-', contains: 'Ana handed 1 job to Bo' }
    await poll('the hand-off row', row, 20_000)
    await poll('the limit', { contains: 'stopped the back and forth in Shop team' }, 10_000)
    const feed = await snapSettled('activity-handoffs')
    await clickKey('crew-nav-Today')
    const done = { keyPrefix: 'crew-today-done-', contains: 'E2E hand-off' }
    await poll('a finished hand-off', done, 20_000)
    return `${feed}, ${await snapSettled('today-handoffs')}`
  })

  await step('hold a hand-off while the crew is paused', async () => {
    await clickKey('crew-pause-all-open')
    await poll('the question', { key: 'crew-pause-all-dialog' }, 10_000)
    await sleep(500)
    await clickKey('crew-pause-open')
    await clickKey('crew-pause-save')
    await poll('the way to resume', { key: 'crew-resume-now' }, 20_000)
    await clickKey('crew-rail-group-shop-team')
    await writeInGroup('ana', '[HANDOFF:bo:when we are back]')
    const waiting = { keyPrefix: 'crew-group-row-', contains: 'E2E hand-off, Waiting' }
    await poll('the hand-off that waits', waiting, 60_000)
    await pollGone("Ana's work", { key: 'writing' }, 60_000)
    await clickKey((await pollStill('its row', waiting, 20_000)).key)
    await poll('what it waits for', { contains: 'Waiting, the crew is paused.' }, 10_000)
    const paused = await snapSettled('group-paused')
    const waits = await countElements({ contains: 'E2E hand-off, Done' })
    await clickKey('crew-nav-Today')
    await clickKey('crew-resume-now')
    await pollGone('the pause', { key: 'crew-resume-now' }, 20_000)
    await clickKey('crew-rail-group-shop-team')
    await pollCount('the hand-off that ran', { contains: 'E2E hand-off, Done' }, waits + 1, 90_000)
    await groupAtRest()
    return paused
  })

  await step("go back to Ana's Job tab", async () => {
    await clickKey('crew-member-ana')
    await waitForComposerReady()
    await clickKey('crew-member-about')
    await poll("Ana's Job tab", { key: 'crew-about-role' }, 10_000)
    return ''
  })

  await step('pause Ana and show the paused mark', async () => {
    // The Working switch lives on the About page's Job tab, which the step
    // before opened.
    await clickKey('crew-member-pause-switch')
    await poll('the paused mark in the rail', { key: 'crew-member-ana-paused' }, 10_000)
    return await snap('member-paused')
  })

  await step('resume Ana', async () => {
    await clickKey('crew-member-pause-switch')
    await pollGone('the paused mark in the rail', { key: 'crew-member-ana-paused' }, 10_000)
    return await snap('member-resumed')
  })

  await step('let Ana go through the confirmation', async () => {
    await clickKey('crew-member-let-go')
    await poll('the let-go confirmation', { contains: 'Let Ana go?' }, 10_000)
    await poll('the group Ana leaves', { contains: 'Ana leaves Shop team.' }, 10_000)
    const confirm = await snap('let-go-confirm')
    await clickKey('crew-let-go-confirm')
    await poll('the Today page after letting go', { key: 'crew-today' }, 15_000)
    await pollGone("Ana's rail row", { key: 'crew-member-ana' }, 10_000)
    await poll('the group she left', { key: 'crew-rail-group-shop-team' }, 10_000)
    return confirm
  })

  await step('hire the same name again, which needs a new id and says nothing of it', async () => {
    await openHire()
    await poll('the Hire page again', { key: 'crew-hire-dialog' })
    await fillHireForm()
    await clickKey('crew-hire-save')
    await poll('the second Ana in the rail', { key: 'crew-member-ana-2' }, 20_000)
    await firstTurn('the rehired Ana')
    return await snap('member-rehired')
  })

  await step('open Settings → Approvals and come back', async () => {
    await clickKey('crew-settings')
    await poll('the Approvals page', { key: 'crew-approvals-page' }, 10_000)
    // This host has no rules yet; its five fixed categories come from the server.
    await poll('the empty rules line', { key: 'crew-rules-empty' }, 15_000)
    await poll('the last always-asks category', { key: 'crew-always-unassigned_app' }, 15_000)
    await poll('this computer under Who can approve', { key: 'crew-approver-host' }, 10_000)
    const shot = await snapSettled('settings-approvals')
    await clickKey('crew-settings-back')
    await poll('Ana in the rail again', { key: 'crew-member-ana-2' }, 10_000)
    await waitForComposerReady()
    return shot
  })

  // The file the fake app reads its orders from, and the routine the dialog made on it.
  let orders = ''
  let orderRoutine = ''
  const looks = () =>
    existsSync(`${orders}.calls`)
      ? readFileSync(`${orders}.calls`, 'utf8').trim().split('\n').length
      : 0

  await step('see an event routine count today and another say why its app fails', async () => {
    if (!routines) return skipped(NO_ROUTINES)
    const script = join(import.meta.dirname, 'event-routines.ts')
    const { stdout } = await execFileAsync('bun', [script, 'ana-2'], { timeout: 90_000 })
    const made = JSON.parse(stdout.trim().split('\n').at(-1))
    const { counting, failing } = made
    orders = made.orders
    await clickKey('crew-member-about')
    await clickKey('crew-about-tab-routines')
    const count = { key: `crew-routine-line-${counting}`, contains: 'Not yet today' }
    await poll("the event routine's count", count, 20_000)
    // The host looks at a new routine's app within half a minute.
    const why = "Couldn't read what's new in Fake shop"
    await poll(
      'why the check failed',
      { key: `crew-routine-failing-${failing}-why`, text: why },
      90_000
    )
    const rows = await snapSettled('routine-events')
    await clickKey(`crew-routine-${failing}`)
    await poll(
      'the reason in its panel',
      { key: 'crew-routine-panel-failing-why', text: why },
      10_000
    )
    const panel = await snapSettled('routine-event-panel')
    await clickKey('crew-routine-panel-failing-fix')
    await poll('the routine to edit', { key: 'crew-routine-dialog' }, 10_000)
    // The dialog opens over a closing panel; half a second catches it mid-fade here.
    await sleep(1_500)
    const edit = await snapSettled('routine-event-edit')
    await keyPress('Escape')
    await pollGone('the routine dialog', { key: 'crew-routine-dialog' }, 10_000)
    await keyPress('Escape')
    await pollGone('the routine panel', { key: 'crew-routine-panel-dialog' }, 10_000)
    return `${rows}, ${panel}, ${edit}`
  })

  await step('make a routine that starts when the fake shop has a new order', async () => {
    if (!orders) return skipped(NO_ROUTINES)
    // The unfolded dialog is taller than the drive's window.
    await resizeWindow(1280, 1190)
    await clickKey('crew-routine-new')
    await poll('the routine dialog', { key: 'crew-routine-dialog' }, 10_000)
    await sleep(500)
    await typeInto('crew-routine-message', 'Tell me about the new order')
    await clickKey('crew-routine-start/1')
    await openMenu('crew-source-app-pick', 'crew-source-app-menu')
    await clickKey('crew-source-app-item0')
    await openMenu('crew-source-tool-pick', 'crew-source-tool-menu')
    const tools = { keyPrefix: 'crew-source-tool-item', text: 'Search orders' }
    const tool = await poll('the search in the menu', tools, 10_000)
    await sleep(500)
    await clickKey(tool.key)
    await openMenu('crew-source-detail-status', 'crew-source-choice-menu')
    await clickKey('crew-source-choice-item0')
    const details = await snapSettled('routine-app-details')
    await clickKey('crew-source-look')
    const found = { key: 'crew-source-found', contains: '1 there now.' }
    await poll('what the app has now', found, 60_000)
    await poll('the order in it', { contains: 'Two bags of Gayo' }, 5_000)
    const looked = await snapSettled('routine-app-found')
    // The shortest wait, so the drive sees a check after the first one.
    await openMenu('crew-routine-every-pick', 'crew-routine-check-every-menu')
    await clickKey('crew-routine-check-every-item0')
    const before = looks()
    await clickKey('crew-routine-save')
    await pollGone('the routine dialog', { key: 'crew-routine-dialog' }, 60_000)
    // Every routine here watches the same shop, so only the name tells the new one.
    const made = { keyPrefix: 'crew-routine-switch-', text: 'Tell me about the new order' }
    const row = await poll('the new routine by its name', made, 15_000)
    orderRoutine = row.key.slice('crew-routine-switch-'.length)
    const words = 'New in Fake shop, checked every 5 minutes'
    const line = { key: `crew-routine-line-${orderRoutine}`, contains: words }
    await poll('the new routine in plain words', line, 15_000)
    const added = await snapSettled('routine-app-added')
    // An edit has what is stored, and asks the app nothing.
    await clickKey(`crew-routine-more-${orderRoutine}`)
    await clickElement(await poll('Edit', { text: 'Edit', role: 'menuitem' }, 10_000))
    await poll('the routine to edit', { key: 'crew-routine-dialog' }, 10_000)
    await sleep(500)
    await clickKey('crew-routine-when')
    const status = { key: 'crew-source-detail-status', contains: 'open' }
    await poll('the stored choice', status, 40_000)
    const edit = await snapSettled('routine-app-edit')
    await clickKey('crew-routine-cancel')
    await pollGone('the routine dialog', { key: 'crew-routine-dialog' }, 10_000)
    // The host notes what is there first; only an order after that is new.
    const deadline = Date.now() + 90_000
    while (looks() <= before) {
      if (Date.now() >= deadline) throw new Error('the host never looked at the orders')
      await sleep(1_000)
    }
    await sleep(2_000)
    // The order it noted must not start a run, or the last step could pass on the wrong one.
    const none = { key: `crew-routine-line-${orderRoutine}`, contains: 'Not yet today' }
    await poll('no run for the order that was there', none, 10_000)
    const next = { id: 'o2', title: 'One bag of Toraja', status: 'open' }
    appendFileSync(orders, `${JSON.stringify({ ...next, created_at: new Date().toISOString() })}\n`)
    await clickKey('crew-about-back')
    await waitForComposerReady()
    return `${details}, ${looked}, ${added}, ${edit}`
  })

  await step('let Ana look around, with a list of the fake shop to look at', async () => {
    await clickKey('crew-member-about')
    await clickKey('crew-about-tab-initiative')
    const shows = [{ key: 'crew-initiative-levels' }, { key: 'crew-initiative-unsupported' }]
    await pollAny('the Initiative tab', shows, 20_000)
    if (!(await countElements({ key: 'crew-initiative-levels' }))) {
      await clickKey('crew-about-back')
      return skipped('this host has no crew initiative yet')
    }
    if (!orders) {
      await clickKey('crew-about-back')
      return skipped('Ana has no app to look at')
    }
    const quiet = await snapSettled('initiative-quiet')
    // The first thing to look at is picked before she starts.
    await clickKey('crew-initiative-level-suggest')
    await poll('the look to add', { key: 'crew-look-form' }, 10_000)
    await sleep(500)
    await openMenu('crew-source-app-pick', 'crew-source-app-menu')
    await clickKey('crew-source-app-item0')
    await openMenu('crew-source-tool-pick', 'crew-source-tool-menu')
    const tools = { keyPrefix: 'crew-source-tool-item', text: 'List messages' }
    const tool = await poll('the messages in the menu', tools, 10_000)
    await sleep(500)
    await clickKey(tool.key)
    await clickKey('crew-source-look')
    await poll('what the app has now', { key: 'crew-source-found' }, 60_000)
    const look = await snapSettled('initiative-look')
    await clickKey('crew-look-save')
    await pollGone('the look dialog', { key: 'crew-look-form' }, 60_000)
    const line = { keyPrefix: 'crew-look-line-', contains: 'List messages' }
    await poll('what Ana looks at', line, 15_000)
    const suggest = await snapSettled('initiative-suggest')
    await clickKey('crew-about-back')
    await clickKey('crew-settings')
    await clickKey('crew-settings-nav-initiative')
    // The host only lets agents look whose tools it can take away, and the fake one is not one.
    await poll('her row in Settings', { contains: "Can't look around with this AI" }, 15_000)
    const settings = await snapSettled('settings-initiative')
    await clickKey('crew-settings-back')
    await poll('Ana in the rail again', { key: 'crew-member-ana-2' }, 10_000)
    await waitForComposerReady()
    return `${quiet}, ${look}, ${suggest}, ${settings}`
  })

  await step("start one of the crew's ideas on Today and put another away", async () => {
    const script = join(import.meta.dirname, 'ideas.ts')
    const ready = join(out, 'server', 'fixture-ready')
    const { stdout } = await execFileAsync('bun', [script, 'ana-2', ready], { timeout: 90_000 })
    const ideas = JSON.parse(stdout.trim().split('\n').at(-1))
    if (!ideas.supported) return skipped('this host has no crew initiative yet')
    const turns = await countElements(TURN_END)
    await clickKey('crew-nav-Today')
    await poll('the idea', { key: `crew-idea-start-${ideas.start}` }, 20_000)
    const shown = await snapSettled('ideas')
    await clickKey(`crew-idea-dismiss-${ideas.away}`)
    await clickKey(`crew-idea-undo-${ideas.away}`)
    await poll('the idea brought back', { key: `crew-idea-start-${ideas.away}` }, 10_000)
    await clickKey(`crew-idea-start-${ideas.start}`)
    await poll('that Ana is on it', { key: `crew-idea-open-${ideas.start}` }, 60_000)
    const taken = await snapSettled('idea-started')
    await clickKey(`crew-idea-open-${ideas.start}`)
    await poll('the idea in the chat', { keyPrefix: 'crew-idea-marker-turn:idea-' }, 20_000)
    const deadline = Date.now() + 90_000
    while ((await countElements(TURN_END)) <= turns) {
      if (Date.now() >= deadline) throw new Error("no reply to Ana's idea")
      await sleep(250)
    }
    await waitForComposerReady()
    return `${shown}, ${taken}, ${await snapSettled('idea-chat')}`
  })

  await step(
    'resize to a 390×844 phone window, visit its pages and show the Crew page',
    async () => {
      await resizeWindow(390, 844)
      // A teammate's chat has its own header and no tab bar. Its arrow leads to where it was opened.
      await poll('the phone member chat', { key: 'crew-member-back' }, 15_000)
      await clickKey('crew-member-back')
      await poll('the phone tab bar', { key: 'crew-phone-tab-Crew' }, 10_000)
      await clickKey('crew-phone-tab-Today')
      await poll('Today', { key: 'crew-today' }, 10_000)
      const today = await snapSettled('phone-today')
      await clickKey('crew-phone-tab-Schedule')
      await poll('the phone Schedule page', { key: 'crew-schedule-scroll' }, 10_000)
      const week = await snapSettled('phone-schedule')
      // Activity has no tab: it is in the menu of the Crew page, and its arrow goes back there.
      await clickKey('crew-phone-tab-Crew')
      await clickKey('crew-people-more')
      await poll('the menu of the Crew page', { key: 'crew-people-menu-item0' }, 10_000)
      await clickKey('crew-people-menu-item0')
      await poll('the phone Activity page', { key: 'crew-activity-scroll' }, 10_000)
      await pollGone('the phone tab bar', { key: 'crew-phone-tab-Crew' }, 10_000)
      const feed = await snapSettled('phone-activity')
      await clickKey('crew-phone-back')
      await poll('the rehired teammate on the Crew page', { key: 'crew-member-ana-2' }, 10_000)
      return `${today}, ${week}, ${feed}, ${await snapSettled('phone-member-list')}`
    }
  )

  await step('open the group at phone width', async () => {
    await clickKey('crew-rail-group-shop-team')
    await poll('the phone group header', { key: 'crew-group-back' }, 10_000)
    await poll('the conversation', { keyPrefix: 'crew-group-turn-' }, 15_000)
    const shot = await snapSettled('phone-group')
    // The next step starts from the Crew page, where the arrow leads.
    await clickKey('crew-group-back')
    await poll('the Crew page again', { key: 'crew-member-ana-2' }, 10_000)
    return shot
  })

  await step('open the member chat at phone width', async () => {
    await clickKey('crew-member-ana-2')
    await poll('the phone member chat', { key: 'crew-member-back' }, 10_000)
    await waitForComposerReady()
    return await snapSettled('phone-member-chat')
  })

  await step('open Settings → Approvals at phone width', async () => {
    await clickKey('crew-member-back')
    await poll('the menu button of the Crew page', { key: 'crew-people-more' }, 10_000)
    await clickKey('crew-people-more')
    await poll('the menu of the Crew page', { key: 'crew-people-menu-item1' }, 10_000)
    await clickKey('crew-people-menu-item1')
    await poll('the Settings list', { key: 'crew-settings-nav-approvals' }, 10_000)
    await clickKey('crew-settings-nav-approvals')
    await poll('the Approvals page', { key: 'crew-approvals-page' }, 10_000)
    await poll('the always-asks list', { key: 'crew-always-payments' }, 15_000)
    const line = await poll(
      'the empty rules line',
      { contains: 'Nobody is set to act without asking' },
      10_000
    )
    const card = await poll('the rules card', { key: 'crew-rules-card' }, 10_000)
    const over = line.rect[0] + line.rect[2] - (card.rect[0] + card.rect[2])
    if (over > 0 || line.rect[3] < 40)
      throw new Error(`the empty rules line is cut: ${JSON.stringify([line.rect, card.rect])}`)
    return await snapSettled('phone-settings-approvals')
  })

  await step(
    'open Settings → Apps at phone width, then on a desktop window, and search',
    async () => {
      await clickKey('crew-phone-back')
      await poll('the Settings list', { key: 'crew-settings-nav-apps' }, 10_000)
      await clickKey('crew-settings-nav-apps')
      await poll('the Apps page', { key: 'crew-apps-page' }, 10_000)
      const lists = [{ key: 'crew-apps-empty' }, { key: 'crew-apps-grid' }]
      await pollAny('the installed apps', lists, 15_000)
      const phone = await snapSettled('phone-settings-apps')
      // The virtual screen is 1300 wide.
      await resizeWindow(1280, 900)
      await poll('the Settings rail', { key: 'crew-settings-nav-apps' }, 10_000)
      await pollGone("the phone's arrow", { key: 'crew-phone-back' }, 10_000)
      await pollAny('the installed apps on a desktop window', lists, 15_000)
      const desktop = await snapSettled('settings-apps')
      // The catalog is what this host holds: a sample, a synced one, or none yet.
      await clickKey('crew-apps-tab/1')
      const none = { key: 'crew-apps-no-catalog' }
      await pollAny('the app catalog', [{ keyPrefix: 'crew-apps-results-' }, none], 20_000)
      const all = await snapStill('settings-apps-all')
      await typeInto('crew-apps-search-input', 'notion')
      // Both name the search they answer, so the list from before it cannot pass.
      const answers = [
        { key: 'crew-apps-results-notion' },
        { contains: 'Nothing called "notion" yet' },
        none
      ]
      await pollAny('the search results', answers, 15_000)
      const found = await snapSettled('settings-apps-search')
      await clickKey('crew-settings-back')
      await pollGone('the Apps page', { key: 'crew-apps-page' }, 10_000)
      return `${phone}, ${desktop}, ${all}, ${found}`
    }
  )

  await step(
    'say yes five times, let Ana do it on her own, and see the sixth counted',
    async () => {
      await resizeWindow(1280, 1050)
      await clickKey('crew-nav-Today')
      await poll('Today', { key: 'crew-today-date' }, 15_000)
      const read = '[ASK:permission-read] [DURATION:12] look at your job'
      const ask = async () => {
        await clickKey('crew-member-ana-2')
        const base = await waitForComposerReady()
        // While a turn runs the same button stops it or puts the message in a queue.
        await poll(
          'the end of her last turn',
          { key: `${base}-send`, text: 'Send message' },
          60_000
        )
        await sendComposer(base, read)
      }
      for (let yes = 1; yes <= 5; yes += 1) {
        await ask()
        const send = await poll(`request ${yes}`, { keyPrefix: 'crew-approval-send-' }, 60_000)
        const id = send.key.slice('crew-approval-send-'.length)
        // The card slides in with the turn; a press while it moves lands beside it.
        await sleep(1_000)
        await clickKey(send.key)
        await poll(`answer ${yes}`, { key: `crew-approval-result-${id}` }, 15_000)
      }
      await clickKey('crew-nav-Today')
      const yes = await poll('the offer', { keyPrefix: 'crew-offer-yes-' }, 30_000)
      const offer = yes.key.slice('crew-offer-yes-'.length)
      const covers = {
        key: `crew-offer-covers-${offer}`,
        contains: "every file in the folder of Ana's"
      }
      await poll('what a yes covers', covers, 5_000)
      // The line for the fifth answer leaves a moment later and the offer slides up. A press on a
      // row that just moved is taken for one meant for another row.
      await pollGone('the line for the last answer', { key: 'crew-waiting' }, 30_000)
      await sleep(1_000)
      const offered = await snapSettled('offer')
      await clickKey(yes.key)
      const done = { key: `crew-offer-said-${offer}`, contains: 'You can stop this in About Ana' }
      await poll('that she may', done, 15_000)
      const taken = await snapSettled('offer-taken')
      await ask()
      await clickKey('crew-nav-Today')
      const alone = { keyPrefix: 'crew-done-', contains: 'Reading files, once' }
      await poll('the sixth, done alone', alone, 60_000)
      if (await countElements({ key: 'crew-waiting' })) throw new Error('the sixth one asked')
      const row = await snapSettled('done-alone')
      const more = await poll('its menu button', { keyPrefix: 'crew-done-more-' }, 5_000)
      await openMenu(more.key, 'crew-done-menu-menu')
      const menu = await snapSettled('done-alone-menu')
      await clickElement(await poll('the way to stop', { text: 'Ask me again' }, 5_000))
      await pollGone('the menu', { key: 'crew-done-menu-menu' }, 10_000)
      await sleep(1_000)
      await openMenu(more.key, 'crew-done-menu-menu')
      await poll('that she asks again', { contains: 'Ana asks again' }, 15_000)
      await keyPress('Escape')
      await pollGone('the menu', { key: 'crew-done-menu-menu' }, 10_000)
      await clickKey('crew-member-ana-2')
      await clickKey('crew-member-about')
      await clickKey('crew-about-tab-initiative')
      await poll('her own rules', { key: 'crew-own' }, 15_000)
      await poll('the rule', { keyPrefix: 'crew-rule-' }, 15_000)
      const own = await snapSettled('initiative-own')
      await clickKey('crew-about-back')
      await waitForComposerReady()
      return `${offered}, ${taken}, ${row}, ${menu}, ${own}`
    }
  )

  // The step before leaves Crew on a desktop window that is too short for the whole hire form.
  await step('switch to Code and open the Crew section menu', async () => {
    await resizeWindow(1200, 1050)
    await poll('the Crew rail', { key: 'crew-member-ana-2' }, 15_000)
    await keyPress('1', ['ctrl', 'shift'])
    await poll('the Crew section in Code', { key: 'code-crew-section' }, 15_000)
    const code = await snapSettled('code-crew-rail')
    await clickKey('code-crew-add')
    await poll('Hire someone in the menu', { key: 'code-crew-add-menu-item0' }, 10_000)
    return `${code}, ${await snapSettled('code-crew-menu')}`
  })

  await step('hire Budi from a job in a tab of Code', async () => {
    await clickKey('code-crew-add-menu-item0')
    await poll('the hire form', { key: 'crew-hire-dialog' }, 10_000)
    await openMenu('crew-start', 'crew-start-menu-menu')
    // Blank comes first, then the jobs.
    await clickKey('crew-start-menu-item1')
    await poll('the picked job', { key: 'crew-start', contains: 'Writer' }, 10_000)
    await typeInto('crew-hire-name', 'Budi')
    await poll('the Before acting switch', { key: 'crew-hire-ask-first' }, 10_000)
    await poll('the Can ask button', { key: 'crew-hire-can-ask' }, 10_000)
    const form = await snapSettled('code-hire-job')
    await clickKey('crew-hire-save')
    await poll("Budi's card over the chat", { key: 'code-crew-card-budi' }, 30_000)
    await firstTurn('Budi')
    await pollInside(
      'his name over the answer',
      { text: 'Budi' },
      { keyPrefix: 'speaker-' },
      10_000
    )
    const tabs = await codeTabs()
    if (tabs.length !== 1) throw new Error(`the hire opened ${tabs.length} tabs: ${tabs}`)
    return `${form}, ${await snapSettled('code-first-chat')}`
  })

  await step('open the Crew page as a tab and close it', async () => {
    const before = await codeTabs()
    await clickKey('code-crew-home')
    await poll("Budi's row", { key: 'code-crew-row-budi' }, 10_000)
    await poll('Shop team on the page', { key: 'code-crew-group-shop-team' }, 10_000)
    const shot = await snapSettled('code-crew-home')
    const open = await codeTabs()
    if (open.at(-1) !== 'tab-crew-home') throw new Error(`the tabs are ${open}`)
    await clickKey('tab-close-crew-home')
    await pollGone('the Crew page', { key: 'code-crew-home-page' }, 10_000)
    await poll("Budi's card again", { key: 'code-crew-card-budi' }, 10_000)
    const after = await codeTabs()
    if (String(after) !== String(before)) throw new Error(`tabs were ${before}, now ${after}`)
    return shot
  })

  await step('open Shop team from Code and write there without leaving Code', async () => {
    const tab = 'tab-crew-group-shop-team'
    const inCode = async (when) => {
      if (!(await countElements({ key: 'code-crew-section' }))) throw new Error(`${when} left Code`)
    }
    await clickKey('crew-rail-group-shop-team')
    await poll('the tab of the group', { key: tab, contains: 'Shop team' }, 15_000)
    await inCode('opening the group')
    await poll('the conversation', GROUP_TURN, 15_000)
    const before = await countElements(GROUP_TURN)
    await writeInGroup('bo', 'hello from Code', 'crew-group-field-shop-team')
    await poll('the message in the conversation', { contains: 'hello from Code' }, 30_000)
    for (const end = Date.now() + 60_000; (await countElements(GROUP_TURN)) <= before; ) {
      if (Date.now() > end) throw new Error('nobody took the message')
      await sleep(250)
    }
    await groupAtRest()
    await inCode('writing in the group')
    const chat = await snapSettled('code-group')
    // The same row again shows the same tab.
    await clickKey('crew-rail-group-shop-team')
    const tabs = await codeTabs()
    if (tabs.length !== 2 || tabs[1] !== tab) throw new Error(`the tabs are ${tabs}`)
    return chat
  })

  await step('hire Citra from a sub-agent profile', async () => {
    await clickKey('code-crew-add')
    await clickKey('code-crew-add-menu-item2')
    await poll('the host profile', { key: 'crew-profile-reviewer' }, 15_000)
    await clickKey('crew-profile-reviewer')
    await poll('the mode that was not copied', { contains: 'the auto mode' }, 10_000)
    await typeInto('crew-hire-name', 'Citra')
    const form = await snapSettled('code-hire-profile')
    await clickKey('crew-hire-save')
    await poll("Citra's card over the chat", { key: 'code-crew-card-citra' }, 30_000)
    await firstTurn('Citra')
    return `${form}, ${await snapSettled('code-profile-first-chat')}`
  })

  await step('restart the app and find the same tabs', async () => {
    const before = await codeTabs()
    if (before.length !== 3)
      throw new Error(`two hires and a group left ${before.length} tabs: ${before}`)
    await restartApp()
    await resizeWindow(1200, 1050)
    await poll('the last tab after the restart', { key: before.at(-1) }, 60_000)
    await poll("Citra's card after the restart", { key: 'code-crew-card-citra' }, 60_000)
    const after = await codeTabs()
    if (String(after) !== String(before)) throw new Error(`tabs were ${before}, now ${after}`)
    return await snapSettled('code-restarted')
  })

  // Last, so the rest of the drive fills the five minutes between two checks.
  await step('see the run the new order started', async () => {
    if (!orderRoutine) return skipped(NO_ROUTINES)
    await keyPress('2', ['ctrl', 'shift'])
    await clickKey('crew-member-ana-2')
    await clickKey('crew-member-about')
    await clickKey('crew-about-tab-routines')
    const once = { key: `crew-routine-line-${orderRoutine}`, contains: 'once today' }
    await poll('the order in the count', once, 7 * 60_000)
    await clickKey(`crew-routine-${orderRoutine}`)
    await poll('the routine panel', { key: 'crew-routine-panel-dialog' }, 10_000)
    const ran = { keyPrefix: 'crew-routine-panel-word-', text: 'Done' }
    await poll('the finished run', ran, 90_000)
    await poll('how many items it was about', { contains: '1 new item' }, 10_000)
    const panel = await snapSettled('routine-app-ran')
    await keyPress('Escape')
    await pollGone('the routine panel', { key: 'crew-routine-panel-dialog' }, 10_000)
    // Detailed shows what came in: the new order, and not the one it noted at first.
    await clickKey('crew-about-back')
    await clickKey('crew-mode/1')
    const given = { keyPrefix: 'crew-routine-came-' }
    await clickKey(
      (await pollStill('what came in', { ...given, contains: 'With 1 new item' }, 20_000)).key
    )
    await poll('the new order in her chat', { ...given, contains: 'One bag of Toraja' }, 20_000)
    if (await countElements({ ...given, contains: 'Two bags of Gayo' }))
      throw new Error('the order that was there first started a run')
    const chat = await snapSettled('routine-app-ran-chat')
    await clickKey('crew-mode/0')
    return `${panel}, ${chat}`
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
  restarted?.kill()
}
if (failure) {
  console.error(failure.stack ?? failure.message)
  process.exit(1)
}
console.log(`Rune Crew live E2E passed; artifacts in ${out}`)
