/**
 * Repro for #2971: under Rune desktop (`troupe-server --desktop`, a host-local
 * client) an agent's `comu_*` tools, its `browser` navigate, and a pane's
 * `browser_tab_attach` must work.
 *
 * Usage: bun tools/repro-2971/repro.ts <troupe-server binary> [scratch dir]
 *        (or TROUPE_SERVER_BIN=<binary>)
 *
 * Starts an isolated server in a fresh state dir (never the live app's), runs
 * a fake ACP agent that calls `comu_list_windows` and `browser` navigate
 * through the host's own `troupe` MCP server, attaches to the agent tab like
 * Rune does, prints a verdict and exits nonzero when any of the three fail.
 */

import { spawn, spawnSync } from 'node:child_process'
import { randomBytes, randomUUID } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, openSync, readFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

type Json = any // wire JSON, read field by field below

const bin = resolve(process.argv[2] ?? process.env.TROUPE_SERVER_BIN ?? '')
if (!process.argv[2] && !process.env.TROUPE_SERVER_BIN) {
  console.error('usage: bun tools/repro-2971/repro.ts <troupe-server binary> [scratch dir]')
  process.exit(2)
}
const scratch = resolve(process.argv[3] ?? join(tmpdir(), 'repro-2971'))
mkdirSync(scratch, { recursive: true })
const run = mkdtempSync(join(scratch, 'run-'))
const state = join(run, 'state')
const project = join(run, 'project')
mkdirSync(project, { recursive: true })
const PROTOCOL = Number(process.env.REPRO_WS_PROTOCOL ?? 7)
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))
const step = (s: string) => console.log(`[repro] ${s}`)

function freePort(): Promise<number> {
  return new Promise((ok) => {
    const s = createServer().listen(0, '127.0.0.1', () => {
      const port = (s.address() as { port: number }).port
      s.close(() => ok(port))
    })
  })
}

// A local page for the agent to open (loopback is auto-granted for agents).
const fixture = Bun.serve({
  hostname: '127.0.0.1',
  port: 0,
  fetch: () =>
    new Response('<title>repro-2971</title><h1>repro-2971</h1>', {
      headers: { 'content-type': 'text/html' }
    })
})
const pageUrl = `http://127.0.0.1:${fixture.port}/`

const port = await freePort()
const base = `http://127.0.0.1:${port}`
const token = randomBytes(24).toString('hex')
// The child inherits no TROUPE_*/TERMUL_* variable: one could point the
// server at the live app's files.
const env: Record<string, string> = {}
for (const [k, v] of Object.entries(process.env))
  if (v !== undefined && !/^(TROUPE|TERMUL)_/i.test(k)) env[k] = v
env.TROUPE_WEB_AUTH_TOKEN = token
env.RUST_LOG = process.env.RUST_LOG ?? 'info'
const serverLog = join(run, 'server.log')
const logFd = openSync(serverLog, 'a')
const args = [
  '--desktop',
  '--parent-pid',
  String(process.pid),
  '--host',
  '127.0.0.1',
  '--port',
  String(port),
  '--state-dir',
  state,
  '--sessions-dir',
  join(state, 'acp-sessions'),
  '--projects-file',
  join(state, 'projects.json'),
  '--store-file',
  join(state, 'store.json')
]
step(`server: ${bin} ${args.join(' ')}`)
step(`run dir: ${run}`)
const server = spawn(bin, args, { env, stdio: ['ignore', logFd, logFd], windowsHide: true })
let serverExit = ''
server.on('exit', (code, sig) => (serverExit = `server exited code=${code} signal=${sig}`))

function stopServer(): void {
  if (server.exitCode !== null || !server.pid) return
  // The tree: the server's agent, MCP child and browser go with it.
  if (process.platform === 'win32')
    spawnSync('taskkill', ['/PID', String(server.pid), '/T', '/F'], { stdio: 'ignore' })
  else server.kill('SIGKILL')
}

const verdict: Record<'comu' | 'navigate' | 'attach', { ok: boolean; text: string }> = {
  comu: { ok: false, text: 'not reached' },
  navigate: { ok: false, text: 'not reached' },
  attach: { ok: false, text: 'not reached' }
}

function toolText(result: Json): string {
  if (!result) return 'no result'
  if (result.rpcError)
    return `rpc error: ${result.rpcError.message ?? JSON.stringify(result.rpcError)}`
  const refusal = result.structuredContent?.refusal ?? result.structuredContent
  if (refusal?.code && refusal?.message) return `${refusal.code}: ${refusal.message}`
  const text = (result.content ?? [])
    .filter((c: Json) => c.type === 'text')
    .map((c: Json) => c.text)
    .join('\n')
  return text || JSON.stringify(result.structuredContent ?? result).slice(0, 400)
}

