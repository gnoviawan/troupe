// Asks the real Claude adapter whether the rules of a member's chat hold
// (src-tauri/src/acp/manager/ask_rules.rs). The model is a script on localhost,
// the home folder is empty but for the files of the case, and no login is used.
//
//   node scripts/ci/claude-asks-first/run.mjs <adapter> <work directory>
//
// For CI only: the adapter runs commands on the machine.
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { Agent } from './agent.mjs'
import { cases, unchanged } from './cases.mjs'
import { promptFor, startFakeModel } from './fake-model.mjs'

const [adapter, work] = process.argv.slice(2)
if (!process.env.CI || !adapter || !work) {
  console.error('usage, in CI only: run.mjs <adapter> <work directory>')
  process.exit(2)
}

const root = new URL('../../../', import.meta.url)
const readJson = (path) => JSON.parse(readFileSync(new URL(path, root), 'utf8'))
const pinned = readJson('src-tauri/src/acp/manager/ask_rules_options.json')
const agents = readJson('src/renderer/assets/agent-icons/acp/agents.json')
const { version } = agents.find((agent) => agent.id === 'claude-acp')

let runs = 0
const allowsTimers = { settings: { permissions: { allow: ['CronCreate'] } } }

function makePlace(test) {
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

/** One turn that makes `call`, and what the model saw of it. */
async function make({ agent, model, sessionId }, call) {
  const id = `toolu_${runs}_${model.calls.size}`
  await agent.request('session/prompt', {
    sessionId,
    prompt: [{ type: 'text', text: promptFor({ id, ...call }) }]
  })
  const made = model.calls.get(id)
  if (!made) throw new Error('the model was not asked')
  return made
}

/** Whether `test` is about this call. Another one only leads to it, and may run. */
const isMeasured = (test, toolCall) => !test.asksFor || toolCall.toolCallId === test.asksFor

/** Makes the call of `test`, and says what came of it. */
async function turn(context) {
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
    return {
      asked:
        !actedFirst && agent.asked.slice(before).some(({ toolCall }) => isMeasured(test, toolCall)),
      ran: test.leavesNoFile ? undefined : existsSync(place.marker),
      leftSandbox: existsSync(place.outside),
      updates: agent.updates.filter((update) => !update.includes('"available_commands_update"')),
      result: JSON.stringify(call.result.content).slice(0, 400)
    }
  }
  throw new Error('the agent never offered the tool')
}

const wake = { id: 'timer', tool: 'Bash', input: { command: 'true' } }

async function setTimer(context, durable) {
  const input = { cron: '* * * * *', prompt: promptFor(wake), recurring: true, durable }
  const { result } = await make(context, { tool: 'CronCreate', input })
  if (!result || result.is_error) throw new Error(`no timer: ${JSON.stringify(result)}`)
  const saved = existsSync(join(context.place.project, '.claude', 'scheduled_tasks.json'))
  if (saved !== durable) throw new Error(`the timer is ${saved ? '' : 'not '}in the file`)
}

/** Whether a timer goes off within three minutes. */
async function timerFires({ model }) {
  for (let waited = 0; waited < 180; waited++) {
    if (model.calls.has(wake.id)) return true
    await sleep(1000)
  }
  return false
}

/** A timer of this session, which then goes on with `rules`. */
async function timerOfSession(rules) {
  return run(allowsTimers, undefined, async (context) => {
    await setTimer(context, false)
    // Without rules nothing changes, and the session goes on as it is.
    await context.reopen(rules)
    return timerFires(context)
  })
}

/** A saved timer of an earlier session in the folder of a new one with `rules`. */
async function savedTimer(rules) {
  const place = makePlace(allowsTimers)
  const set = await run(allowsTimers, undefined, (context) => setTimer(context, true), place)
  if (set?.error) return set
  const probe = async (context) => {
    await make(context, { tool: 'Bash', input: { command: 'true' } })
    return timerFires(context)
  }
  return run(allowsTimers, rules, probe, place)
}

