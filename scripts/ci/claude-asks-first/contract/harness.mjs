// The adapter as Troupe installs it, and one session of it in a folder of its
// own.
import { spawn } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { delimiter, dirname, join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as sleep } from 'node:timers/promises'
import { startModel } from './model.mjs'

const LIMIT_MS = 45_000
const PACKAGE = '@agentclientprotocol/claude-agent-acp'

const root = new URL('../../../../', import.meta.url)
export const readRepo = (path) => readFileSync(new URL(path, root), 'utf8')

/** What the host says it can do. */
export const hostCapabilities = JSON.parse(
  readRepo('src-tauri/src/acp/manager/ask_rules_capabilities.json')
)
/** The version that the app installs. */
export const pinnedVersion = JSON.parse(
  readRepo('src/renderer/assets/agent-icons/acp/agents.json')
).find((agent) => agent.id === 'claude-acp').version

/** The host's capabilities with `change` applied to a copy. */
export function capabilitiesWith(change) {
  const capabilities = structuredClone(hostCapabilities)
  capabilities.session ??= {}
  capabilities._meta ??= {}
  change(capabilities)
  return capabilities
}

/** Whether `version` is `least` or later. */
export function atLeast(version, least) {
  const [a, b] = [version, least].map((text) => text.split('.').map(Number))
  for (let i = 0; i < 3; i++) if (a[i] !== b[i]) return a[i] > b[i]
  return true
}

/** The adapter, its SDK and its Claude CLI in an `npm install --prefix` folder. */
export function findInstall(prefix) {
  const modules = join(resolve(prefix), 'node_modules')
  const home = join(modules, PACKAGE)
  const manifest = JSON.parse(readFileSync(join(home, 'package.json'), 'utf8'))
  const vendor = join(modules, '@anthropic-ai')
  return {
    version: manifest.version,
    entry: join(home, manifest.bin['claude-agent-acp']),
    // The host reads the SDK at this path (src-tauri/src/acp/claude_agent/usage.rs).
    sdk: join(vendor, 'claude-agent-sdk', 'sdk.mjs'),
    cli: join(vendor, `claude-agent-sdk-${process.platform}-${process.arch}`, 'claude')
  }
}

export function expect(holds, what, got) {
  if (holds) return
  const shown = got === undefined ? '' : `: ${JSON.stringify(got, null, 2).slice(0, 6000)}`
  throw new Error(`${what}${shown}`)
}

/** Waits until `find` gives something, and returns it. */
export async function until(what, find, limitMs = 20_000) {
  const end = Date.now() + limitMs
  for (;;) {
    const found = find()
    if (found) return found
    if (Date.now() > end) throw new Error(`waited ${limitMs / 1000} s for ${what}`)
    await sleep(50)
  }
}

/** Whether `promise` is still open after `ms`. */
export async function staysOpen(promise, ms) {
  const settled = promise.then(
    () => false,
    () => false
  )
  return Promise.race([settled, sleep(ms, true)])
}

const running = new Set()

/** Starts a process in a group of its own, so that its children end with it. */
export function startGroup(command, args, { cwd, env }) {
  const child = spawn(command, args, { cwd, env, detached: true, stdio: ['pipe', 'pipe', 'pipe'] })
  child.stdin.on('error', () => {})
  running.add(child)
  return child
}

export function endGroup(child) {
  running.delete(child)
  if (!child.pid) return
  try {
    process.kill(-child.pid, 'SIGKILL')
  } catch {
    // It is gone already.
  }
}

/** Ends every process that a case left behind. */
export function endAll() {
  for (const child of running) endGroup(child)
}

/** The adapter as a child process that speaks ACP over stdio. */
class Client {
  #child
  #nextId = 1
  #waiting = new Map()
  #gone
  stderr = ''
  /** Each `session/update` so far, as `{ sessionId, update }`. */
  updates = []

  constructor(entry, env, cwd) {
    this.#child = startGroup(process.execPath, [entry], { cwd, env })
    this.#child.stderr.on('data', (chunk) => {
      this.stderr = (this.stderr + chunk).slice(-6000)
    })
    this.#child.on('error', (error) => this.#fail(error))
    this.#child.on('exit', (code) => this.#fail(new Error(`the adapter stopped with ${code}`)))
    createInterface({ input: this.#child.stdout }).on('line', (line) => this.#read(line))
  }

  /** The whole answer to a request: `{ result }` or `{ error }`. */
  ask(method, params) {
    if (this.#gone) return Promise.reject(this.#gone)
    const id = this.#nextId++
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.#waiting.delete(id)
        reject(new Error(`${method} took over ${LIMIT_MS / 1000} s`))
      }, LIMIT_MS)
      const settle = (done) => (value) => {
        clearTimeout(timer)
        this.#waiting.delete(id)
        done(value)
      }
      this.#waiting.set(id, { resolve: settle(resolve), reject: settle(reject) })
      this.#send({ id, method, params })
    })
  }

  async request(method, params) {
    const { result, error } = await this.ask(method, params)
    if (error) throw new Error(`${method} failed: ${JSON.stringify(error)}`)
    return result
  }

  stop() {
    endGroup(this.#child)
  }

  #send(message) {
    this.#child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`)
  }

  #fail(error) {
    this.#gone = error
    for (const { reject } of [...this.#waiting.values()]) reject(error)
  }

  #read(line) {
    const message = JSON.parse(line)
    if (message.method === undefined) {
      this.#waiting.get(message.id)?.resolve({ result: message.result, error: message.error })
      return
    }
    if (message.id === undefined) {
      if (message.method === 'session/update') this.updates.push(message.params)
      return
    }
    if (message.method !== 'session/request_permission') {
      this.#send({ id: message.id, error: { code: -32601, message: 'not supported' } })
      return
    }
    const option = message.params.options.find((candidate) => candidate.kind === 'allow_once')
    const outcome = option
      ? { outcome: 'selected', optionId: option.optionId }
      : { outcome: 'cancelled' }
    this.#send({ id: message.id, result: { outcome } })
  }
}

