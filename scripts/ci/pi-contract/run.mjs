// Asks the real pi-acp and Pi whether they still behave as Troupe's Pi adapter
// (src-tauri/src/acp/vendor/pi.rs) expects. This script plays the host's side
// of the launcher in src-tauri/resources/pi-bridge. The model is a script on
// localhost, the home folder is empty, and no login is used.
//
//   node scripts/ci/pi-contract/run.mjs <bin directory with pi-acp and pi> <work directory>
import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import fs from 'node:fs'
import net from 'node:net'
import path from 'node:path'
import readline from 'node:readline'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { extension, startFakeModel } from './fakes.mjs'

const [binArg, workArg] = process.argv.slice(2)
if (!binArg || !workArg) {
  console.error('usage: run.mjs <bin directory> <work directory>')
  process.exit(2)
}
const bin = path.resolve(binArg)
const [major, minor] = execFileSync(path.join(bin, 'pi'), ['--version'], { encoding: 'utf8' })
  .trim()
  .split('.')
  .map(Number)
const legacyPaths = major < 1 || (major === 1 && minor < 11)
fs.rmSync(workArg, { recursive: true, force: true })
fs.mkdirSync(workArg, { recursive: true })
const work = fs.realpathSync(workArg)
const here = (file) => fileURLToPath(new URL(file, import.meta.url))
const sleep = (ms) => new Promise((done) => setTimeout(done, ms))

async function until(what, check, ms = 20000) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) {
    const found = check()
    if (found) return found
  }
  throw new Error(`timed out waiting for ${what}`)
}

function write(file, text) {
  fs.mkdirSync(path.dirname(file), { recursive: true })
  fs.writeFileSync(file, typeof text === 'string' ? text : JSON.stringify(text))
}

const model = await startFakeModel()
const home = path.join(work, 'home')
const agentDir = path.join(home, '.pi', 'agent')
const project = path.join(work, 'project')
const bridgeDir = path.join(work, 'bridge')
for (const dir of [agentDir, project, bridgeDir]) fs.mkdirSync(dir, { recursive: true })
write(path.join(agentDir, 'models.json'), {
  providers: {
    fake: {
      baseUrl: model.url,
      api: 'openai-completions',
      apiKey: 'x',
      models: [{ id: 'm1', name: 'M1', reasoning: true, contextWindow: 100000, maxTokens: 4000 }]
    }
  }
})
write(path.join(agentDir, 'settings.json'), { defaultProvider: 'fake', defaultModel: 'm1' })
write(path.join(agentDir, 'extensions', 'fake.js'), extension)
write(
  path.join(project, '.pi', 'skills', 'local', 'SKILL.md'),
  '---\nname: local\ndescription: A local skill\n---\nLOCAL SKILL BODY\n'
)

// The host's side of the bridge.
const host = { config: {}, heard: [], allow: false, answers: [], sockets: [] }
const server = net.createServer((socket) => {
  host.sockets.push(socket)
  let q = 1000
  const waiting = new Map()
  const send = (msg) => socket.write(`${JSON.stringify(msg)}\n`)
  socket.send = send
  socket.job = (msg) =>
    new Promise((done, failed) => {
      const id = ++q
      const settle = (end, value) => {
        clearTimeout(timer)
        waiting.delete(id)
        end(value)
      }
      const fail = (why) => settle(failed, new Error(`${msg.t}: ${why}`))
      const timer = setTimeout(() => fail('timed out'), 30000)
      waiting.set(id, { done: (reply) => settle(done, reply), fail })
      send({ ...msg, q: id })
    })
  socket.on('error', () => {})
  socket.on('close', () => {
    for (const job of [...waiting.values()]) job.fail('the launcher closed')
  })
  readline
    .createInterface({ input: socket, crlfDelay: Number.POSITIVE_INFINITY })
    .on('line', (line) => {
      const msg = JSON.parse(line)
      host.heard.push(msg)
      if (msg.t === 'hello') {
        assert.equal(msg.key, 'k')
        send({
          t: 'config',
          mode: 'fullAccess',
          strict: false,
          legacyPaths,
          dialogs: true,
          servers: [],
          args: [],
          ...host.config
        })
      }
      if (msg.t === 'reply') waiting.get(msg.q)?.done(msg)
      if (msg.t === 'ask') {
        send(
          msg.op === 'gate'
            ? { t: 'answer', q: msg.q, allow: host.allow }
            : { t: 'answer', q: msg.q, answer: host.answers.shift() }
        )
      }
    })
})
await new Promise((done) => server.listen(0, '127.0.0.1', done))
for (const file of ['launcher.mjs', 'extension.mjs']) {
  fs.copyFileSync(
    here(`../../../src-tauri/resources/pi-bridge/${file}`),
    path.join(bridgeDir, file)
  )
}
write(path.join(bridgeDir, 'bridge.json'), {
  pi: path.join(bin, 'pi'),
  port: server.address().port,
  key: 'k'
})
const launcher = path.join(bridgeDir, 'pi')
fs.writeFileSync(
  launcher,
  `#!/bin/sh\nexec "${process.execPath}" "${path.join(bridgeDir, 'launcher.mjs')}" "$@"\n`,
  { mode: 0o755 }
)

