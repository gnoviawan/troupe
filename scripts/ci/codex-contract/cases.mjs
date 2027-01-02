// What Troupe relies on in the Codex adapter. Each case gets a place of its own.
import assert from 'node:assert/strict'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { text } from './agent.mjs'
import { addFile, call, say, usedUp } from './fake-model.mjs'

const save = (id, args, server = 'troupe') =>
  call(id, 'save', args, { namespace: `mcp__${server}` })
const finished = (agent, id) =>
  agent.updates('tool_call_update').find((u) => u.toolCallId === id && u.rawOutput)

export const cases = {
  async 'the adapter offers what Troupe uses'({ start, contract }) {
    const { init } = await start()
    const caps = init.agentCapabilities
    assert.deepEqual(
      init.authMethods.map((method) => method.id).sort(),
      [...contract.authMethods].sort()
    )
    assert.equal(init._meta.steering.supported, true)
    assert.equal(init._meta.sessionRead.supported, true)
    assert.ok(caps.quota && caps.auth.status && caps.auth.logout)
    for (const name of [
      'resume',
      'list',
      'close',
      'delete',
      'fork',
      'additionalDirectories',
      'systemPrompt'
    ]) {
      assert.ok(caps.sessionCapabilities[name], name)
    }
    assert.ok(caps.sessionCapabilities._meta.ephemeral)
  },

  async 'gateway sign-in needs its own capability'({ start, capabilities }) {
    const caps = structuredClone(capabilities)
    caps.auth._meta = { gateway: true }
    const { init } = await start({ caps })
    assert.ok(init.authMethods.some((method) => method.id === 'gateway'))
  },

  async 'a pending sign-in can be cancelled'({ start, contract }) {
    const { agent } = await start({ bare: true })
    const status = await agent.request('auth/status', {})
    assert.equal(status.state, 'unauthenticated')
    const login = agent.send('authenticate', { methodId: 'chat-gpt' })
    await sleep(1500)
    agent.notify('$/cancel_request', { requestId: login.id })
    assert.equal((await login).error?.code, contract.requestCancelled)
  },

  async 'a used-up plan fails with the quota code'({ start, open, model, contract }) {
    const { agent } = await start()
    const { sessionId } = await open(agent)
    model.handler = usedUp
    const { error } = await agent.send('session/prompt', { sessionId, prompt: text('hi') })
    assert.equal(error?.code, contract.quotaExceeded, JSON.stringify(error))
    const note = await agent.until('quota update', () =>
      agent.notes.find(
        (n) => n.method === 'quota/status_update' && n.params.pools.some((p) => p.meters.length)
      )
    )
    const pool = note.params.pools.find((p) => p.poolId === contract.quotaPool)
    const meter = pool.meters.find((m) => m.meterId === 'primary')
    assert.equal(meter.usedPercent, 100)
    assert.equal(meter.window, 'PT5H')
    assert.ok(!Number.isNaN(Date.parse(meter.resetsAt)))
  },

  async 'a steer that cannot join starts no turn'({ start, open, model, contract }) {
    const { agent } = await start()
    const { sessionId } = await open(agent)
    let release
    const held = new Promise((resolve) => {
      release = resolve
    })
    model.handler = async () => {
      await held
      return say('reviewed')
    }
    const review = agent.prompt(sessionId, '/review look at this')
    await agent.until('review', () => model.requests.length > 0)
    const reply = await agent.request('_session/steering', {
      sessionId,
      prompt: text('more'),
      _meta: contract.steerMeta
    })
    release()
    await review
    assert.equal(reply.outcome, 'promptRequired')
  },

  async 'modes are the ones Troupe rates'({ start, open, contract }) {
    const { agent } = await start()
    const { modes } = await open(agent)
    assert.deepEqual(modes.availableModes.map((mode) => mode.id).sort(), [...contract.modes].sort())
  },

  async 'selecting read-only again makes Codex ask'({ start, open, model }) {
    const { agent } = await start({
      toml: 'sandbox_mode = "read-only"\napprovals_reviewer = "auto_review"'
    })
    const { sessionId, modes } = await open(agent)
    assert.equal(modes.currentModeId, 'read-only')
    await agent.request('session/set_mode', { sessionId, modeId: 'read-only' })
    agent.picks = 'reject_once'
    model.queue.push(addFile('p1', 'a.txt'))
    const { stopReason } = await agent.prompt(sessionId, 'go')
    assert.equal(agent.asked.length, 1)
    assert.equal(model.reviews, 0)
    assert.ok(agent.asked[0].params.toolCall.locations?.[0]?.path)
    // Troupe expects a refused edit to end the turn.
    assert.equal(stopReason, 'cancelled')
  },

  async 'MCP calls and approvals keep their shape'({ start, open, model, app, contract }) {
    const { agent } = await start({ env: { INITIAL_AGENT_MODE: 'read-only' } })
    const { sessionId } = await open(agent, { mcpServers: [app('troupe')] })
    model.queue.push(save('c1', { note: 'one' }))
    await agent.prompt(sessionId, 'go')
    const started = agent.updates('tool_call').find((u) => u.toolCallId === 'c1')
    assert.equal(started._meta[contract.mcpCallMeta], true)
    assert.deepEqual(started.rawInput, {
      server: 'troupe',
      tool: 'save',
      arguments: { note: 'one' }
    })
    const asked = agent.asked[0].params
    assert.equal(asked._meta[contract.mcpApprovalMeta], true)
    assert.equal(asked.toolCall.toolCallId, 'c1')
    assert.equal(finished(agent, 'c1').rawOutput.result.content[0].text, 'saved one')

    agent.picks = 'reject_once'
    model.queue.push(save('c2', { note: 'two' }))
    await agent.prompt(sessionId, 'again')
    assert.equal(typeof finished(agent, 'c2').rawOutput.error.message, 'string')
  },

  async 'the MCP timeout in CODEX_CONFIG applies'({ start, open, model, app, contract }) {
    // Such an entry fails each session that comes without the server.
    const usual = await start({ config: { mcp_servers: { troupe: contract.mcpConfig } } })
    await open(usual.agent, { mcpServers: [app('troupe')] })
    const { agent } = await start({
      config: { mcp_servers: { troupe: { tool_timeout_sec: 2 } } }
    })
    const { sessionId } = await open(agent, { mcpServers: [app('troupe')] })
    model.queue.push(save('c1', { hang: true }))
    await agent.prompt(sessionId, 'go')
    assert.match(finished(agent, 'c1').rawOutput.error.message, /after 2s/)
  },

  async 'an MCP server of the user wins over one of the same name'({ start, open, app, appFile }) {
    const { agent } = await start({
      toml: `[mcp_servers.troupe]\ncommand = "${process.execPath}"\nargs = ["${appFile}"]`
    })
    const { sessionId } = await open(agent, { mcpServers: [app('troupe')] })
    await agent.until('skipped server', () =>
      agent.updates('tool_call', sessionId).find((u) => u.title === 'mcp__troupe__startup')
    )
  },

  async 'async questions are marked and outlive the turn'({ start, open, model, contract }) {
    const { agent } = await start({ config: { model: 'gpt-6.3-astra' } })
    const { sessionId } = await open(agent)
    model.queue.push(
      call('a1', 'request_user_input_async', {
        questions: [{ title: 'Which one?', options: ['Left', 'Right'] }]
      })
    )
    const { stopReason } = await agent.prompt(sessionId, 'go')
    assert.equal(stopReason, 'end_turn')
    const { params } = await agent.until('form', () =>
      agent.asked.find((m) => m.method === 'elicitation/create')
    )
    assert.equal(params._meta.codex.delivery, contract.asyncDelivery)
    const fields = Object.values(params.requestedSchema.properties)
    assert.ok(fields.some((field) => field._meta?.codex?.role === contract.noteRole))
  },

  async 'subagents report their task and state'({ start, open, model }) {
    const { agent } = await start({
      config: { features: { multi_agent: true, multi_agent_v2: true } }
    })
    const { sessionId } = await open(agent)
    let spawned = false
    model.handler = (request) => {
      const meta = JSON.parse(request.client_metadata?.['x-codex-turn-metadata'] ?? '{}')
      if (meta.agent_name === '/root/worker') return say('child done')
      if (spawned) return say('root done')
      spawned = true
      return call(
        'd1',
        'spawn_agent',
        { message: 'do the task', task_name: 'worker', fork_turns: 'none' },
        { namespace: 'collaboration', encrypted_function_args: [] }
      )
    }
    await agent.prompt(sessionId, 'go')
    const states = () =>
      agent
        .updates('subagent_update', sessionId)
        .map((u) => u.state)
        .filter(Boolean)
    await agent.until('idle child', () => states().some((s) => s.state === 'idle'))
    assert.ok(states().some((s) => s.state === 'running'))
    assert.ok(states().some((s) => s.stopReason === 'end_turn'))
    const task = agent
      .updates('session_message')
      .find((m) => m.senderSessionId === sessionId && m.content)
    assert.equal(task.content[0].text, 'do the task')
    await agent.request('session/close', { sessionId })
    assert.equal(states().at(-1).state, 'unknown')
  },

  async 'skills are listed as $ commands and load natively'({ start, open, model, place }) {
    const dir = join(place.project, '.agents', 'skills', 'zeta')
    mkdirSync(dir, { recursive: true })
    writeFileSync(join(dir, 'SKILL.md'), '---\nname: zeta\ndescription: A skill.\n---\nZETA_BODY\n')
    const { agent } = await start()
    const { sessionId } = await open(agent)
    await agent.until('skill command', () =>
      agent
        .updates('available_commands_update')
        .some((u) => u.availableCommands.some((c) => c.name === '$zeta'))
    )
    await agent.prompt(sessionId, '$zeta go')
    assert.ok(JSON.stringify(model.requests.at(-1)).includes('ZETA_BODY'))
  },

  async 'history can be read while another process holds the chat'({
    start,
    open,
    place,
    contract
  }) {
    const first = await start()
    const { sessionId } = await open(first.agent)
    await first.agent.prompt(sessionId, 'remember this')
    const second = await start()
    const { error } = await second.agent.send('session/resume', {
      sessionId,
      cwd: place.project,
      mcpServers: []
    })
    assert.equal(error?.data?.reason, contract.activeWriter)
    await second.agent.request('_session/read', { sessionId, cwd: place.project })
    assert.ok(JSON.stringify(second.agent.updates(null, sessionId)).includes('remember this'))

    await first.agent.request('session/close', { sessionId })
    let reply
    for (let tries = 0; tries < 20; tries++) {
      reply = await second.agent.send('session/resume', {
        sessionId,
        cwd: place.project,
        mcpServers: []
      })
      if (!reply.error) break
      await sleep(250)
    }
    assert.equal(reply.error, undefined, 'closing releases the chat')
  },

  async 'resume errors keep their reasons'({ start, open, place, contract }) {
    const first = await start()
    const empty = await open(first.agent)
    await first.agent.prompt(empty.sessionId, '/status')
    const { sessionId } = await open(first.agent)
    await first.agent.prompt(sessionId, 'hi')
    await sleep(500)
    await first.agent.stop()
    const { agent } = await start({ provider: 'other' })
    const resume = (id) =>
      agent.send('session/resume', { sessionId: id, cwd: place.project, mcpServers: [] })
    assert.equal((await resume(empty.sessionId)).error?.code, contract.sessionNotFound)
    assert.equal((await resume(sessionId)).error?.data?.reason, contract.providerMismatch)
  },

  async 'a helper session stays out of history'({ start, open, place, contract }) {
    const { agent } = await start()
    const kept = await open(agent)
    await agent.prompt(kept.sessionId, 'keep')
    const helper = await open(agent, { _meta: contract.ephemeralMeta })
    await agent.prompt(helper.sessionId, 'forget')
    await sleep(500)
    const { sessions } = await agent.request('session/list', { cwd: place.project })
    assert.deepEqual(
      sessions.map((s) => s.sessionId),
      [kept.sessionId]
    )
  },

  async 'a chat forks at a cursor'({ start, open, place, capabilities }) {
    const caps = structuredClone(capabilities)
    caps.session.cursors = {}
    const { agent } = await start({ caps })
    const { sessionId } = await open(agent)
    await agent.prompt(sessionId, 'first words')
    await agent.prompt(sessionId, 'second words')
    const cursor = agent
      .updates('cursor_update', sessionId)
      .find((c) => c.cursorId.startsWith('before:'))
    assert.ok(cursor?.capabilities.fork)
    const fork = await agent.request('session/fork', {
      sessionId,
      cwd: place.project,
      mcpServers: [],
      cursorId: cursor.cursorId
    })
    await agent.request('session/close', { sessionId: fork.sessionId })
    agent.notes.length = 0
    await agent.request('session/load', {
      sessionId: fork.sessionId,
      cwd: place.project,
      mcpServers: []
    })
    const history = JSON.stringify(agent.updates(null, fork.sessionId))
    assert.ok(history.includes('first words'))
    assert.ok(!history.includes('second words'))
  }
}