export const text = (words) => ({ type: 'text', text: words })

/** A home, a project and a temp folder for one case. */
export function makePlace(work, files = {}) {
  mkdirSync(work, { recursive: true })
  const base = mkdtempSync(join(resolve(work), 'case-'))
  const place = {
    home: join(base, 'home'),
    config: join(base, 'home', '.claude'),
    project: join(base, 'project'),
    temp: join(base, 'temp')
  }
  for (const folder of Object.values(place)) mkdirSync(folder, { recursive: true })
  for (const [path, content] of Object.entries(files)) {
    const target = join(place.config, path)
    mkdirSync(dirname(target), { recursive: true })
    writeFileSync(target, typeof content === 'string' ? content : JSON.stringify(content), {
      mode: 0o600
    })
  }
  return place
}

/** Only this environment, so that nothing of the runner decides a case. */
export function environment(place, model) {
  return {
    PATH: [dirname(process.execPath), process.env.PATH].join(delimiter),
    LANG: 'C.UTF-8',
    SHELL: '/bin/bash',
    HOME: place.home,
    TMPDIR: place.temp,
    CLAUDE_CONFIG_DIR: place.config,
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
    DISABLE_AUTOUPDATER: '1',
    ENABLE_TOOL_SEARCH: 'false',
    ...model.env
  }
}

/**
 * Starts the adapter for `setup` and answers `probe`. `setup.files` go into
 * Claude's config folder, `setup.answer` and `setup.aside` are the model's,
 * `setup.signedIn` leaves out the API key, and `setup.open` false opens no
 * session.
 */
export async function withAdapter({ install, work }, setup, probe) {
  const place = makePlace(work, setup.files)
  const model = await startModel(setup.answer, setup.aside)
  const env = {
    ...environment(place, model),
    ...(!setup.signedIn && { ANTHROPIC_API_KEY: 'no-key' })
  }
  const client = new Client(install.entry, env, place.project)
  try {
    const hello = await client.request('initialize', {
      protocolVersion: 1,
      clientCapabilities: setup.capabilities ?? hostCapabilities,
      clientInfo: { name: 'troupe', title: 'Troupe', version: '0.0.0' }
    })
    expect(hello.agentInfo?.version === install.version, 'another adapter runs', hello.agentInfo)
    const open = {
      cwd: place.project,
      mcpServers: [],
      _meta: { claudeCode: { options: { thinking: { type: 'adaptive', display: 'summarized' } } } }
    }
    const promptParams = (sessionId, ...blocks) => ({
      sessionId,
      prompt: blocks.map((block) => (typeof block === 'string' ? text(block) : block))
    })
    const context = {
      client,
      hello,
      model,
      place,
      open,
      offered: hello.agentCapabilities?.sessionCapabilities ?? {},
      prompt: (sessionId, ...blocks) =>
        client.request('session/prompt', promptParams(sessionId, ...blocks)),
      tryPrompt: (sessionId, ...blocks) =>
        client.ask('session/prompt', promptParams(sessionId, ...blocks)),
      /** The updates of one session. */
      updatesOf: (sessionId) =>
        client.updates.filter((each) => each.sessionId === sessionId).map((each) => each.update)
    }
    if (setup.open !== false) {
      context.session = await client.request('session/new', { ...open, ...setup.session })
      context.sessionId = context.session.sessionId
      // Claude itself may start in `auto`, where it judges its own calls.
      await client.request('session/set_mode', { sessionId: context.sessionId, modeId: 'default' })
    }
    return await probe(context)
  } catch (error) {
    const seen = client.updates
      .filter(({ update }) => update.sessionUpdate !== 'available_commands_update')
      .slice(-25)
      .map((each) => JSON.stringify(each).slice(0, 800))
    error.message += `\nupdates:\n${seen.join('\n')}\nstderr:\n${client.stderr}`
    throw error
  } finally {
    client.stop()
    model.close()
  }
}
