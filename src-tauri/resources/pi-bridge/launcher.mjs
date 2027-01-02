// Stands in for `pi` when pi-acp starts it (`PI_ACP_PI_COMMAND`). It starts the
// real Pi with Troupe's extension and passes the RPC stream through. What
// pi-acp cannot carry goes to the Troupe host over a loopback socket.

import { spawn } from 'node:child_process'
import crypto from 'node:crypto'
import fs from 'node:fs'
import net from 'node:net'
import path from 'node:path'
import { StringDecoder } from 'node:string_decoder'
import { fileURLToPath } from 'node:url'

const here = path.dirname(fileURLToPath(import.meta.url))
const bridge = JSON.parse(fs.readFileSync(path.join(here, 'bridge.json'), 'utf8'))
const args = process.argv.slice(2)

function quote(arg) {
  return /[\s"&|<>^()%!]/.test(arg) || arg === '' ? `"${arg.replace(/(\\*)"/g, '$1$1\\"').replace(/(\\+)$/, '$1$1')}"` : arg
}

function start(extra, options, base = args) {
  const all = [...base, ...extra]
  if (process.platform === 'win32' && /\.(cmd|bat)$/i.test(bridge.pi)) {
    return spawn('cmd.exe', ['/d', '/s', '/c', `"${[bridge.pi, ...all].map(quote).join(' ')}"`], {
      ...options,
      windowsVerbatimArguments: true,
      windowsHide: true
    })
  }
  return spawn(bridge.pi, all, options)
}

function lines(stream, each) {
  const decoder = new StringDecoder('utf8')
  let rest = ''
  stream.on('data', (chunk) => {
    rest += decoder.write(chunk)
    let at
    while ((at = rest.indexOf('\n')) >= 0) {
      const line = rest.slice(0, at).replace(/\r$/, '')
      rest = rest.slice(at + 1)
      if (line.trim()) each(line)
    }
  })
}

function parse(line) {
  try {
    return JSON.parse(line)
  } catch {
    return null
  }
}

function argAfter(flag) {
  const at = args.indexOf(flag)
  return at >= 0 ? args[at + 1] : undefined
}

function headerId(file) {
  try {
    const fd = fs.openSync(file, 'r')
    const buf = Buffer.alloc(65536)
    const n = fs.readSync(fd, buf, 0, buf.length, 0)
    fs.closeSync(fd)
    return parse(buf.subarray(0, n).toString('utf8').split('\n')[0])?.id ?? null
  } catch {
    return null
  }
}

function die(message) {
  process.stderr.write(`troupe: ${message}\n`)
  process.exit(1)
}

if (argAfter('--mode') !== 'rpc') {
  const child = start([], { stdio: 'inherit' })
  child.on('error', (e) => die(e.message))
  child.on('exit', (code) => process.exit(code ?? 1))
} else {
  run()
}

function run() {
  const mark = crypto.randomBytes(16).toString('hex')
  const MARK = `troupe-bridge:${mark}:`
  const sessionFile = argAfter('--session')
  const socket = net.connect(bridge.port, '127.0.0.1')
  const toHost = (msg) => socket.write(JSON.stringify(msg) + '\n')

  let child = null
  let config = null
  let ready = false
  let running = false
  let settledSince = false
  let next = 0
  const waiting = new Map() // host question -> callback
  const own = new Map() // own RPC id -> callback
  const held = []

  const toPi = (msg) => child?.stdin.write((typeof msg === 'string' ? msg : JSON.stringify(msg)) + '\n')
  const toAcp = (msg) => process.stdout.write((typeof msg === 'string' ? msg : JSON.stringify(msg)) + '\n')

  const rpc = (msg) =>
    new Promise((resolve) => {
      const id = `troupe-${++next}`
      own.set(id, resolve)
      toPi({ ...msg, id })
    })

  // The host knows the session of a question only once it is bound.
  let bound = Boolean(sessionFile)
  const askHost = (body, done) => {
    const q = ++next
    waiting.set(q, done)
    toHost({ ...body, t: 'ask', q })
    return q
  }

  const answerPi = (id, body) =>
    toPi(body === null ? { type: 'extension_ui_response', id, cancelled: true } : { type: 'extension_ui_response', id, ...body })

  function gate(id, body) {
    const verdict = (allow, extra = {}) => answerPi(id, { value: JSON.stringify({ allow, ...extra }) })
    const mode = config.mode
    if (!config.strict) {
      if (mode === 'fullAccess') return verdict(true)
      if (body.kind === 'read' || body.kind === 'search') return verdict(true)
      if (mode === 'acceptEdits' && body.kind === 'edit' && body.plain) return verdict(true)
    }
    askHost({ ...body, op: 'gate' }, (a) =>
      verdict(a?.allow === true, a?.allow === true ? { pin: true } : { reason: a?.reason || 'The user did not allow this tool call.' })
    )
  }

  function fromPi(line) {
    const msg = parse(line)
    if (!msg) return toAcp(line)
    if (msg.type === 'response') {
      const mine = own.get(msg.id)
      if (mine) {
        own.delete(msg.id)
        return mine(msg)
      }
      if (msg.command === 'prompt' && msg.success && msg.data?.disposition === 'started' && !settledSince) running = true
      if (msg.command === 'get_state' && msg.success && msg.data?.sessionId) {
        toHost({ t: 'bound', session: msg.data.sessionId, file: msg.data.sessionFile ?? null })
        bound = true
      }
      return toAcp(line)
    }
    if (msg.type === 'agent_start') running = true
    if (msg.type === 'agent_settled') {
      running = false
      settledSince = true
    }
    if (msg.type === 'extension_ui_request') {
      if (msg.method === 'input' && typeof msg.title === 'string' && msg.title.startsWith(MARK)) {
        const body = parse(msg.title.slice(MARK.length)) ?? {}
        if (body.op === 'ready') {
          ready = true
          toHost({ t: 'ready', trusted: body.trusted === true })
          return answerPi(msg.id, { value: '{}' })
        }
        if (body.op === 'gate') return gate(msg.id, body)
        return answerPi(msg.id, null)
      }
      if (bound && config.dialogs && ['select', 'confirm', 'input', 'editor'].includes(msg.method)) {
        askHost({ op: 'dialog', dialog: msg }, (a) => answerPi(msg.id, a?.answer ?? null))
        return
      }
    }
    toAcp(line)
  }

  function fromAcp(line) {
    if (!child) return held.push(line)
    const msg = parse(line)
    if (!msg) return toPi(line)
    const refuse = (error) => toAcp({ type: 'response', id: msg.id, command: msg.type, success: false, error })
    if (msg.type === 'prompt') {
      if (!ready) return refuse('Troupe could not load its Pi extension, so this chat cannot run.')
      settledSince = false
    }
    // Pi would keep a steer for the next prompt while no run is under way.
    if (msg.type === 'steer' && !running) return refuse('No run is under way.')
    toPi(line)
  }

  async function fork(q, before) {
    const done = await rpc(before ? { type: 'fork', entryId: before } : { type: 'clone' })
    if (!done.success || done.data?.cancelled) {
      return toHost({ t: 'reply', q, error: done.error || 'Pi cancelled the fork.' })
    }
    const state = await rpc({ type: 'get_state' })
    toHost({ t: 'reply', q, session: state.data?.sessionId ?? null })
  }

  async function entries(q) {
    const got = await rpc({ type: 'get_entries' })
    if (!got.success) return toHost({ t: 'reply', q, error: got.error || 'Pi gave no history.' })
    const byId = new Map((got.data?.entries ?? []).map((e) => [e.id, e]))
    const branch = []
    for (let e = byId.get(got.data?.leafId); e; e = byId.get(e.parentId)) {
      byId.delete(e.id)
      if (e.type === 'message' && ['user', 'assistant'].includes(e.message?.role)) {
        const content = e.message.content
        const blocks = typeof content === 'string' ? [{ type: 'text', text: content }] : content ?? []
        branch.push({
          id: e.id,
          role: e.message.role,
          text: blocks.filter((b) => b.type === 'text').map((b) => b.text).join('').slice(0, 4000),
          calls: blocks.filter((b) => b.type === 'toolCall').map((b) => b.id)
        })
      }
    }
    toHost({ t: 'reply', q, entries: branch.reverse() })
  }

  async function retrust(q, trust) {
    try {
      await restart(q, trust)
    } catch (error) {
      die(`could not start pi again: ${error?.message ?? error}`)
    }
  }

  async function restart(q, trust) {
    const before = (await rpc({ type: 'get_state' })).data ?? {}
    const old = child
    child = null
    ready = false
    await new Promise((resolve) => {
      old.once('close', resolve)
      end(old)
      setTimeout(() => old.kill('SIGKILL'), 3000).unref()
    })
    // pi-acp remembers the file, so the new process keeps it.
    let base = args
    const file = before.sessionFile
    if (file && before.sessionId) {
      if (!fs.existsSync(file)) {
        fs.mkdirSync(path.dirname(file), { recursive: true })
        const header = { type: 'session', version: 3, id: before.sessionId, timestamp: new Date().toISOString(), cwd: process.cwd() }
        fs.writeFileSync(file, JSON.stringify(header) + '\n', { flag: 'wx' })
      }
      if (!sessionFile) base = [...args, '--session', file]
    }
    launch({ ...config, trust }, base, true)
    if (before.model?.provider && before.model?.id) {
      await rpc({ type: 'set_model', provider: before.model.provider, modelId: before.model.id })
    }
    if (before.thinkingLevel) await rpc({ type: 'set_thinking_level', level: before.thinkingLevel })
    const state = await rpc({ type: 'get_state' })
    const commands = await rpc({ type: 'get_commands' })
    for (const line of held.splice(0)) fromAcp(line)
    toHost({ t: 'reply', q, file: state.data?.sessionFile ?? null, commands: commands.data?.commands ?? [] })
  }

  function end(target) {
    if (process.platform === 'win32') {
      target.stdin.end()
      spawn('taskkill', ['/pid', String(target.pid), '/T', '/F'], { windowsHide: true })
    } else target.kill('SIGTERM')
  }

  function launch(cfg, base = args, again = false) {
    config = cfg
    const extra = ['-e', path.join(here, 'extension.mjs'), ...(cfg.args ?? [])]
    const trust = cfg.trust ? { ...cfg.trust, cwd: process.cwd() } : null
    const session = { mark, servers: cfg.servers, systemPrompt: cfg.systemPrompt, trust, strict: cfg.strict === true, tools: cfg.tools ?? [] }
    // A file, since an environment variable is too short for it on Windows.
    const file = path.join(here, `session-${mark}.json`)
    fs.writeFileSync(file, JSON.stringify(session), { mode: 0o600 })
    const started = start(extra, {
      stdio: ['pipe', 'pipe', 'inherit'],
      env: { ...process.env, TROUPE_PI_SESSION: file }
    }, base)
    child = started
    child.on('error', (e) => die(`could not start pi: ${e.message}`))
    child.stdin.on('error', () => {})
    lines(child.stdout, (line) => child === started && fromPi(line))
    child.on('close', (code, signal) => {
      if (child !== started) return
      fs.rmSync(file, { force: true })
      process.stdout.write('', () => {
        if (signal) {
          process.removeAllListeners(signal)
          process.kill(process.pid, signal)
        }
        process.exit(code ?? 1)
      })
    })
    if (!again) for (const line of held.splice(0)) fromAcp(line)
  }

  lines(socket, (line) => {
    const msg = parse(line)
    if (!msg) return
    switch (msg.t) {
      case 'config':
        return launch(msg)
      case 'refuse':
        return die(msg.error)
      case 'mode':
        if (config) config.mode = msg.mode
        return
      case 'answer': {
        const done = waiting.get(msg.q)
        waiting.delete(msg.q)
        return done?.(msg)
      }
      case 'fork':
        return void fork(msg.q, msg.before)
      case 'trust':
        return void retrust(msg.q, msg.trust)
      case 'entries':
        return void entries(msg.q)
    }
  })
  socket.on('connect', () =>
    toHost({ t: 'hello', key: bridge.key, cwd: process.cwd(), file: sessionFile ?? null, session: sessionFile ? headerId(sessionFile) : null })
  )
  socket.on('error', (e) => die(`no connection to Troupe: ${e.message}`))
  socket.on('close', () => stop())

  function stop() {
    if (!child) process.exit(0)
    end(child)
    setTimeout(() => {
      child.kill('SIGKILL')
      process.exit(1)
    }, 3000).unref()
  }

  process.on('SIGTERM', stop)
  process.on('SIGINT', stop)
  process.stdout.on('error', stop)
  lines(process.stdin, fromAcp)
  process.stdin.on('end', () => (child ? child.stdin.end() : process.exit(0)))
}
