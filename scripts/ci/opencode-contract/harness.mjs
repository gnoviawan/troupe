// One `opencode acp` process in a folder of its own, and what the cases use to
// talk to it.
import { spawn } from 'node:child_process'
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync
} from 'node:fs'
import { delimiter, dirname, join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { startModel, TITLE_MODEL } from './model.mjs'

const LIMIT_MS = 30_000

/** The release that Troupe's adapter targets. */
export const pinnedVersion = JSON.parse(
  readFileSync(new URL('./pin.json', import.meta.url), 'utf8')
).version

export const CHILD_UPDATES = 'opencode/child-session-updates'
export const CHILD_UPDATE = 'opencode/session/child_update'
export const CHILD = 'opencode/child-session'

/** What the host says it can do, with the extensions that the adapter uses. */
const hostCapabilities = {
  fs: { readTextFile: true, writeTextFile: true },
  terminal: false,
  auth: { terminal: true },
  session: { configOptions: { boolean: {} }, compaction: {} },
  elicitation: { form: {}, url: {} },
  _meta: { parameterizedModelPicker: true, terminal_output_delta: true, [CHILD_UPDATES]: true }
}

/** The host's capabilities with `change` applied to a copy. */
export function capabilitiesWith(change) {
  const capabilities = structuredClone(hostCapabilities)
  change(capabilities)
  return capabilities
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
    const found = await find()
    if (found) return found
    if (Date.now() > end) throw new Error(`waited ${limitMs / 1000} s for ${what}`)
    await sleep(25)
  }
}

/** Marks a turn that runs beside the case, so that its early error ends no run. */
export function begin(turn) {
  turn.catch(() => {})
  return turn
}

/** The reply of a turn that must end while other work is held back. */
export async function endsEarly(turn, what) {
  const late = sleep(15_000, undefined, { ref: false }).then(() => {
    throw new Error(what)
  })
  return Promise.race([turn, late])
}

const running = new Map()

function kill(pid) {
  try {
    process.kill(pid, 'SIGKILL')
  } catch {
    // It is gone already.
  }
}

/** The processes that carry `home`, on Linux. OpenCode's server and its shells leave its group. */
function processesOf(home) {
  if (!existsSync('/proc/self/environ')) return []
  return readdirSync('/proc')
    .filter((name) => /^\d+$/.test(name))
    .filter((name) => {
      try {
        return readFileSync(`/proc/${name}/environ`, 'utf8').split('\0').includes(`HOME=${home}`)
      } catch {
        return false
      }
    })
    .map(Number)
}

function end(child) {
  const home = running.get(child)
  if (home === undefined) return
  running.delete(child)
  if (child.pid) kill(-child.pid)
  for (const pid of processesOf(home)) kill(pid)
}

/** Ends every process that a case left behind. */
export function endAll() {
  for (const child of [...running.keys()]) end(child)
}

/** The answer to a permission request that picks the option of `kind`. */
export function pick(params, kind) {
  const option = params.options.find((candidate) => candidate.kind === kind)
  expect(option, `no ${kind} option`, params.options)
  return { outcome: { outcome: 'selected', optionId: option.optionId } }
}

/** `opencode acp` as a child process that speaks ACP over stdio. */
class Client {
  #child
  #nextId = 1
  #waiting = new Map()
  #gone
  #handlers
  stderr = ''
  /** Each `session/update` so far, as `{ sessionId, update }`. */
  updates = []
  /** Each other notification so far, as `{ method, params }`. */
  notices = []
  /** Each request that OpenCode made so far, as `{ method, params }`. */
  asked = []

