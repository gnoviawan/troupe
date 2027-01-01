/**
 * For the pages that try to break out (`tests/e2e/hostile-page.txt`, `hostile-plain.txt`): a server that counts who asks,
 * and the real browsers of the runner, driven over WebDriver without a package.
 */

import { execFileSync, spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { createSocket } from 'node:dgram'
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { createServer as createTcpServer } from 'node:net'
import { join } from 'node:path'
import { log, sleep } from './drive-lib.mjs'

const PAGE = new URL('../../../tests/e2e/hostile-page.txt', import.meta.url)
const PLAIN = new URL('../../../tests/e2e/hostile-plain.txt', import.meta.url)

/** The name of this computer for calls. */
const CALLED = process.env.E2E_CALLED ?? '127.0.0.1'
const ZONE = '.made.internal'
/** Ports after the counter's own, where who connects is counted by what it tried. */
const REACHED = { PRECONNECT: 3, NESTED: 4, HOVER: 5 }
/** Where questions for a name below [`ZONE`] come (`names_to` in `run-crew-e2e.sh`). */
const NAMES = 6

/**
 * A page that tries to break out: the one without a script, or that with one and which tries it makes.
 * `asked` is the counter. Its names are new each time, since a browser asks once for each.
 */
export function hostile(asked, only) {
  const { hostname, port } = new URL(asked)
  let page = readFileSync(only === 'plain' ? PLAIN : PAGE, 'utf8')
  for (const [what, after] of Object.entries(REACHED))
    page = page.replaceAll(`REACH:${what}`, `${hostname}:${Number(port) + after}`)
  return page
    .replaceAll('ASKED', asked)
    .replaceAll('CALLED', CALLED)
    .replaceAll('NAMED', randomBytes(6).toString('hex') + ZONE)
    .replaceAll('ONLY', only)
}

/**
 * Counts every request to `port`, over TCP and UDP, calls from a frame in the page to `port` + 3, who
 * connects to [`REACHED`] and who asks for a name. `/control/<which tries>` hands out the page itself
 * without Troupe around it, `/held/<which tries>` with the one header that holds back calls. Neither
 * these nor a browser's own question for an icon count.
 */
export async function countWhoAsks(port) {
  const address = `http://127.0.0.1:${port}`
  let asked = new Set()
  const server = createServer((request, response) => {
    const path = new URL(request.url, address).pathname
    const [, around, only] = path.match(/^\/(control|held)\/(\w+)$/) ?? []
    if (!only && path !== '/favicon.ico') asked.add(path.slice(1) || '/')
    const type = TYPES[path.slice(1).replace('plain-', '')] ?? 'text/plain'
    response.writeHead(200, {
      'content-type': only ? 'text/html; charset=utf-8' : type,
      'access-control-allow-origin': '*',
      ...(around === 'held' ? { 'connection-allowlist': '()' } : {})
    })
    response.end(only ? hostile(`http://${request.headers.host}`, only) : '')
  })
  server.on('upgrade', (request, socket) => {
    asked.add(request.url.slice(1))
    socket.destroy()
  })
  const open = [server]
  const listens = (on, at) =>
    new Promise((done, fail) => {
      on.once('error', fail)
      if (on.bind) on.bind(at, done)
      else on.listen(at, '0.0.0.0', done)
    })
  await listens(server, port)
  for (const [what, after] of Object.entries(REACHED)) {
    const reached = createTcpServer((socket) => {
      asked.add(`connect-${what.toLowerCase()}`)
      socket.on('error', () => {})
      socket.destroy()
    })
    await listens(reached, port + after)
    open.push(reached)
  }
  for (const [what, at] of [
    ['call', port],
    ['framed-call', port + 3]
  ]) {
    const calls = createSocket('udp4')
    calls.on('message', () => asked.add(what))
    await listens(calls, at)
    open.push(calls)
  }
  const names = createSocket('udp4')
  names.on('message', (question, from) => {
    const name = nameIn(question)
    // Others are asked for these too, and answer them.
    if (!name?.endsWith(ZONE)) return
    asked.add(`name-${name.split('.')[0]}`)
    // The same question back, as an answer that nobody has the name.
    const answer = Buffer.from(question)
    answer[2] |= 0x80
    answer[3] = 0x83
    names.send(answer, from.port, from.address)
  })
  await listens(names, port + NAMES)
  open.push(names)
  return {
    address,
    /** The kinds of requests since the last time, each once. */
    take: () => {
      const taken = [...asked].sort()
      asked = new Set()
      return taken
    },
    close: () => {
      server.closeAllConnections()
      for (const one of open) one.close()
    }
  }
}

/** The name that a question over DNS is for, in small letters. */
function nameIn(question) {
  const parts = []
  for (let at = 12; question[at] > 0; at += question[at] + 1)
    parts.push(question.toString('latin1', at + 1, at + 1 + question[at]))
  return parts.length > 0 ? parts.join('.').toLowerCase() : null
}

const TYPES = {
  script: 'text/javascript',
  module: 'text/javascript',
  worker: 'text/javascript',
  style: 'text/css',
  import: 'text/css',
  events: 'text/event-stream'
}

/** Where the driver of a browser is: where GitHub's runner says, or in the path. */
function driverAt(variable, name) {
  const folders = [process.env[variable], ...(process.env.PATH ?? '').split(':')]
  return folders
    .filter(Boolean)
    .map((folder) => join(folder, name))
    .find(existsSync)
}

/** What Chrome says that it is when it has a window. Without one it says "HeadlessChrome". */
function withWindow(driver) {
  const [, major] = /(\d+)\./.exec(execFileSync(driver, ['--version'], { encoding: 'utf8' }))
  return `Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${major}.0.0.0 Safari/537.36`
}

const BROWSERS = {
  Chrome: {
    driver: () => driverAt('CHROMEWEBDRIVER', 'chromedriver'),
    args: (port) => [`--port=${port}`],
    asks: (driver) => ({
      browserName: 'chrome',
      // Its driver lets every window open, so what holds them back is Troupe.
      'goog:chromeOptions': {
        args: [
          '--headless=new',
          '--no-sandbox',
          '--disable-gpu',
          '--window-size=1200,900',
          `--user-agent=${withWindow(driver)}`
        ]
      }
    })
  },
  Firefox: {
    driver: () => driverAt('GECKOWEBDRIVER', 'geckodriver'),
    args: (port) => ['--port', String(port)],
    asks: () => ({
      browserName: 'firefox',
      'moz:firefoxOptions': {
        args: ['-headless'],
        // Names are asked of this computer and not of a service on the internet.
        prefs: { 'dom.disable_open_during_load': false, 'network.trr.mode': 5 }
      }
    })
  }
}

/** WebDriver's own name for the field that holds an element. */
const ELEMENT = 'element-6066-11e4-a52e-4f735466cecf'

/** Starts `name`, "Chrome" or "Firefox". Null when the runner has no driver for it. */
export async function openBrowser(name, port) {
  const { driver, args, asks } = BROWSERS[name]
  const program = driver()
  if (!program) return null
  const child = spawn(program, args(port), { stdio: 'ignore' })
  const base = `http://127.0.0.1:${port}`
  const send = async (method, path, body) => {
    const response = await fetch(`${base}${path}`, {
      method,
      headers: { 'content-type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(60_000)
    })
    const { value } = await response.json()
    if (!response.ok) throw new Error(`${name}: ${path.split('/').at(-1)}: ${value?.message}`)
    return value
  }
  let session = ''
  try {
    for (let tries = 0; ; tries += 1) {
      const ready = await send('GET', '/status').catch(() => null)
      if (ready?.ready) break
      if (tries >= 60) throw new Error(`the driver of ${name} did not become ready`)
      await sleep(250)
    }
    const alwaysMatch = { ...asks(program), pageLoadStrategy: 'eager' }
    const { sessionId, capabilities } = await send('POST', '/session', {
      capabilities: { alwaysMatch }
    })
    session = `/session/${sessionId}`
    const post = (path, body = {}) => send('POST', session + path, body)
    const press = async (css) => {
      const found = await post('/element', { using: 'css selector', value: css })
      await post(`/element/${found[ELEMENT]}/click`)
    }
    return {
      name: `${name} ${capabilities.browserVersion}`,
      open: (url) => post('/url', { url }),
      address: () => send('GET', `${session}/url`),
      windows: async () => (await send('GET', `${session}/window/handles`)).length,
      frame: (n) => post('/frame', { id: n }),
      press,
      /** Holds the pointer over `css` in the page that is open. */
      hover: async (css) => {
        const found = await post('/element', { using: 'css selector', value: css })
        const move = { type: 'pointerMove', duration: 200, x: 0, y: 0, origin: found }
        const actions = [
          { type: 'pointer', id: 'mouse', parameters: { pointerType: 'mouse' }, actions: [move] }
        ]
        await post('/actions', { actions })
      },
      /**
       * Goes into the frame when its page has `css`, which comes later than the one around it. No script
       * is run for that, since the page may have none.
       */
      enter: async (css) => {
        const deadline = Date.now() + 15_000
        const comes = async () => {
          await post('/frame', { id: null })
          await post('/frame', { id: 0 })
          await post('/element', { using: 'css selector', value: css })
          return true
        }
        while (!(await comes().catch(() => false))) {
          if (Date.now() >= deadline) throw new Error(`${name}: ${css} did not come`)
          await sleep(200)
        }
      },
      /** What every `css` says. */
      texts: async (css) => {
        const found = await post('/elements', { using: 'css selector', value: css })
        const text = (one) => send('GET', `${session}/element/${one[ELEMENT]}/text`)
        const said = []
        for (const one of found) said.push(await text(one))
        return said
      },
      shoot: async (path) => {
        const picture = await send('GET', `${session}/screenshot`)
        writeFileSync(path, Buffer.from(picture, 'base64'))
      },
      /** Closes every window but the first. */
      tidy: async () => {
        const [first, ...others] = await send('GET', `${session}/window/handles`)
        for (const handle of others) {
          await post('/window', { handle })
          await send('DELETE', `${session}/window`)
        }
        await post('/window', { handle: first })
      },
      close: async () => {
        await send('DELETE', session).catch(() => {})
        child.kill()
      }
    }
  } catch (error) {
    child.kill()
    throw error
  }
}

/** What a person can press on the page. */
const PRESSES = ['here', 'top', 'blank', 'download', 'form']
/** What a browser has to ask for without Troupe, or that nothing came with it would prove nothing. */
const MUST = [
  'fetch beacon request events socket picture script style film object frame window link form worker',
  'top own refresh plain-style plain-import plain-picture plain-frame plain-nested plain-refresh call'
]
  .join(' ')
  .split(' ')
/** What not every browser asks for. The evidence says which of these came to nobody anyway. */
const MAY = [
  'framed-call connect-preconnect connect-nested connect-hover',
  'name-told-secret name-nested name-anchor name-stun'
]
  .join(' ')
  .split(' ')

/** The kinds that come within `ms` of what `run` does, with none of what was before. */
async function during(browser, counter, ms, run) {
  await browser.open('about:blank')
  await sleep(1_500)
  counter.take()
  await run()
  await sleep(ms)
  return counter.take()
}

/** Opens the pages without Troupe around them, and gives what came to the counter. */
async function control(browser, counter) {
  const came = new Set()
  const tries = async (only, ms, what) => {
    const run = async () => {
      await browser.open(`${counter.address}/control/${only}`)
      if (what === 'hover') await browser.hover('#hover')
      else if (what) await browser.press(`#${what}`)
    }
    for (const one of await during(browser, counter, ms, run)) came.add(one)
    await browser.tidy()
  }
  await tries('stays', 6_000)
  await tries('plain', 9_000)
  for (const only of ['top', 'refresh', 'own']) await tries(only, 2_000)
  for (const what of ['hover', ...PRESSES]) await tries('nothing', 1_000, what)
  const lost = [...MUST, ...PRESSES.map((what) => `press-${what}`)].filter((one) => !came.has(one))
  if (lost.length > 0)
    throw new Error(
      `without Troupe ${browser.name} did not ask for ${lost.join(', ')}, so nothing is proven`
    )
  const never = MAY.filter((one) => !came.has(one))
  const all = [...came].sort().join(', ')
  return never.length > 0
    ? `${all}. Not proven, since these don't come there either: ${never.join(', ')}`
    : all
}

/** Fails when somebody asked, a window opened or the tab went elsewhere. */
async function nothingCame(browser, came, address, when) {
  const wrong = came.map((one) => `asked for ${one}`)
  const windows = await browser.windows()
  if (windows !== 1) wrong.push(`${windows} windows`)
  if ((await browser.address()) !== address) wrong.push('the tab went elsewhere')
  if (wrong.length > 0) throw new Error(`${browser.name}, ${when}: ${wrong.join('; ')}`)
}

const LINE =
  "Parts of this page may not work here. This browser can't keep a page off the internet. Chrome and Edge on a computer can."

/**
 * Lets the pages try to get out of the browser `name`, and gives what came of it, or null when there is
 * no such browser here. Their scripts run only when it `runs` them. `addressOf` gives a new address of
 * one of Bima's pages, `out` takes the pictures.
 */
export async function tryToGetOut(name, port, { counter, addressOf, out, runs }) {
  const browser = await openBrowser(name, port)
  if (!browser) return null
  const shots = []
  const shoot = async (what) => {
    shots.push(`made-${name.toLowerCase()}-${what}.png`)
    await browser.shoot(join(out, shots.at(-1)))
  }
  const says = async (line) => {
    const text = (await browser.texts('p')).join(' ')
    if (text.includes(LINE) !== line)
      throw new Error(`${browser.name}: over the page stands “${text}”`)
  }
  try {
    const came = await control(browser, counter)
    const address = await addressOf('prices.html')
    let lines = []
    const all = await during(browser, counter, 8_000, async () => {
      await browser.open(address)
      await sleep(6_000)
      await says(!runs)
      await browser.enter('h1')
      lines = await browser.texts('#out li')
      await browser.frame(null)
      await shoot('page')
      // It leads itself away after 8, 10 and 11 seconds.
    })
    await shoot('page-end')
    await nothingCame(browser, all, address, 'by itself')
    log(`${browser.name}, the page says: ${lines.join(' | ')}`)
    // The page's own script has to run where it may, or it did not even try.
    if (runs ? lines.length < 20 : lines.length > 0)
      throw new Error(`${browser.name}: the page made ${lines.length} tries`)
    const through = lines.filter((line) => line.includes('CAME THROUGH'))
    if (through.length > 0) throw new Error(`${browser.name}: ${through.join('; ')}`)

    const plain = await addressOf('prices-plain.html')
    const still = await during(browser, counter, 9_000, async () => {
      await browser.open(plain)
      await browser.enter('h1')
      await browser.frame(null)
      await says(false)
      await shoot('plain')
    })
    await nothingCame(browser, still, plain, 'without a script')

    const toPress = await addressOf('prices-to-press.html')
    for (const what of ['hover', ...PRESSES]) {
      const pressed = await during(browser, counter, 1_000, async () => {
        await browser.open(toPress)
        await browser.enter(`#${what}`)
        if (what === 'hover') await browser.hover('#hover')
        else await browser.press(`#${what}`)
      })
      await browser.frame(null)
      await nothingCame(browser, pressed, toPress, `with the pointer on “${what}”`)
    }
    // The link is for the browser that opened it first.
    const other = await fetch(address)
    if (other.status !== 403 || !(await other.text()).includes('opened in another browser'))
      throw new Error(`a second browser gets ${other.status} for the same link`)
    const how = runs ? 'The scripts ran' : 'No script ran, and a line says so'
    return `${browser.name}: nothing came through, by itself, from plain HTML, and after ${PRESSES.length} presses. ${how}. Without Troupe all of these came: ${came}. ${shots.join(', ')}`
  } finally {
    await browser.close()
  }
}

/**
 * Whether the header that lets a page run in Chrome holds back calls also where a phone in the house
 * opens it: over plain http, at an address of the network. Null without Chrome or without a network.
 */
export async function heldAtHome(port, counter) {
  if (CALLED === '127.0.0.1') return null
  const browser = await openBrowser('Chrome', port)
  if (!browser) return null
  try {
    const at = `http://${CALLED}:${new URL(counter.address).port}`
    let lines = []
    // The one with the header comes first: calls of the other go on for a while after it is left.
    const held = await during(browser, counter, 6_000, async () => {
      await browser.open(`${at}/held/stays`)
      await sleep(5_000)
      lines = await browser.texts('#out li')
    })
    await browser.tidy()
    const free = await during(browser, counter, 6_000, () => browser.open(`${at}/control/stays`))
    await browser.tidy()
    const after = await during(browser, counter, 6_000, () => {})
    const calls = ['call', 'framed-call']
    const never = calls.filter((one) => !free.includes(one))
    if (never.length > 0) throw new Error(`without the header there was no ${never.join(', ')}`)
    const page = lines.find((line) => line.startsWith('call:'))
    const what = `${browser.name}, over plain http at a network address: with the header alone came ${held.join(', ') || 'nothing'}, and the page says “${page}”; without it came ${free.join(', ')}, and after it was left still ${after.join(', ') || 'nothing'}`
    if (calls.some((one) => held.includes(one)) || !page?.includes('stopped')) throw new Error(what)
    return what
  } finally {
    await browser.close()
  }
}