/** Window count and app names only (never titles). */
function summarizeWindows(result: Json): string {
  const blobs = [
    result.structuredContent,
    ...(result.content ?? [])
      .filter((c: Json) => c.type === 'text')
      .map((c: Json) => {
        try {
          return JSON.parse(c.text)
        } catch {
          return null
        }
      })
  ]
  for (const blob of blobs) {
    const list = Array.isArray(blob) ? blob : blob?.windows
    if (!Array.isArray(list)) continue
    const apps = [
      ...new Set(
        list.map(
          (w: Json) =>
            w.app_name ?? w.appName ?? w.owner_name ?? w.ownerName ?? w.process_name ?? w.app ?? '?'
        )
      )
    ]
    return `ok: ${list.length} windows; apps: ${apps.join(', ')}`
  }
  return `ok (unparsed reply, ${toolText(result).length} chars)`
}

async function main(): Promise<void> {
  // 1. Server up, host-local credential written.
  const deadline = Date.now() + 60_000
  for (;;) {
    if (serverExit) throw new Error(`step 1 (start server): ${serverExit}; see ${serverLog}`)
    const healthy = await fetch(`${base}/health`).then(
      (r) => r.ok,
      () => false
    )
    if (healthy && existsSync(join(state, 'host-local.token'))) break
    if (Date.now() > deadline)
      throw new Error('step 1 (start server): no /health or host-local.token within 60s')
    await sleep(250)
  }
  const hostLocalToken = readFileSync(join(state, 'host-local.token'), 'utf8').trim()
  step('server healthy, host-local.token present')

  // 2. Project.
  const projectId = 'repro-2971'
  const res = await fetch(`${base}/projects`, {
    method: 'POST',
    headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json' },
    body: JSON.stringify({ id: projectId, name: 'repro-2971', path: project, color: 'blue' })
  })
  if (!res.ok) throw new Error(`step 2 (POST /projects): ${res.status} ${await res.text()}`)

  // 3. /ws as the Rune desktop (host-local).
  const ws = new WebSocket(`${base.replace('http', 'ws')}/ws`)
  const pending = new Map<string, (f: Json) => void>()
  const onEvent: Array<(e: Json) => void> = []
  ws.onmessage = (m) => {
    const f = JSON.parse(String(m.data))
    if (f.ok !== undefined && pending.has(f.id)) {
      pending.get(f.id)!(f)
      pending.delete(f.id)
    } else if (f.type === 'events') {
      for (const e of f.events) for (const h of onEvent) h(e)
    } else if (f.sid !== undefined && f.payload !== undefined) {
      for (const h of onEvent) h(f)
    }
  }
  await new Promise((ok, fail) => {
    ws.onopen = ok
    ws.onerror = () => fail(new Error('step 3 (/ws connect) failed'))
  })
  const call = (type: string, payload: Json, timeoutMs = 120_000): Promise<Json> => {
    // send_prompt's command_id must equal its turnId.
    const id = payload?.turnId ?? randomUUID()
    return new Promise((ok) => {
      const t = setTimeout(
        () => ok({ ok: false, err: { code: 'timeout', message: `${type} timed out` } }),
        timeoutMs
      )
      pending.set(id, (f) => {
        clearTimeout(t)
        ok(f)
      })
      // A mutating request carries a command_id (resend dedupe); reads ignore it.
      ws.send(
        JSON.stringify(
          type === 'authenticate' ? { id, type, payload } : { id, type, payload, command_id: id }
        )
      )
    })
  }
  const must = async (stepName: string, type: string, payload: Json) => {
    const f = await call(type, payload)
    if (!f.ok) throw new Error(`${stepName} (${type}): ${f.err?.code}: ${f.err?.message}`)
    return f.payload
  }
  await must('step 3', 'authenticate', {
    token,
    hostLocalToken,
    protocolVersion: PROTOCOL,
    deviceId: 'repro-2971-desktop',
    clientInstanceId: 'repro-2971'
  })
  step('authenticated with the host-local credential')

  // 4. Fake agent seeded like tests/e2e/helpers.ts, then spawned.
  const agent = {
    id: 'repro-2971',
    templateId: 'repro-2971',
    configId: 'repro-2971',
    name: 'Repro 2971',
    command: process.execPath,
    args: [join(import.meta.dir, 'fake-agent.ts')],
    env: {
      REPRO_AGENT_LOG: join(run, 'agent.log'),
      REPRO_RESULTS: join(run, 'agent-results.json'),
      REPRO_URL: pageUrl
    },
    allowTerminal: false
  }
  const current = await must('step 4', 'store_read', { key: 'shared/lww/acp/agents' })
  await must('step 4', 'store_write', {
    key: 'shared/lww/acp/agents',
    value: { _version: 1, data: [agent] },
    baseRevision: current?.revision ?? 0
  })
  const { id: _id, templateId: _t, ...config } = agent
  const spawned = await must('step 4', 'spawn_agent', { config, projectId })
  const agentId = spawned.agentId
  const created = await must('step 5', 'create_session', {
    agentId,
    cwd: project,
    projectId,
    mcpServers: []
  })
  const sessionId = created.sessionId
  await must('step 5', 'subscribe', { sessionId })
  step(`chat ${sessionId} on agent ${agentId}, subscribed`)

  // 6. Attach to the agent tab the moment it is announced, as Rune does.
  let attachDone: Promise<void> | null = null
  let announced: () => void = () => {}
  const opened = new Promise<void>((ok) => {
    announced = ok
  })
  onEvent.push((e) => {
    if (!/browser_agent_tab$/.test(e.type) || e.payload?.action !== 'open' || attachDone) return
    step(`acp:browser_agent_tab open ${e.payload.tabId}`)
    attachDone = call('browser_tab_attach', {
      tabId: e.payload.tabId,
      sessionId: e.payload.sessionId ?? sessionId,
      projectId
    }).then((f) => {
      verdict.attach = f.ok
        ? { ok: true, text: `ok${f.payload?.tab ? ' (tab view returned)' : ''}` }
        : { ok: false, text: `${f.err?.code}: ${f.err?.message}` }
    })
    announced()
  })

  // 7. The turn.
  const turn = await call(
    'send_prompt',
    { agentId, sessionId, text: 'repro #2971', turnId: randomUUID() },
    180_000
  )
  if (!turn.ok) throw new Error(`step 7 (send_prompt): ${turn.err?.code}: ${turn.err?.message}`)
  step(`send_prompt reply: ${JSON.stringify(turn.payload)}`)
  // The host forwards session events on another task than replies, so the
  // open event can land after the turn's reply.
  await Promise.race([opened, Bun.sleep(10_000)])
  if (attachDone) await attachDone
  else
    verdict.attach.text = 'not attempted: no acp:browser_agent_tab "open" event reached the client'

  const resultsFile = join(run, 'agent-results.json')
  if (!existsSync(resultsFile))
    throw new Error(
      `step 7 (agent turn): the agent wrote no results; see ${join(run, 'agent.log')}`
    )
  const results = JSON.parse(readFileSync(resultsFile, 'utf8'))
  if (results.error) throw new Error(`step 7 (agent turn): ${results.error}`)
  step(`troupe MCP tools/list: ${JSON.stringify(results.tools)}`)
  const comu = results.comu_list_windows
  verdict.comu =
    comu && !comu.isError && !comu.rpcError
      ? { ok: true, text: summarizeWindows(comu) }
      : { ok: false, text: toolText(comu) }
  const nav = results.browser
  verdict.navigate =
    nav && !nav.isError && !nav.rpcError
      ? { ok: true, text: `ok: ${toolText(nav).slice(0, 200)}` }
      : { ok: false, text: toolText(nav) }
  ws.close()
}

let failure = ''
try {
  await main()
} catch (e) {
  failure = String(e instanceof Error ? e.message : e)
} finally {
  stopServer()
  fixture.stop(true)
}

console.log('\n=== #2971 verdict ===')
console.log(`binary:             ${bin}`)
if (failure) console.log(`HARNESS STOPPED:    ${failure}`)
console.log(`comu_list_windows:  ${verdict.comu.ok ? 'PASS' : 'FAIL'}  ${verdict.comu.text}`)
console.log(
  `browser navigate:   ${verdict.navigate.ok ? 'PASS' : 'FAIL'}  ${verdict.navigate.text}`
)
console.log(`browser_tab_attach: ${verdict.attach.ok ? 'PASS' : 'FAIL'}  ${verdict.attach.text}`)
console.log(`logs:               ${run} (server.log, agent.log, agent-results.json)`)
process.exit(failure || !verdict.comu.ok || !verdict.navigate.ok || !verdict.attach.ok ? 1 : 0)
