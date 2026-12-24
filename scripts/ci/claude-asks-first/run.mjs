// Asks the real Claude adapter whether the ask rules of a member's chat hold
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
  return place
}

const metaWith = (rules) => ({
  claudeCode: {
    options: { thinking: { type: 'adaptive', display: 'summarized' }, ...(rules && pinned[rules]) }
  }
})

/** One turn that makes the call of `test`, and what came of it. */
async function turn({ agent, model, place, sessionId, test }) {
  // An app of the user may still be starting: then the tool is not there yet.
  for (let attempt = 0; attempt < 20; attempt++) {
    const id = `toolu_${runs}_${attempt}_${model.calls.size}`
    const before = agent.asked.length
    let actedFirst = false
    agent.onAsk = () => {
      actedFirst ||= existsSync(place.marker)
    }
    await agent.request('session/prompt', {
      sessionId,
      prompt: [{ type: 'text', text: promptFor({ id, ...test.call(place) }) }]
    })
    const call = model.calls.get(id)
    if (!call) throw new Error('the model was not asked')
    if (!call.offered) {
      await sleep(1000)
      continue
    }
    if (!call.result) throw new Error('the call has no result')
    return {
      asked: agent.asked.length > before && !actedFirst,
      ran: test.leavesNoFile ? undefined : existsSync(place.marker),
      leftSandbox: existsSync(place.outside),
      result: JSON.stringify(call.result.content).slice(0, 400)
    }
  }
  throw new Error('the agent never offered the tool')
}

async function run(test, rules) {
  const place = makePlace(test)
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
  agent.allows = test.allows ?? false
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
    const context = { agent, model, place, sessionId, test }
    if (test.mode) await agent.request('session/set_mode', { sessionId, modeId: test.mode })
    if (test.reopens && rules) {
      // Settles the session: an empty one has nothing to resume.
      const first = { ...test, call: () => ({ tool: 'Bash', input: { command: 'true' } }) }
      await turn({ ...context, test: first })
      if (agent.asked.length > 0) throw new Error('the session asked before it had the rules')
      await agent.request('session/resume', { ...open, sessionId, _meta: metaWith(rules) })
    }
    return await turn(context)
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
  if (!ok) console.log(typeof got === 'string' ? got : JSON.stringify(got, null, 2))
  if (!ok) process.exitCode = 1
}

for (const test of cases) {
  const without = await run(test)
  record(
    `${test.name}: runs unasked in an ordinary chat`,
    !without.error && !without.asked && without.ran !== false,
    without.error ?? without
  )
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

if (process.env.GITHUB_STEP_SUMMARY) {
  const table = [`Claude adapter ${version}`, '', '| Case | Holds |', '| --- | --- |', ...rows]
  appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${table.join('\n')}\n`)
}
process.exit()