  constructor(binary, env, cwd, handlers) {
    this.#handlers = handlers
    // In a group of its own, apart from this process.
    this.#child = spawn(binary, ['acp'], {
      cwd,
      env,
      detached: true,
      stdio: ['pipe', 'pipe', 'pipe']
    })
    this.#child.stdin.on('error', () => {})
    running.set(this.#child, env.HOME)
    this.#child.stderr.on('data', (chunk) => {
      this.stderr = (this.stderr + chunk).slice(-6000)
    })
    this.#child.on('error', (error) => this.#fail(error))
    this.#child.on('exit', (code) => this.#fail(new Error(`OpenCode stopped with ${code}`)))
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

  notify(method, params) {
    this.#send({ method, params })
  }

  /** The parameters of each child update so far. */
  get children() {
    return this.notices.filter(({ method }) => method === CHILD_UPDATE).map(({ params }) => params)
  }

  stop() {
    end(this.#child)
  }

  #send(message) {
    this.#child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`)
  }

  #fail(error) {
    this.#gone = error
    for (const { reject } of [...this.#waiting.values()]) reject(error)
  }

  #read(line) {
    if (!line.trim()) return
    let message
    try {
      message = JSON.parse(line)
    } catch {
      this.#fail(new Error(`OpenCode wrote no JSON: ${line.slice(0, 500)}`))
      return
    }
    if (message.method === undefined) {
      this.#waiting.get(message.id)?.resolve({ result: message.result, error: message.error })
      return
    }
    const { id, method, params } = message
    if (id === undefined) {
      if (method === 'session/update') this.updates.push(params)
      else this.notices.push({ method, params })
      return
    }
    this.asked.push({ method, params })
    const handler = this.#handlers[method]
    if (!handler) {
      this.#send({ id, error: { code: -32601, message: 'not supported' } })
      return
    }
    Promise.resolve()
      .then(() => handler(params))
      .then(
        (result) => this.#send({ id, result }),
        (error) => this.#send({ id, error: { code: -32603, message: error.message } })
      )
  }
}

export const text = (words) => ({ type: 'text', text: words })

function write(folder, files = {}) {
  for (const [path, content] of Object.entries(files)) {
    const target = join(folder, path)
    mkdirSync(dirname(target), { recursive: true })
    writeFileSync(target, typeof content === 'string' ? content : JSON.stringify(content))
  }
}

/** A home, a project and a temp folder for one case. */
function makePlace(work) {
  mkdirSync(work, { recursive: true })
  const base = realpathSync(mkdtempSync(join(resolve(work), 'case-')))
  const home = join(base, 'home')
  const place = {
    base,
    home,
    config: join(home, '.config', 'opencode'),
    data: join(home, '.local', 'share'),
    state: join(home, '.local', 'state'),
    cache: join(home, '.cache'),
    project: join(base, 'project'),
    temp: join(base, 'temp')
  }
  for (const folder of Object.values(place)) mkdirSync(folder, { recursive: true })
  return place
}

/** Only this environment, so that nothing of the runner decides a case. */
function environment(place, model) {
  return {
    PATH: [dirname(process.execPath), process.env.PATH].join(delimiter),
    LANG: 'C.UTF-8',
    SHELL: '/bin/bash',
    HOME: place.home,
    TMPDIR: place.temp,
    XDG_CONFIG_HOME: dirname(place.config),
    XDG_DATA_HOME: place.data,
    XDG_STATE_HOME: place.state,
    XDG_CACHE_HOME: place.cache,
    OPENCODE_DISABLE_AUTOUPDATE: '1',
    OPENCODE_DISABLE_MODELS_FETCH: '1',
    OPENCODE_DISABLE_FREE_MODELS: '1',
    OPENCODE_DISABLE_FILEWATCHER: '1',
    DO_NOT_TRACK: '1',
    ...model.env
  }
}

/** A model of the scripted provider. */
export const mockModel = (name, extra = {}) => ({
  name,
  capabilities: { tools: true, input: ['text'], output: ['text'] },
  limit: { context: 200_000, output: 16_000 },
  ...extra
})

function configuration(model, setup) {
  const { agents, ...config } = setup.config ?? {}
  return {
    update: 'disable',
    snapshots: false,
    model: 'mock/main',
    providers: {
      mock: {
        name: 'Mock',
        package: '@opencode/ai/providers/openai-compatible',
        settings: { apiKey: 'no-key', baseURL: model.baseURL },
        models: {
          main: mockModel('Main'),
          [TITLE_MODEL]: mockModel('Namer'),
          ...setup.models
        }
      }
    },
    ...config,
    agents: { title: { model: `mock/${TITLE_MODEL}` }, ...agents }
  }
}

/** The small MCP server of this folder, as `session/new` takes it. */
function mcpServer(place) {
  const log = join(place.base, 'mcp-calls.jsonl')
  return {
    entry: {
      name: 'contract',
      command: process.execPath,
      args: [fileURLToPath(new URL('./mcp-server.mjs', import.meta.url)), log],
      env: []
    },
    /** The parameters of each `tools/call` so far. */
    calls: () =>
      existsSync(log)
        ? readFileSync(log, 'utf8')
            .split('\n')
            .filter(Boolean)
            .map((line) => JSON.parse(line))
        : []
  }
}

