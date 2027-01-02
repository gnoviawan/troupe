// What Troupe relies on around a session: capabilities, the session methods,
// errors, models and modes.
import {
  CHILD,
  CHILD_UPDATES,
  expect,
  metadataOf,
  mockModel,
  optionOf,
  toolCall,
  withOpenCode
} from './harness.mjs'
import { byMarker, call, fail, script } from './model.mjs'

async function initialize(run) {
  await withOpenCode(run, { open: false }, async ({ hello }) => {
    expect(hello.agentInfo?.name === 'OpenCode', 'agentInfo.name is not OpenCode', hello.agentInfo)
    expect(/^2\.\d+\.\d+/.test(hello.agentInfo.version), 'the version is not 2.x', hello.agentInfo)
    expect(hello._meta?.steering?.supported === true, 'steering is not offered', hello._meta)
    const offered = hello.agentCapabilities?.sessionCapabilities ?? {}
    for (const name of ['fork', 'delete', 'close', 'resume', 'list']) {
      expect(offered[name], `no sessionCapabilities.${name}`, offered)
    }
    const meta = hello.agentCapabilities?._meta
    expect(meta?.[CHILD_UPDATES] === true, `${CHILD_UPDATES} is not offered`, meta)
  })
}

async function listChildren(run) {
  const answer = byMarker({
    LAUNCH: script([
      call('subagent', { agent: 'general', description: 'Look around', prompt: 'CHILD-TASK' })
    ])
  })
  await withOpenCode(run, { answer }, async ({ client, open, prompt, sessionId, updates }) => {
    await prompt('LAUNCH')
    const childId = metadataOf(toolCall(updates(), 'subagent')).sessionID
    const { sessions } = await client.request('session/list', { cwd: open.cwd })
    const root = sessions.find((each) => each.sessionId === sessionId)
    const child = sessions.find((each) => each.sessionId === childId)
    expect(root && child, 'the list lacks the session or its child', sessions)
    expect(!root._meta?.[CHILD], 'the root session is marked as a child', root)
    const mark = child._meta?.[CHILD]
    expect(mark?.id === childId && mark.parentID === sessionId, 'the child is not marked', child)
  })
}

async function forkAndDelete(run) {
  await withOpenCode(run, {}, async ({ client, model, open, prompt, promptIn, sessionId }) => {
    await prompt('BEFORE-FORK')
    const fork = await client.request('session/fork', { ...open, sessionId })
    expect(fork.sessionId && fork.sessionId !== sessionId, 'the fork has no ID of its own', fork)
    await promptIn(fork.sessionId, 'AFTER-FORK')
    const seen = model.requests.find((request) => request.last.includes('AFTER-FORK'))
    expect(seen?.all.includes('BEFORE-FORK'), 'the fork lacks the history', seen?.all)

    const listed = async () =>
      (await client.request('session/list', { cwd: open.cwd })).sessions.map(
        (each) => each.sessionId
      )
    expect((await listed()).includes(fork.sessionId), 'the fork is not listed')
    await client.request('session/delete', { sessionId: fork.sessionId })
    const left = await listed()
    expect(!left.includes(fork.sessionId), 'the deleted session is listed', left)
    expect(left.includes(sessionId), 'the source of the fork is gone', left)
  })
}

async function notFound(run) {
  await withOpenCode(run, {}, async ({ client, open, prompt, sessionId }) => {
    await prompt('hello')
    await client.request('session/delete', { sessionId })
    for (const method of ['session/resume', 'session/load']) {
      const { error } = await client.ask(method, { ...open, sessionId })
      expect(
        error?.code === -32602 && /session not found/i.test(error.message),
        `${method} did not answer -32602 session not found`,
        error
      )
    }
  })
}

async function authError(run) {
  const answer = () =>
    fail(401, {
      message: 'Incorrect API key provided',
      type: 'invalid_request_error',
      code: 'invalid_api_key'
    })
  await withOpenCode(run, { answer }, async ({ tryPrompt }) => {
    const { error, result } = await tryPrompt('hello')
    expect(error?.code === -32000, 'a 401 did not give -32000', error ?? result)
  })
}

async function commandError(run) {
  await withOpenCode(run, {}, async ({ tryPrompt }) => {
    const { error, result } = await tryPrompt('/goal resume')
    expect(error?.data?.service === 'command', 'data.service is not "command"', error ?? result)
  })
}

const setOption = (client, sessionId, configId, value) =>
  client.request('session/set_config_option', { sessionId, configId, value })

async function effortReset(run) {
  const variants = [{ id: 'low' }, { id: 'high' }]
  const models = { main: mockModel('Main', { variants }), other: mockModel('Other', { variants }) }
  await withOpenCode(run, { models }, async ({ client, sessionId }) => {
    const raised = optionOf(await setOption(client, sessionId, 'effort', 'high'), 'effort')
    expect(raised?.currentValue === 'high', 'the effort was not set', raised)
    const changed = await setOption(client, sessionId, 'model', 'mock/other')
    expect(optionOf(changed, 'model')?.currentValue === 'mock/other', 'the model stayed', changed)
    const effort = optionOf(changed, 'effort')
    expect(
      effort?.options.some((each) => each.value === 'high'),
      'the other model lacks the effort',
      effort
    )
    expect(effort.currentValue === 'default', 'the effort was not reset', effort)
  })
}

async function modes(run) {
  await withOpenCode(run, {}, async ({ client, open, prompt, session, sessionId }) => {
    const option = optionOf(session, 'mode')
    expect(option?.category === 'mode', 'no mode option', session.configOptions)
    const values = option.options.map((each) => each.value)
    const legacy = session.modes?.availableModes.map((each) => each.id)
    expect(values.includes('plan'), 'plan is not offered', values)
    expect(JSON.stringify(values) === JSON.stringify(legacy), 'the two lists differ', {
      values,
      legacy
    })
    expect(session.modes.currentModeId === option.currentValue, 'the two values differ', session)

    // A session that was never prompted is gone after a close.
    await prompt('hello')
    const reopen = async () => {
      await client.request('session/close', { sessionId })
      return client.request('session/resume', { ...open, sessionId })
    }
    const set = await setOption(client, sessionId, 'mode', 'plan')
    expect(optionOf(set, 'mode')?.currentValue === 'plan', 'the mode option was not set', set)
    const planned = await reopen()
    expect(planned.modes?.currentModeId === 'plan', 'legacy modes missed the option', planned)

    await client.request('session/set_mode', { sessionId, modeId: 'build' })
    const built = await reopen()
    expect(optionOf(built, 'mode')?.currentValue === 'build', 'the option missed set_mode', built)
    expect(built.modes?.currentModeId === 'build', 'set_mode did not apply', built)
  })
}

export const sessionCases = [
  { name: 'initialize names OpenCode 2.x and offers the extensions', check: initialize },
  { name: 'session/list marks child sessions', check: listChildren },
  { name: 'session/fork copies a session and session/delete removes it', check: forkAndDelete },
  { name: 'a missing session gives -32602 session not found', check: notFound },
  { name: 'a refused login gives -32000', check: authError },
  { name: 'a command error has data.service "command"', check: commandError },
  { name: 'a model change resets the effort', check: effortReset },
  { name: 'the mode option and legacy modes are one setting', check: modes }
]
