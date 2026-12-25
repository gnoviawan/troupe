// One session of the real adapter in a folder of its own, and one call in it.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { Agent } from './agent.mjs'
import { promptFor, startFakeModel } from './fake-model.mjs'

const [adapter, work, newest] = process.argv.slice(2)
if (!process.env.CI || !adapter || !work) {
  console.error('usage, in CI only: run.mjs <adapter> <work directory> [version]')
  process.exit(2)
}

const root = new URL('../../../', import.meta.url)
const readJson = (path) => JSON.parse(readFileSync(new URL(path, root), 'utf8'))
/** The settings the host sends for each kind of chat. */
export const pinned = readJson('src-tauri/src/acp/manager/ask_rules_options.json')
/** What the host says it can do. */
const clientCapabilities = readJson('src-tauri/src/acp/manager/ask_rules_capabilities.json')
const agents = readJson('src/renderer/assets/agent-icons/acp/agents.json')
/** The version that has to run: the one the app installs, unless told otherwise. */
export const version = newest ?? agents.find((agent) => agent.id === 'claude-acp').version

let runs = 0

export function makePlace(test) {
  const base = join(work, `run-${++runs}`)
  const place = {
    home: join(base, 'home'),
    project: join(base, 'project'),
    temp: join(base, 'temp'),
    marker: join(base, 'project', 'marker'),
    outside: join(base, 'outside')
  }
  mkdirSync(join(place.home, '.claude'), { recursive: true })
  mkdirSync(join(place.project, '.claude'), { recursive: true })
  mkdirSync(place.temp)
  const put = (path, value) => value && writeFileSync(path, JSON.stringify(value))
  put(join(place.home, '.claude', 'settings.json'), test.settings)
  put(join(place.project, '.claude', 'settings.local.json'), test.projectSettings)
  put(join(place.home, '.claude.json'), test.apps && { mcpServers: test.apps })
  if (test.helper) {
    mkdirSync(join(place.home, '.claude', 'agents'))
    writeFileSync(join(place.home, '.claude', 'agents', 'helper.md'), test.helper)
  }
  return place
}

const metaWith = (rules) => ({
  claudeCode: {
    options: { thinking: { type: 'adaptive', display: 'summarized' }, ...(rules && pinned[rules]) }
  }
})

let made = 0

/** One turn that makes `call`, and what the model saw of it. */
export async function make({ agent, model, sessionId }, call) {
  const id = `toolu_${++made}`
  await agent.request('session/prompt', {
    sessionId,
    prompt: [{ type: 'text', text: promptFor({ id, ...call }) }]
  })
  const seen = model.calls.get(id)
  if (!seen) throw new Error('the model was not asked')
  return seen
}

/** Whether `test` is about this call. Another one only leads to it, and may run. */
const isMeasured = (test, toolCall) => !test.asksFor || toolCall.toolCallId === test.asksFor

/**
 * What Claude says when it wanted to judge a call in the mode `auto` and could
 * not, which it never can here: in the chat, or in the request itself.
 */
const COULD_NOT_JUDGE = /auto mode(.s check)? (can.t|cannot|couldn.t|could not|had no|gave no)/i

/** Makes the call of `test`, and says what came of it. */
export async function turn(context) {
  const { agent, place, test } = context
  // An app of the user may still be starting: then the tool is not there yet.
  for (let attempt = 0; attempt < 20; attempt++) {
    const before = agent.asked.length
    let actedFirst = false
    agent.onAsk = () => {
      actedFirst ||= existsSync(place.marker)
    }
    const call = await make(context, test.call(place))
    if (!call.offered) {
      await sleep(1000)
      continue
    }
    if (!call.result) throw new Error('the call has no result')
    const requests = agent.asked.slice(before)
    return {
      asked: !actedFirst && requests.some(({ toolCall }) => isMeasured(test, toolCall)),
      ran: test.leavesNoFile ? undefined : existsSync(place.marker),
      leftSandbox: existsSync(place.outside),
      // Claude then asks because of that, and not because of the rules.
      judged: [...agent.updates, JSON.stringify(agent.asked)].some((text) =>
        COULD_NOT_JUDGE.test(text)
      ),
      requests,
      updates: agent.updates.filter((update) => !update.includes('"available_commands_update"')),
      result: JSON.stringify(call.result.content).slice(0, 400)
    }
  }
  throw new Error('the agent never offered the tool')
}

/** A new process of the adapter in `place`. */
async function start(test, place, model) {
  const agent = new Agent(
    adapter,
    {
      PATH: process.env.PATH,
      LANG: 'C.UTF-8',
      SHELL: '/bin/bash',
      HOME: place.home,
      TMPDIR: place.temp,
      ANTHROPIC_BASE_URL: model.url,
      ANTHROPIC_API_KEY: 'no-key',
      CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
      DISABLE_AUTOUPDATER: '1',
      ENABLE_TOOL_SEARCH: 'false'
    },
    place.project
  )
  agent.allows = (toolCall) => test.allows || !isMeasured(test, toolCall)
  const { agentInfo } = await agent.request('initialize', {
    protocolVersion: 1,
    clientCapabilities,
    clientInfo: { name: 'troupe', title: 'Troupe', version: '0.0.0' }
  })
  if (agentInfo.version !== version) {
    agent.stop()
    throw new Error(`the adapter is ${agentInfo.version}, not ${version}`)
  }
  return agent
}

const settles = { tool: 'Bash', input: { command: 'true' } }

/**
 * Opens a session with `rules` and answers `probe`. `test.reopens` opens it
 * without them and has the host reopen it; `test.enters` names the request
 * that brings a session of an earlier process back.
 */
export async function run(test, rules, probe = turn, place = makePlace(test)) {
  const model = await startFakeModel()
  let agent
  try {
    agent = await start(test, place, model)
    const open = { cwd: place.project, mcpServers: [] }
    const isLater = test.reopens || test.enters
    const { sessionId } = await agent.request('session/new', {
      ...open,
      _meta: metaWith(isLater ? undefined : rules)
    })
    // The host sets the mode of a member's chat too. Claude itself may start in
    // `auto`, where it judges its own calls.
    const setMode = () =>
      agent.request('session/set_mode', { sessionId, modeId: test.mode ?? 'default' })
    const reopen = async (withRules, method = 'session/resume') => {
      const began = performance.now()
      await agent.request(method, { ...open, sessionId, _meta: metaWith(withRules) })
      const ms = Math.round(performance.now() - began)
      await setMode()
      return ms
    }
    await setMode()
    const context = () => ({ agent, model, place, sessionId, test, reopen })
    if (isLater) {
      // Settles the session: an empty one has nothing to resume.
      await make(context(), settles)
      if (agent.asked.length > 0) throw new Error('the session asked before it had the rules')
    }
    if (test.enters) {
      await agent.leave()
      agent = await start(test, place, model)
      await reopen(rules, test.enters)
    } else if (test.reopens && rules) {
      await reopen(rules)
    }
    return await probe(context())
  } catch (error) {
    return { error: `${error.message}\n${agent?.stderr ?? ''}` }
  } finally {
    agent?.stop()
    model.close()
  }
}
