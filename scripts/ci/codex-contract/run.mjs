// Asks the real Codex adapter whether it still speaks as Troupe expects
// (src-tauri/src/acp/manager/codex_contract.json). The model is a script on
// localhost, each case has an empty home folder, and no login is used.
//
//   node scripts/ci/codex-contract/run.mjs <adapter> <work directory> [version]
import { appendFileSync, chmodSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { Agent } from './agent.mjs'
import { cases } from './cases.mjs'
import { startFakeModel } from './fake-model.mjs'

const [adapter, work, newest] = process.argv.slice(2)
if (!adapter || !work) {
  console.error('usage: run.mjs <adapter> <work directory> [version]')
  process.exit(2)
}

const root = new URL('../../../', import.meta.url)
const readJson = (path) => JSON.parse(readFileSync(new URL(path, root), 'utf8'))
const contract = readJson('src-tauri/src/acp/manager/codex_contract.json')
const capabilities = readJson('src-tauri/src/acp/manager/ask_rules_capabilities.json')
const agents = readJson('src/renderer/assets/agent-icons/acp/agents.json')
const version = newest ?? agents.find((agent) => agent.id === 'codex-acp').version
const appFile = fileURLToPath(new URL('./fake-app.mjs', import.meta.url))

async function run(test, index) {
  const base = resolve(work, `run-${index}`)
  const place = {
    home: join(base, 'home'),
    codex: join(base, 'codex'),
    project: join(base, 'project'),
    bin: join(base, 'bin')
  }
  for (const dir of Object.values(place)) mkdirSync(dir, { recursive: true })
  // No browser opens.
  for (const name of ['xdg-open', 'open']) {
    writeFileSync(join(place.bin, name), '#!/bin/sh\nexit 0\n')
    chmodSync(join(place.bin, name), 0o755)
  }
  const model = await startFakeModel()
  const started = []
  const provider = {
    name: 'Mock',
    base_url: model.url,
    wire_api: 'responses',
    request_max_retries: 0,
    stream_max_retries: 0
  }
  const context = {
    contract,
    capabilities,
    model,
    place,
    appFile,
    app: (name) => ({ name, command: process.execPath, args: [appFile], env: [] }),
    async start({ caps = capabilities, env = {}, config = {}, toml, bare, provider: chosen } = {}) {
      if (toml) writeFileSync(join(place.codex, 'config.toml'), `${toml}\n`)
      const settings = {
        ...contract.config,
        model: 'gpt-5.5',
        model_reasoning_effort: 'low',
        web_search: 'disabled',
        ...(!bare && {
          model_provider: chosen ?? 'mock',
          model_providers: { mock: provider, other: provider }
        }),
        ...config
      }
      const agent = new Agent(
        resolve(adapter),
        {
          PATH: `${place.bin}:${process.env.PATH}`,
          HOME: place.home,
          CODEX_HOME: place.codex,
          CODEX_CONFIG: JSON.stringify(settings),
          ...env
        },
        place.project
      )
      started.push(agent)
      const init = await agent.request('initialize', {
        protocolVersion: 1,
        clientCapabilities: caps,
        clientInfo: { name: 'troupe', title: 'Troupe', version: '0.0.0' }
      })
      assert(init.agentInfo?.version === version, `runs ${init.agentInfo?.version}, not ${version}`)
      return { agent, init }
    },
    open(agent, { _meta, ...rest } = {}) {
      return agent.request('session/new', {
        cwd: place.project,
        mcpServers: [],
        ...rest,
        _meta: { mcpStartupAwaitTimeoutMs: 10_000, ..._meta }
      })
    }
  }
  try {
    await test(context)
    return null
  } catch (error) {
    return error.stack ?? String(error)
  } finally {
    await Promise.all(started.map((agent) => agent.stop()))
    model.close()
  }
}

function assert(holds, message) {
  if (!holds) throw new Error(message)
}

const rows = []
const queue = Object.entries(cases).entries()
async function worker() {
  for (const [index, [name, test]] of queue) {
    const error = await run(test, index)
    rows[index] = `| ${name} | ${error ? '**NO**' : 'yes'} |`
    console.log(`${error ? 'FAIL' : 'ok  '} ${name}`)
    if (error) {
      console.log(error.slice(0, 6000))
      process.exitCode = 1
    }
  }
}
// Sign-in uses a fixed port, and only one case signs in.
await Promise.all([worker(), worker(), worker()])

if (process.env.GITHUB_STEP_SUMMARY) {
  const table = [`Codex adapter ${version}`, '', '| Case | Holds |', '| --- | --- |', ...rows]
  appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${table.join('\n')}\n`)
}
process.exit()
