/**
 * What every Crew journey is driven with: the talk with Rune's automation socket, waits for what is
 * on screen, presses, pictures, steps and the summary. Each journey is a process of its own with one
 * app, so what it writes and which app it drives is kept here once.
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
import { basename, join } from 'node:path'
import { promisify } from 'node:util'
import { connect, session } from '../../../scripts/rune/drive.mjs'

const execFileAsync = promisify(execFile)

let sock = ''
let out = ''
/** What the names of the files of a journey begin with. */
let prefix = ''
let title = ''
const steps = []
let sequence = 0

export const sleep = (ms) => new Promise((done) => setTimeout(done, ms))
export const log = (line) => appendFileSync(join(out, `${prefix}drive.log`), `${line}\n`)

let driver
/** The app the drive started itself, once it restarted the runner's. */
let restarted = null
export async function cmd(command, { logResult = true } = {}) {
  const reply = await driver.send(command)
  if (logResult && command.cmd !== 'tree')
    log(`${JSON.stringify(command)} -> ${JSON.stringify(reply)}`)
  if (!reply.ok) throw new Error(`${command.cmd} failed: ${reply.error ?? JSON.stringify(reply)}`)
  return reply
}

export async function tree() {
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
// strips format characters and compares what a person reads. A space that keeps
// a number beside its unit is a space too.
export const visible = (value) => (value ?? '').replace(/\p{Cf}/gu, '').replaceAll('\u{a0}', ' ')

export function findElement(elements, match) {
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

export async function appears(match, timeoutMs) {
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

export async function poll(description, match, timeoutMs = 15_000) {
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
export async function pollInside(description, match, outer, timeoutMs) {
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

/** What can be read of `elements`, in the order of the screen and not longer than an error can be. */
function readable(elements) {
  const words = elements.map((el) => visible(el.text).trim()).filter(Boolean)
  const all = words.join(' | ')
  return all.length > 900 ? `${all.slice(0, 900)}…` : all || 'nothing'
}

/**
 * Waits until what `outer` finds has something that one of `matches` finds, and answers that. An
 * error says what stood there instead. Unlike `pollInside` it goes by what belongs to `outer`, so
 * also by what is scrolled out of view.
 */
export async function pollWithin(description, outer, matches, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs
  for (;;) {
    const elements = await tree()
    const around = findElement(elements, outer)
    const inside = around ? elements.filter((el) => el.path.startsWith(`${around.path}/`)) : []
    for (const match of [matches].flat()) {
      const found = findElement(inside, match)
      if (found) return found
    }
    if (Date.now() >= deadline) {
      const where = around ? 'there stands' : 'its place is not on screen, but'
      throw new Error(
        `timed out waiting for ${description}; ${where}: ${readable(around ? inside : elements)}`
      )
    }
    await sleep(150)
  }
}

export async function pollAny(description, matches, timeoutMs = 15_000) {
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

export async function pollGone(description, match, timeoutMs = 15_000) {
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
export async function clickKey(key) {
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

export async function keyPress(key, mods = []) {
  await cmd({ cmd: 'key', name: key, mods })
}

export async function type(text) {
  await cmd({ cmd: 'type', text })
}

export async function snap(name) {
  const file = `${prefix}${String(++sequence).padStart(2, '0')}-${name}.png`
  await cmd({ cmd: 'snap', path: join(out, file) })
  return file
}

export async function snapSettled(name) {
  await sleep(500)
  return snap(name)
}

/** For a page that fades in: shoots until two in a row are the same, so a slow runner gets it whole. */
export async function snapStill(name) {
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

export async function xdotool(args) {
  try {
    return (await execFileAsync('xdotool', args)).stdout.trim()
  } catch {
    return ''
  }
}

export async function resizeWindow(width, height) {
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
      join(out, `failure-${prefix}tree.json`),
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
    writeFileSync(join(out, `failure-${prefix}elements.txt`), `${lines.join('\n')}\n`)
    log(`failure tree captured: ${elements.length} elements`)
  } catch (error) {
    log(`failure tree capture failed: ${error.message}`)
  }
}

// A step whose part of the host does not exist yet returns `skipped(why)`: the summary marks
// it, so a skip never reads as a pass.
export const skipped = (why) => ({ skip: why })

export async function step(name, fn) {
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

let reds = []

/** A step whose note also has what its checks said of what is not so. */
export const proves = (name, run) =>
  step(name, async () => {
    reds = []
    const note = await run()
    return [note, ...reds.map((red) => `red for ${red}`)].join('; ')
  })

/** Fails when `check` is content with `what`, which is not so, or fails for another reason than `why`. */
export async function goesRed(what, why, check) {
  try {
    await check()
  } catch (error) {
    if (!why.test(error.message)) throw error
    reds.push(`${what} (“${error.message.slice(0, 160)}”)`)
    return
  }
  throw new Error(`the check says yes to ${what}`)
}

const failedParts = []

/** Runs a part of a journey in a window of `size`. What goes wrong in it ends the part alone. */
export async function part(name, size, run) {
  try {
    await run()
  } catch (error) {
    failedParts.push(`${name}: ${error.message}`)
    log(`PART FAIL ${name}`)
    for (let n = 0; n < 3; n += 1) await keyPress('Escape').catch(() => {})
    await resizeWindow(...size).catch(() => {})
  }
}

/** Fails at the end of a journey when one of its parts did. */
export function noPartFailed() {
  if (failedParts.length > 0)
    throw new Error(`${failedParts.length} part(s) failed. ${failedParts.join('; ')}`)
}

/**
 * The prompts with `words` in them that teammates got, the oldest first, from ASKED_LOG of
 * tests/e2e/fake-longrun-agent.ts. `hears`: it was theirs to answer or to pass.
 */
export function asked(words) {
  const path = process.env.E2E_ASKED_LOG
  if (!existsSync(path)) return []
  const prompts = readFileSync(path, 'utf8').trim().split('\n').filter(Boolean)
  const those = prompts.map((line) => JSON.parse(line)).filter(({ text }) => text.includes(words))
  return those.map(({ home, ...prompt }) => ({ who: basename(home), ...prompt }))
}

/** Fails unless exactly `people` got a prompt with `words`, in any order, each as often as named. */
export function onlyAsked(words, people) {
  const got = asked(words).map(({ who }) => who)
  if (String(got.sort()) !== String([...people].sort()))
    throw new Error(`“${words}” went to ${got.join(', ') || 'nobody'}, not to ${people.join(', ')}`)
}

export async function openHire() {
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
export async function typeInto(key, value) {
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

export async function clickElement(el) {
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
export async function openMenu(key, menu) {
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

export async function fillHireForm(name = 'Ana', runsOn = 'Fake Longrun', job = 'Writer') {
  await typeInto('crew-hire-name', name)
  // One press on a job card writes the job, what they will do and the face.
  await clickKey(`crew-job-${job}`)
  // The installed agents are the fixture's fakes.
  await pickAi('crew-runs-on', runsOn)
}

/** Opens the picker of AIs at `row` and takes `ai` with its usual model. */
export async function pickAi(row, ai) {
  await clickKey(row)
  await clickElement(await poll(`${ai} in the picker`, { role: 'tab', contains: ai }, 10_000))
  await clickElement(await poll('its usual model', { keySuffix: '-usual' }, 10_000))
  await keyPress('Escape')
  await pollGone('the picker', { keySuffix: '-usual' }, 10_000)
}

export async function composerFieldKey() {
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

export async function waitForComposerReady() {
  const key = await composerFieldKey()
  return key.replace(/-field$/, '')
}

export const TURN_END = { contains: '[DONE after' }

export const countElements = async (match) =>
  (await tree()).filter((el) => findElement([el], match)).length

/** Waits until at least `atLeast` elements match. */
export async function pollCount(description, match, atLeast, timeoutMs) {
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
export async function pollStill(description, match, timeoutMs) {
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

/** That `name` leads the group in the form for a new one. */
export const leads = (name) => ({ key: 'crew-group-new-lead-pick', text: `Lead: ${name}` })

export const GROUP_TURN = { keyPrefix: 'crew-group-turn-' }

/** Writes to one member of the group that is open: `@` picks them, then come the words. */
export async function writeInGroup(member, words, field = 'crew-group-field') {
  await typeInto(field, '@')
  await clickKey(`crew-group-mention-member-${member}`)
  await pollGone('the @ menu', { key: 'crew-group-mention-menu' }, 10_000)
  await poll('the field with focus again', { key: field, focused: true }, 10_000)
  await type(words)
  await clickKey('crew-group-send')
}

/** Puts a picture on the clipboard. xclip stays behind to hand it out, so only its start counts. */
export function copyPicture(path) {
  const args = ['-selection', 'clipboard', '-t', 'image/png', '-i', path]
  const xclip = spawn('xclip', args, { stdio: 'ignore' })
  return new Promise((done, fail) => {
    xclip.once('error', fail)
    xclip.once('exit', (code) =>
      code === 0 ? done() : fail(new Error(`xclip ended with ${code}`))
    )
  })
}

export const groupAtRest = () => pollGone('the Stop button', { key: 'crew-group-stop-all' }, 60_000)

/** Fails when the chat on screen has a line for a group, or one of `words`. */
export async function nothingOfTheGroup(words) {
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
export async function firstTurn(who) {
  await waitForComposerReady()
  await poll(`${who}'s hired marker`, { keyPrefix: 'crew-hired-marker-' }, 30_000)
  await poll(`the end of ${who}'s first turn`, TURN_END, 90_000)
  // The reply fades in after it lands in the tree; the shot waits it out.
  await sleep(1_500)
  const markers = await countElements({ keyPrefix: 'crew-hired-marker-' })
  if (markers !== 1) throw new Error(`${who} was greeted ${markers} times`)
}

export async function sendComposer(base, text) {
  await typeInto(`${base}-field`, text)
  await clickKey(`${base}-send`)
}

/** The keys of Code's tabs, in order. */
export async function codeTabs() {
  return (await tree()).map((el) => el.key ?? '').filter((key) => /^tab-(chat|crew)-/.test(key))
}

export const alive = (pid) => {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

/** Ends the app and starts it again on the same data dir and server. */
export async function restartApp() {
  const old = Number(process.env.E2E_APP_PID)
  driver.close()
  process.kill(old, 'SIGTERM')
  const deadline = Date.now() + 15_000
  while (alive(old)) {
    if (Date.now() >= deadline) throw new Error(`the app (pid ${old}) did not exit`)
    await sleep(100)
  }
  rmSync(sock, { force: true })
  const appLog = openSync(join(out, `${prefix}app-stdout-restarted.log`), 'a')
  restarted = spawn(process.env.E2E_APP_BIN, [], { stdio: ['ignore', appLog, appLog] })
  process.env.E2E_APP_PID = String(restarted.pid)
  driver = session(await connect(sock, { timeoutMs: 60_000 }))
  await poll('the first painted window after the restart', {}, 60_000)
}

/** Takes the server of the fixture off or starts it again, and waits until that is done. */
export async function server(is) {
  const state = join(process.env.E2E_SERVER_DIR, 'server-is')
  process.kill(Number(process.env.E2E_FIXTURE_PID), 'SIGUSR2')
  const deadline = Date.now() + 90_000
  while (!existsSync(state) || readFileSync(state, 'utf8') !== is) {
    if (Date.now() >= deadline) throw new Error(`the server is not ${is} after 90 s`)
    await sleep(200)
  }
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
    join(out, `${prefix}summary.md`),
    `# ${title}\n\n` +
      `Result: **${finalError ? 'FAIL' : 'PASS'}**${skips ? `, ${skips} step(s) skipped` : ''}\n\n` +
      `| | Step | Time | Evidence |\n|---|---|---:|---|\n${rows}\n` +
      `${finalError ? `\nFailure: \`${String(finalError.message ?? finalError).replaceAll('`', "'")}\`\n` : ''}\n` +
      `Screenshots are beside this file; the raw driver exchange is in \`${prefix}drive.log\`.\n`
  )
}

/**
 * Runs `journey` against the app behind `at.sock`, writes the summary whatever comes of it, and ends
 * the process.
 */
export async function drive(at, journey) {
  ;({ sock, out, prefix = '', title } = at)
  mkdirSync(out, { recursive: true })
  let failure = null
  try {
    driver = session(await connect(sock, { timeoutMs: 60_000 }))
    await poll('the first painted window', {}, 30_000)
    await journey()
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
  console.log(`${title} passed; artifacts in ${out}`)
}