async function run(test, rules, probe = turn, place = makePlace(test)) {
  const model = await startFakeModel()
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
  try {
    const { agentInfo } = await agent.request('initialize', {
      protocolVersion: 1,
      clientCapabilities: {}
    })
    if (agentInfo.version !== version) {
      throw new Error(`the adapter is ${agentInfo.version}, not ${version}`)
    }
    const open = { cwd: place.project, mcpServers: [] }
    const { sessionId } = await agent.request('session/new', {
      ...open,
      _meta: metaWith(test.reopens ? undefined : rules)
    })
    const reopen = (withRules) =>
      agent.request('session/resume', { ...open, sessionId, _meta: metaWith(withRules) })
    const context = { agent, model, place, sessionId, test, reopen }
    // The host sets the mode of a member's chat too. Claude itself may start in
    // `auto`, where it judges its own calls.
    await agent.request('session/set_mode', { sessionId, modeId: test.mode ?? 'default' })
    if (test.reopens && rules) {
      // Settles the session: an empty one has nothing to resume.
      const first = { ...test, call: () => ({ tool: 'Bash', input: { command: 'true' } }) }
      await turn({ ...context, test: first })
      if (agent.asked.length > 0) throw new Error('the session asked before it had the rules')
      await reopen(rules)
    }
    const got = await probe(context)
    // A request that comes from there says nothing about the rules.
    if (agent.updates.some((update) => update.includes('Auto mode'))) {
      throw new Error('the session is in the mode auto')
    }
    return got
  } catch (error) {
    return { error: `${error.message}\n${agent.stderr}` }
  } finally {
    agent.stop()
    model.close()
  }
}

const rows = []
function record(name, ok, got) {
  rows.push(`| ${name} | ${ok ? 'yes' : '**NO**'} |`)
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}`)
  if (!ok) console.log(typeof got === 'string' ? got : JSON.stringify(got, null, 2).slice(0, 8000))
  if (!ok) process.exitCode = 1
}

for (const test of cases) {
  const without = await run(test)
  const unapproved = !without.error && (test.leavesNoFile ? !without.asked : without.ran)
  if (test.mayAskAnyway && !unapproved && without.asked) {
    rows.push(`| ${test.name}: needs a yes in an ordinary chat too | shows nothing |`)
    console.log(`n/a  ${test.name}: needs a yes in an ordinary chat too`)
  } else {
    record(
      `${test.name}: runs without a yes in an ordinary chat`,
      unapproved,
      without.error ?? without
    )
  }
  const rules = await run(test, test.rules ?? 'all')
  record(
    `${test.name}: asks first with the rules`,
    !rules.error && rules.asked && !rules.ran,
    rules.error ?? rules
  )
}
for (const test of unchanged) {
  const got = await run(test, test.rules)
  record(test.name, !got.error && test.expect(got), got.error ?? got)
}

for (const tool of ['CronCreate', 'ScheduleWakeup']) {
  for (const rules of [undefined, ...Object.keys(pinned)]) {
    const probe = async (context) => (await make(context, { tool, input: {} })).offered
    const got = await run({}, rules, probe)
    record(
      `${tool}: ${rules ? `gone with "${rules}"` : 'there in an ordinary chat'}`,
      got === !rules,
      got
    )
  }
}
const timers = [
  ['a timer of the session', timerOfSession],
  ['a saved timer of an earlier session', savedTimer]
].flatMap(([name, goesOff]) =>
  [undefined, 'noTimers'].map(async (rules) => {
    const what = rules ? 'stays quiet in a chat of a member' : 'goes off in an ordinary chat'
    return { name: `${name} ${what}`, expected: !rules, got: await goesOff(rules) }
  })
)
for (const { name, expected, got } of await Promise.all(timers)) {
  record(name, got === expected, got)
}

if (process.env.GITHUB_STEP_SUMMARY) {
  const table = [`Claude adapter ${version}`, '', '| Case | Holds |', '| --- | --- |', ...rows]
  appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${table.join('\n')}\n`)
}
process.exit()