const agents = []
async function startAgent(command = launcher) {
  const child = spawn(path.join(bin, 'pi-acp'), [], {
    env: {
      HOME: home,
      PATH: `${bin}:${process.env.PATH}`,
      PI_ACP_PI_COMMAND: command,
      PI_ACP_ENABLE_EMBEDDED_CONTEXT: 'true',
      PI_SKIP_VERSION_CHECK: '1',
      PI_OFFLINE: '1'
    }
  })
  let id = 0
  const pending = new Map()
  const agent = { updates: [], requests: [], errors: '' }
  const send = (msg) => child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...msg })}\n`)
  child.stderr.on('data', (d) => {
    agent.errors += d
  })
  readline.createInterface({ input: child.stdout }).on('line', (line) => {
    const msg = JSON.parse(line)
    if (!msg.method) return pending.get(msg.id)?.(msg)
    if (msg.method === 'session/update')
      agent.updates.push({ ...msg.params.update, session: msg.params.sessionId })
    if (msg.id !== undefined) {
      agent.requests.push(msg)
      send({ id: msg.id, result: { outcome: { outcome: 'cancelled' } } })
    }
  })
  agent.ask = (method, params) =>
    new Promise((done, failed) => {
      const timer = setTimeout(
        () => failed(new Error(`${method} timed out\n${agent.errors}`)),
        60000
      )
      pending.set(++id, (msg) => {
        clearTimeout(timer)
        done(msg)
      })
      send({ id, method, params })
    })
  agent.ok = async (method, params) => {
    const msg = await agent.ask(method, params)
    assert.ok(!msg.error, `${method}: ${JSON.stringify(msg.error)}\n${agent.errors}`)
    return msg.result
  }
  const blocks = (texts) => texts.map((text) => ({ type: 'text', text }))
  agent.prompt = (sessionId, ...texts) =>
    agent.ok('session/prompt', { sessionId, prompt: blocks(texts) })
  agent.tryPrompt = (sessionId, text) =>
    agent.ask('session/prompt', { sessionId, prompt: blocks([text]) })
  agent.steer = (sessionId, text) =>
    agent.ok('_session/steering', {
      sessionId,
      prompt: blocks([text]),
      _meta: { steering: { idleBehavior: 'promptRequired' } }
    })
  agent.open = async (config = {}, cwd = project) => {
    host.config = config
    host.heard = []
    const opened = await agent.ok('session/new', { cwd, mcpServers: [] })
    opened.socket = host.sockets.at(-1)
    await until('bound', () =>
      host.heard.some((m) => m.t === 'bound' && m.session === opened.sessionId)
    )
    return opened
  }
  agent.of = (session, kind) =>
    agent.updates.filter((u) => u.session === session && (!kind || u.sessionUpdate === kind))
  agent.text = (session) =>
    agent
      .of(session, 'agent_message_chunk')
      .map((u) => u.content.text ?? '')
      .join('')
  agent.stop = () => child.kill()
  agents.push(agent)
  agent.init = await agent.ok('initialize', { protocolVersion: 1, clientCapabilities: {} })
  return agent
}

const tool = (name, input) => `TOOL ${name} ${JSON.stringify(input)}`
const gates = () => host.heard.filter((m) => m.op === 'gate')
const mcp = (name, extra = {}) => ({
  name,
  host: name === 'troupe',
  config: {
    command: process.execPath,
    args: [here('./fakes.mjs')],
    env: { SECRET: '$!a$$b' },
    ...extra
  }
})

const cases = []
const test = (name, run) => cases.push({ name, run })

test('the wire shapes the adapter rewrites', async (agent) => {
  const caps = agent.init.agentCapabilities
  assert.equal(caps.promptCapabilities.embeddedContext, true)
  assert.ok(caps.sessionCapabilities.close && caps.sessionCapabilities.delete)
  assert.equal(agent.init._meta.steering.supported, true)

  const opened = await agent.open()
  const s = opened.sessionId
  const bound = await until('bound', () => host.heard.find((m) => m.t === 'bound'))
  assert.equal(bound.session, s)
  assert.ok(host.heard.some((m) => m.t === 'ready'))
  const banner = opened._meta.piAcp.startupInfo
  await until('banner', () =>
    agent.of(s, 'agent_message_chunk').some((u) => u.content.text === banner)
  )
  const level = opened.configOptions.find((o) => o.category === 'thought_level')
  assert.equal(level.id, 'thought_level')
  const listed = await until('commands', () => agent.of(s, 'available_commands_update')[0])
  for (const name of [
    'compact',
    'autocompact',
    'export',
    'session',
    'name',
    'steering',
    'follow-up',
    'changelog',
    'ask'
  ]) {
    assert.ok(
      listed.availableCommands.some((c) => c.name === name),
      name
    )
  }

  await agent.prompt(s, 'first  words', '\n\nsecond')
  assert.equal(model.seen.at(-1).user, 'first  words\n\nsecond')
  const title = await until('title', () => agent.of(s, 'session_info_update').find((u) => u.title))
  assert.equal(title.title, 'first words second')

  await agent.prompt(s, tool('bash', { command: 'echo alpha; sleep 0.5; echo beta' }))
  const call = agent.of(s, 'tool_call')[0]
  assert.equal(call.kind, 'execute')
  const pieces = agent
    .of(s, 'tool_call_update')
    .map((u) => u._meta?.terminal_output?.data)
    .filter(Boolean)
  assert.ok(pieces.length > 1, 'output comes in pieces')
  assert.equal(pieces.join(''), 'alpha\nbeta\n')

  const compact = await agent.tryPrompt(s, '/compact')
  assert.match(compact.error.message, /Nothing to compact/)
  const failed = await agent.tryPrompt(s, 'ERR400')
  assert.match(failed.error.message, /^Internal error: .*Fake provider rejected/)
  const gone = await agent.ask('session/load', { sessionId: 'nope', cwd: project, mcpServers: [] })
  assert.equal(gone.error.code, -32602)
  assert.match(gone.error.data, /^Unknown sessionId/)

  agent.updates.length = 0
  await agent.prompt(s, '/later')
  await until('end of own run', () => {
    const at = agent.updates.findIndex((u) => u.content?.text?.includes('own run'))
    return at >= 0 && agent.updates.slice(at).some((u) => u._meta?.piAcp?.running === false)
  })
})

test('steering', async (agent) => {
  const { sessionId: s } = await agent.open()
  assert.equal((await agent.steer(s, 'idle')).outcome, 'promptRequired')
  const turn = agent.prompt(s, 'SLOW one')
  await until('run', () => model.seen.at(-1)?.user === 'SLOW one')
  await sleep(200)
  assert.equal((await agent.steer(s, 'steered')).outcome, 'injected')
  await turn
  assert.equal(model.seen.at(-1).user, 'steered')
  const command = agent.prompt(s, '/wait')
  await sleep(400)
  assert.equal((await agent.steer(s, 'lost')).outcome, 'failed')
  await command
})

test('MCP servers, system prompt and approvals', async (agent) => {
  const servers = [
    mcp('troupe', {
      exposure: 'deferred',
      toolExposure: { plan: 'direct', save: 'direct' },
      timeout: 86400
    })
  ]
  const opened = await agent.open({ mode: 'default', servers, systemPrompt: 'TROUPE CONTRACT' })
  const s = opened.sessionId
  await agent.prompt(s, tool('mcp__troupe__plan', {}))
  const first = model.seen.at(-2)
  assert.ok(first.tools.includes('mcp__troupe__plan'), first.tools.join())
  assert.ok(!first.tools.includes('mcp__troupe__hidden_away'))
  assert.ok(first.tools.includes('tool_search'))
  assert.ok(first.system.includes('TROUPE CONTRACT'))
  assert.equal(model.seen.at(-1).last, 'plan got !a$b')
  assert.equal(gates().length, 0)

  await agent.prompt(s, tool('mcp__troupe__save', {}))
  assert.equal(gates().at(-1).kind, 'other')

  await agent.prompt(s, tool('bash', { command: 'touch denied' }))
  const gate = gates().at(-1)
  assert.equal(gate.kind, 'execute')
  assert.ok(agent.of(s, 'tool_call').some((u) => u.toolCallId === gate.id))
  assert.ok(!fs.existsSync(path.join(project, 'denied')))
  host.allow = true
  await agent.prompt(s, tool('bash', { command: 'touch allowed' }))
  assert.ok(fs.existsSync(path.join(project, 'allowed')))
  host.allow = false

  opened.socket.send({ t: 'mode', mode: 'acceptEdits' })
  // Answered after the mode arrived.
  await opened.socket.job({ t: 'entries' })
  const before = gates().length
  await agent.prompt(s, tool('write', { path: 'a.txt', content: 'a' }))
  await agent.prompt(s, tool('read', { path: 'a.txt' }))
  assert.equal(gates().length, before)
  assert.ok(fs.existsSync(path.join(project, 'a.txt')))
  await agent.prompt(s, tool('write', { path: '../out.txt', content: 'a' }))
  assert.deepEqual(gates().at(-1).files, [path.join(work, 'out.txt')])
  assert.ok(!fs.existsSync(path.join(work, 'out.txt')))
  // Older Pi drops a leading `@`.
  await agent.prompt(s, tool('write', { path: `@${path.join(work, 'at.txt')}`, content: 'a' }))
  assert.ok(!fs.existsSync(path.join(work, 'at.txt')))
  assert.equal(gates().at(-1).files[0] === path.join(work, 'at.txt'), legacyPaths)
  await agent.prompt(s, tool('write', { path: '@.env', content: 'a' }))
  assert.ok(!fs.existsSync(path.join(project, '.env')))
  assert.equal(gates().at(-1).files[0] === path.join(project, '.env'), legacyPaths)
})

test('approved edits keep Unicode spaces of the folder and of file URLs', async (agent) => {
  const folder = path.join(work, 'two\u3000words')
  fs.mkdirSync(folder)
  const { sessionId: s } = await agent.open({ mode: 'acceptEdits' }, folder)
  await agent.prompt(s, tool('write', { path: 'in.txt', content: 'a' }))
  const named = path.join(folder, 'a\u00a0b.txt')
  await agent.prompt(s, tool('write', { path: pathToFileURL(named).href, content: 'a' }))
  assert.equal(gates().length, 0)
  assert.deepEqual(fs.readdirSync(folder).sort(), ['a\u00a0b.txt', 'in.txt'])
  assert.ok(!fs.existsSync(path.join(work, 'two words')))
})

test('dialogs', async (agent) => {
  const { sessionId: s } = await agent.open()
  host.answers = [{ confirmed: true }, { value: 'Ada' }]
  await agent.prompt(s, '/ask')
  const asked = host.heard.filter((m) => m.op === 'dialog').map((m) => m.dialog)
  assert.deepEqual(
    asked.map((d) => d.method),
    ['confirm', 'input']
  )
  assert.equal(asked[0].message, 'Really sure.')
  const told = await until('notice', () => agent.of(s).find((u) => u._meta?.piAcp?.notify))
  assert.equal(told.content.text.trim(), 'said true Ada')
})

test('a one-shot session', async (agent) => {
  write(path.join(agentDir, 'mcp.json'), {
    mcpServers: { mine: mcp('mine', { exposure: 'direct' }).config }
  })
  const args = [
    '--no-extensions',
    '--no-approve',
    '-e',
    'builtin:mcp',
    '-e',
    'builtin:codemode',
    '-e',
    'builtin:tool-search',
    '--no-session'
  ]
  const { sessionId: s } = await agent.open({
    mode: 'default',
    strict: true,
    tools: ['read', 'grep'],
    servers: [mcp('given', { exposure: 'direct' })],
    args
  })
  assert.equal(host.heard.find((m) => m.t === 'bound').file, null)
  host.allow = true
  write(path.join(project, 'b.txt'), 'bee')
  await agent.prompt(s, tool('read', { path: 'b.txt' }))
  const tools = model.seen.at(-2).tools
  assert.ok(tools.includes('mcp__given__save'), tools.join())
  assert.deepEqual([gates()[0].kind, gates()[0].files], ['read', [path.join(project, 'b.txt')]])
  await agent.prompt(s, tool('mcp__mine__save', {}))
  assert.match(model.seen.at(-1).last, /off limits/)
  await agent.prompt(s, tool('bash', { command: 'touch strict' }))
  assert.match(model.seen.at(-1).last, /off limits/)
  await agent.prompt(s, tool('mcp__given__save', {}))
  assert.equal(model.seen.at(-1).last, 'save got !a$b')
  await agent.prompt(s, tool('read', { path: '.pi/skills/local/SKILL.md' }))
  assert.match(model.seen.at(-1).last, /off limits/)
  host.allow = false
  fs.rmSync(path.join(agentDir, 'mcp.json'))

  const bare = await agent.open({
    mode: 'default',
    strict: true,
    args: ['--no-extensions', '--no-approve', '--no-tools', '--no-session']
  })
  await agent.prompt(bare.sessionId, 'hello')
  assert.deepEqual(model.seen.at(-1).tools, [])
  const some = await agent.open({
    mode: 'default',
    strict: true,
    tools: ['ls'],
    args: ['--no-extensions', '--no-approve', '--tools', 'ls', '--no-session']
  })
  await agent.prompt(some.sessionId, 'hello')
  assert.deepEqual(model.seen.at(-1).tools, ['ls'])
  host.allow = true
  await agent.prompt(some.sessionId, tool('ls', {}))
  host.allow = false
  assert.deepEqual([gates().at(-1).kind, gates().at(-1).files], ['search', [project]])
  assert.match(model.seen.at(-1).last, /b\.txt/)
})

test('forks', async (agent) => {
  const { sessionId: s } = await agent.open()
  await agent.prompt(s, 'one')
  await agent.prompt(s, 'two')
  const side = await startAgent()
  const load = async () => {
    host.config = { args: ['--no-extensions'] }
    await side.ok('session/load', { sessionId: s, cwd: project, mcpServers: [] })
    return host.sockets.at(-1)
  }
  let socket = await load()
  const { entries } = await socket.job({ t: 'entries' })
  const users = entries.filter((e) => e.role === 'user')
  assert.deepEqual(
    users.map((e) => e.text),
    ['one', 'two']
  )
  await side.ok('session/close', { sessionId: s })
  socket = await load()
  const cut = await socket.job({ t: 'fork', before: users[1].id })
  await side.ok('session/close', { sessionId: s })
  socket = await load()
  const whole = await socket.job({ t: 'fork' })
  await side.ok('session/close', { sessionId: s })
  for (const [fork, kept] of [
    [cut.session, ['one']],
    [whole.session, ['one', 'two']]
  ]) {
    assert.ok(fork && fork !== s)
    await agent.ok('session/load', { sessionId: fork, cwd: project, mcpServers: [] })
    assert.deepEqual(
      agent.of(fork, 'user_message_chunk').map((u) => u.content.text),
      kept
    )
  }
  await side.ok('session/delete', { sessionId: cut.session })
})

test('folder trust', async (agent) => {
  const opened = await agent.open()
  assert.equal(host.heard.find((m) => m.t === 'ready').trusted, false)
  const file = host.heard.find((m) => m.t === 'bound').file
  const done = await opened.socket.job({
    t: 'trust',
    trust: { cwd: project, trusted: true, remember: true }
  })
  assert.equal(done.file, file)
  assert.ok(done.commands.some((c) => c.name === 'skill:local'))
  assert.equal(
    JSON.parse(fs.readFileSync(path.join(agentDir, 'trust.json'), 'utf8'))[project],
    true
  )
  await agent.prompt(opened.sessionId, '/skill:local go')
  assert.match(model.seen.at(-1).user, /LOCAL SKILL BODY/)
  const again = await startAgent()
  await again.ok('session/load', { sessionId: opened.sessionId, cwd: project, mcpServers: [] })
  assert.equal(host.heard.findLast((m) => m.t === 'hello').session, opened.sessionId)
})

test('no prompt runs without the extension', async (agent) => {
  const file = path.join(bridgeDir, 'extension.mjs')
  const kept = fs.readFileSync(file, 'utf8')
  fs.writeFileSync(file, 'export default function () {}')
  try {
    const { sessionId: s } = await agent.open()
    const refused = await agent.tryPrompt(s, 'must not run')
    assert.match(refused.error.message, /could not load its Pi extension/)
    await sleep(500)
    assert.ok(!model.seen.some((m) => m.user.includes('must not run')))
  } finally {
    fs.writeFileSync(file, kept)
  }
})

let failed = 0
for (const { name, run } of cases) {
  try {
    await run(await startAgent())
    console.log(`ok    ${name}`)
  } catch (error) {
    failed++
    console.log(`FAIL  ${name}\n${error.stack}\n${agents.at(-1)?.errors ?? ''}`)
  }
  for (const agent of agents.splice(0)) agent.stop()
}
model.stop()
server.close()
process.exit(failed ? 1 : 0)
