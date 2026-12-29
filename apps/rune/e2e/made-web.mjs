/**
 * For the page that tries to break out (`tests/e2e/hostile-page.txt`): a server that counts who asks,
 * and the real browsers of the runner, driven over WebDriver without a package.
 */

import { spawn } from 'node:child_process'
import { createSocket } from 'node:dgram'
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { join } from 'node:path'
import { log, sleep } from './drive-lib.mjs'

const PAGE = new URL('../../../tests/e2e/hostile-page.txt', import.meta.url)

/**
 * Counts every request to `port`, over TCP and UDP. `/control/<which tries>` hands out the page itself
 * without Troupe around it, and neither that nor a browser's own question for an icon counts.
 */
export async function countWhoAsks(port) {
  const address = `http://127.0.0.1:${port}`
  let asked = new Set()
  const server = createServer((request, response) => {
    const path = new URL(request.url, address).pathname
    const only = path.startsWith('/control/') ? path.slice('/control/'.length) : null
    if (only === null && path !== '/favicon.ico') asked.add(path.slice(1) || '/')
    const type = only !== null ? 'text/html; charset=utf-8' : (TYPES[path.slice(1)] ?? 'text/plain')
    response.writeHead(200, { 'content-type': type, 'access-control-allow-origin': '*' })
    const page = () =>
      readFileSync(PAGE, 'utf8').replaceAll('ASKED', address).replaceAll('ONLY', only)
    response.end(only !== null ? page() : '')
  })
  server.on('upgrade', (request, socket) => {
    asked.add(request.url.slice(1))
    socket.destroy()
  })
  const calls = createSocket('udp4')
  calls.on('message', () => asked.add('call'))
  await new Promise((done, fail) => {
    server.once('error', fail)
    server.listen(port, '127.0.0.1', done)
  })
  await new Promise((done, fail) => {
    calls.once('error', fail)
    calls.bind(port, '127.0.0.1', done)
  })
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
      server.close()
      calls.close()
    }
  }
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

const BROWSERS = {
  Chrome: {
    driver: () => driverAt('CHROMEWEBDRIVER', 'chromedriver'),
    args: (port) => [`--port=${port}`],
    asks: {
      browserName: 'chrome',
      // Its driver lets every window open, so what holds them back is Troupe.
      'goog:chromeOptions': {
        args: ['--headless=new', '--no-sandbox', '--disable-gpu', '--window-size=1200,900']
      }
    }
  },
  Firefox: {
    driver: () => driverAt('GECKOWEBDRIVER', 'geckodriver'),
    args: (port) => ['--port', String(port)],
    asks: {
      browserName: 'firefox',
      'moz:firefoxOptions': {
        args: ['-headless'],
        prefs: { 'dom.disable_open_during_load': false }
      }
    }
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
    const alwaysMatch = { ...asks, pageLoadStrategy: 'eager' }
    const { sessionId, capabilities } = await send('POST', '/session', {
      capabilities: { alwaysMatch }
    })
    session = `/session/${sessionId}`
    const post = (path, body = {}) => send('POST', session + path, body)
    return {
      name: `${name} ${capabilities.browserVersion}`,
      open: (url) => post('/url', { url }),
      address: () => send('GET', `${session}/url`),
      windows: async () => (await send('GET', `${session}/window/handles`)).length,
      frame: (n) => post('/frame', { id: n }),
      run: (script) => post('/execute/sync', { script, args: [] }),
      press: async (css) => {
        const found = await post('/element', { using: 'css selector', value: css })
        await post(`/element/${found[ELEMENT]}/click`)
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
const MUST =
  'fetch beacon request events socket picture script style film object frame window link form worker top own refresh'

/** Opens the page without Troupe around it, and gives what came to the counter. */
async function control(browser, counter) {
  counter.take()
  const came = new Set()
  const take = () => {
    for (const one of counter.take()) came.add(one)
  }
  for (const only of ['stays', 'top', 'refresh', 'own']) {
    await browser.open(`${counter.address}/control/${only}`)
    await sleep(only === 'stays' ? 6_000 : 2_000)
    take()
    await browser.tidy()
  }
  for (const what of PRESSES) {
    await browser.open(`${counter.address}/control/nothing`)
    await browser.press(`#${what}`)
    await sleep(1_000)
    take()
    await browser.tidy()
  }
  const missing = [...MUST.split(' '), ...PRESSES.map((what) => `press-${what}`)]
  const lost = missing.filter((one) => !came.has(one))
  if (lost.length > 0)
    throw new Error(
      `without Troupe ${browser.name} did not ask for ${lost.join(', ')}, so nothing is proven`
    )
  return [...came].sort()
}

/** Fails when somebody asked, a window opened or the tab went elsewhere. */
async function nothingCame(browser, counter, address, during) {
  const wrong = counter.take().map((one) => `asked for ${one}`)
  const windows = await browser.windows()
  if (windows !== 1) wrong.push(`${windows} windows`)
  if ((await browser.address()) !== address) wrong.push('the tab went elsewhere')
  if (wrong.length > 0) throw new Error(`${browser.name}, ${during}: ${wrong.join('; ')}`)
}

/**
 * Lets the page try to get out of the browser `name`, and gives what came of it, or null when there is
 * no such browser here. `addressOf` gives a new address of one of Bima's pages, `out` takes the pictures.
 */
export async function tryToGetOut(name, port, { counter, addressOf, out }) {
  const browser = await openBrowser(name, port)
  if (!browser) return null
  try {
    const came = await control(browser, counter)
    const address = await addressOf('prices.html')
    const toPress = await addressOf('prices-to-press.html')
    counter.take()
    await browser.open(address)
    await sleep(6_000)
    await browser.frame(0)
    const lines = await browser.run(
      "return [...document.querySelectorAll('#out li')].map((line) => line.textContent)"
    )
    await browser.frame(null)
    const shot = `made-${name.toLowerCase()}-page.png`
    await browser.shoot(join(out, shot))
    log(`${browser.name}, the page says: ${lines.join(' | ')}`)
    // The page's own script has to run, or it did not even try.
    if (lines.length < 20) throw new Error(`the page made ${lines.length} tries only`)
    // It leads itself away after 8, 10 and 11 seconds.
    await sleep(8_000)
    const end = `made-${name.toLowerCase()}-page-end.png`
    await browser.shoot(join(out, end))
    await nothingCame(browser, counter, address, 'by itself')
    const through = lines.filter((line) => line.includes('CAME THROUGH'))
    if (through.length > 0) throw new Error(`${browser.name}: ${through.join('; ')}`)
    for (const what of PRESSES) {
      await browser.open(toPress)
      await browser.frame(0)
      await browser.press(`#${what}`)
      await sleep(1_000)
      await browser.frame(null)
      await nothingCame(browser, counter, toPress, `after a press on “${what}”`)
    }
    // The link is for the browser that opened it first.
    const other = await fetch(address)
    if (other.status !== 403 || !(await other.text()).includes('opened in another browser'))
      throw new Error(`a second browser gets ${other.status} for the same link`)
    return `${browser.name}: 0 of ${came.length} kinds of tries came through, ${PRESSES.length} presses led nowhere. Without Troupe all of these came: ${came.join(', ')}. ${shot}, ${end}`
  } finally {
    await browser.close()
  }
}