/** The text that the agent said in `updates`. */
export const said = (updates) =>
  updates
    .filter((update) => update.sessionUpdate === 'agent_message_chunk')
    .map((update) => update.content.text)
    .join('')

/** Each tool call in `updates`, with its updates laid over each other. */
export function toolCalls(updates) {
  const calls = new Map()
  for (const update of updates) {
    if (!update.toolCallId) continue
    const known = calls.get(update.toolCallId) ?? {}
    const input = Object.keys(update.rawInput ?? {}).length > 0 ? update.rawInput : known.rawInput
    calls.set(update.toolCallId, { ...known, ...update, rawInput: input ?? {} })
  }
  return [...calls.values()]
}

/** The one tool call of `name` in `updates`. */
export function toolCall(updates, name) {
  const calls = toolCalls(updates)
  const found = calls.find((each) => each.name === name)
  expect(found, `no ${name} call`, calls)
  return found
}

export const metadataOf = (each) => each.rawOutput?.metadata ?? {}

/** The config option `id` of a session reply. */
export const optionOf = (reply, id) => reply.configOptions?.find((option) => option.id === id)

/**
 * Starts OpenCode for `setup` and answers `probe`.
 * `setup.config` and `setup.models` go into the user's config, `setup.files`
 * into the config folder and `setup.project` into the project. `setup.env` is
 * added to the environment. `setup.answer` is the model's. `setup.permit` and
 * `setup.elicit` answer OpenCode's requests. `setup.mcp` gives the session the
 * small MCP server. `setup.open` false opens no session.
 */
export async function withOpenCode({ binary, work, version }, setup, probe) {
  const place = makePlace(work)
  const model = await startModel(setup.answer)
  write(place.config, { 'opencode.json': configuration(model, setup), ...setup.files })
  write(place.project, setup.project)
  const mcp = mcpServer(place)
  const client = new Client(binary, { ...environment(place, model), ...setup.env }, place.project, {
    'session/request_permission': setup.permit ?? ((params) => pick(params, 'allow_once')),
    'elicitation/create': setup.elicit ?? (() => ({ action: 'cancel' }))
  })
  try {
    const hello = await client.request('initialize', {
      protocolVersion: 1,
      clientCapabilities: setup.capabilities ?? hostCapabilities,
      clientInfo: { name: 'troupe', title: 'Troupe', version: '0.0.0' }
    })
    expect(hello.agentInfo?.version === version, `OpenCode is not ${version}`, hello.agentInfo)
    const open = { cwd: place.project, mcpServers: setup.mcp ? [mcp.entry] : [] }
    const promptParams = (sessionId, blocks) => ({
      sessionId,
      prompt: blocks.map((block) => (typeof block === 'string' ? text(block) : block))
    })
    const updatesOf = (sessionId) =>
      client.updates.filter((each) => each.sessionId === sessionId).map((each) => each.update)
    const context = {
      client,
      hello,
      model,
      place,
      open,
      mcp,
      /** Opens one more session and gives its ID. */
      newSession: async () => (await client.request('session/new', open)).sessionId,
      promptIn: (sessionId, ...blocks) =>
        client.request('session/prompt', promptParams(sessionId, blocks)),
      updatesOf
    }
    if (setup.open !== false) {
      context.session = await client.request('session/new', open)
      const sessionId = context.session.sessionId
      Object.assign(context, {
        sessionId,
        prompt: (...blocks) => context.promptIn(sessionId, ...blocks),
        tryPrompt: (...blocks) => client.ask('session/prompt', promptParams(sessionId, blocks)),
        updates: () => updatesOf(sessionId),
        said: () => said(updatesOf(sessionId))
      })
    }
    return await probe(context)
  } catch (error) {
    const seen = [
      ...client.updates
        .filter(({ update }) => update.sessionUpdate !== 'available_commands_update')
        .map(({ update }) => update),
      ...client.notices,
      ...client.asked
    ]
      .slice(-30)
      .map((each) => JSON.stringify(each).slice(0, 800))
    const asked = model.requests
      .slice(-8)
      .map((each) => `${each.tools.join(',')} | ${(each.result ?? each.last).slice(-400)}`)
    error.message += `\nwire:\n${seen.join('\n')}\nmodel:\n${asked.join('\n')}\nstderr:\n${client.stderr}`
    throw error
  } finally {
    client.stop()
    model.close()
    // Each start unpacks about 20 MB of libraries into its temp folder.
    rmSync(place.base, { recursive: true, force: true, maxRetries: 5 })
  }
}
