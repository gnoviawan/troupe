/**
 * Fake ACP agent for the #2971 repro (stdio JSON-RPC, no LLM).
 *
 * `session/new` keeps the host's injected `troupe` stdio MCP server from
 * `params.mcpServers`. `session/prompt` spawns that server itself, runs MCP
 * `initialize` + `tools/list`, then `tools/call` `comu_list_windows` {} and
 * `browser` {action: navigate, url: REPRO_URL}. Each raw result is written to
 * `REPRO_RESULTS` (JSON) and streamed back as an `agent_message_chunk`, then
 * the turn ends with `end_turn`.
 */

import { spawn } from 'node:child_process'
import { appendFileSync, writeFileSync } from 'node:fs'

type Json = any // wire JSON, read field by field below

const LOG = process.env.REPRO_AGENT_LOG ?? ''
const RESULTS = process.env.REPRO_RESULTS ?? ''
const URL = process.env.REPRO_URL ?? 'https://example.com'
const log = (line: string): void => {
  if (LOG) appendFileSync(LOG, `${new Date().toISOString()} ${line}\n`)
}

const write = (msg: Json): void => {
  const line = JSON.stringify(msg)
  log(`OUT ${line.slice(0, 2000)}`)
  process.stdout.write(`${line}\n`)
}
const respond = (id: Json, result: Json): void => write({ jsonrpc: '2.0', id, result })
const chunk = (sessionId: string, text: string): void =>
  write({
    jsonrpc: '2.0',
    method: 'session/update',
    params: {
      sessionId,
      update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text } }
    }
  })

interface McpServer {
  command: string
  args: string[]
  env: Record<string, string>
}
const troupeBySession = new Map<string, McpServer>()

function troupeServer(params: Json): McpServer | null {
  for (const s of Array.isArray(params?.mcpServers) ? params.mcpServers : []) {
    if (s?.name !== 'troupe' || typeof s.command !== 'string') continue
    const env: Record<string, string> = {}
    for (const v of Array.isArray(s.env) ? s.env : []) env[String(v.name)] = String(v.value)
    return { command: s.command, args: (s.args ?? []).map(String), env }
  }
  return null
}

/** A line-delimited JSON-RPC client over a spawned stdio MCP server. */
function mcpClient(server: McpServer) {
  const child = spawn(server.command, server.args, {
    env: { ...process.env, ...server.env },
    stdio: ['pipe', 'pipe', 'pipe']
  })
  const waiting = new Map<number, (msg: Json) => void>()
  let nextId = 1
  let buf = ''
  child.stdout.setEncoding('utf8')
  child.stdout.on('data', (data: string) => {
    buf += data
    for (let nl = buf.indexOf('\n'); nl >= 0; nl = buf.indexOf('\n')) {
      const line = buf.slice(0, nl).trim()
      buf = buf.slice(nl + 1)
      if (!line) continue
      log(`MCP-IN ${line.slice(0, 4000)}`)
      try {
        const msg = JSON.parse(line)
        waiting.get(msg.id)?.(msg)
        waiting.delete(msg.id)
      } catch {
        /* not JSON */
      }
    }
  })
  child.stderr.on('data', (d: unknown) => log(`MCP-ERR ${String(d).trim()}`))
  const failAll = (why: string) => {
    for (const [, resolve] of waiting) resolve({ error: { message: why } })
    waiting.clear()
  }
  child.on('exit', (code) => failAll(`the troupe MCP server exited (code ${code})`))
  child.on('error', (e) => failAll(`spawn failed: ${e.message}`))
  const send = (msg: Json) => {
    log(`MCP-OUT ${JSON.stringify(msg)}`)
    child.stdin.write(`${JSON.stringify(msg)}\n`)
  }
  return {
    request(method: string, params: Json, timeoutMs = 120_000): Promise<Json> {
      const id = nextId++
      return new Promise((resolve) => {
        const timer = setTimeout(
          () => resolve({ error: { message: `${method} timed out` } }),
          timeoutMs
        )
        waiting.set(id, (msg) => {
          clearTimeout(timer)
          resolve(msg)
        })
        send({ jsonrpc: '2.0', id, method, params })
      })
    },
    notify: (method: string) => send({ jsonrpc: '2.0', method }),
    close: () => child.kill()
  }
}

async function runTurn(id: Json, sessionId: string): Promise<void> {
  const results: Record<string, Json> = {}
  const server = troupeBySession.get(sessionId)
  if (!server) {
    results.error = 'no troupe stdio MCP server in session/new mcpServers'
  } else {
    const mcp = mcpClient(server)
    const init = await mcp.request('initialize', {
      protocolVersion: '2025-06-18',
      capabilities: {},
      clientInfo: { name: 'repro-2971-agent', version: '0.0.0' }
    })
    if (init.error) results.initialize = init.error
    mcp.notify('notifications/initialized')
    const list = await mcp.request('tools/list', {})
    const names: string[] = (list.result?.tools ?? []).map((t: Json) => t.name)
    results.tools = {
      count: names.length,
      comu: names.filter((n) => n.startsWith('comu_')).length,
      browser: names.includes('browser')
    }
    for (const [name, args] of [
      ['comu_list_windows', {}],
      ['browser', { action: 'navigate', url: URL }]
    ] as const) {
      const reply = await mcp.request('tools/call', { name, arguments: args })
      results[name] = reply.error ? { rpcError: reply.error } : reply.result
      chunk(sessionId, `REPRO ${name} ${JSON.stringify(results[name]).slice(0, 500)}\n`)
    }
    mcp.close()
  }
  if (RESULTS) writeFileSync(RESULTS, JSON.stringify(results, null, 2))
  respond(id, { stopReason: 'end_turn' })
}

function handle(msg: Json): void {
  const { id, method, params } = msg
  if (method === undefined) return // a reply to nothing we asked
  switch (method) {
    case 'initialize':
      respond(id, {
        protocolVersion: 1,
        agentCapabilities: { loadSession: false, promptCapabilities: {} },
        authMethods: []
      })
      return
    case 'session/new': {
      const sessionId = `repro-${Math.random().toString(16).slice(2, 10)}`
      const server = troupeServer(params)
      if (server) troupeBySession.set(sessionId, server)
      log(
        `session/new ${sessionId} troupe MCP: ${server ? `${server.command} ${server.args.join(' ')}` : 'none'}`
      )
      respond(id, { sessionId, modes: [], models: [] })
      return
    }
    case 'session/prompt':
      void runTurn(id, String(params?.sessionId))
      return
    case 'session/cancel':
      return
    default:
      if (id !== undefined) respond(id, {})
  }
}

let buf = ''
process.stdin.setEncoding('utf8')
process.stdin.on('data', (d: string) => {
  buf += d
  for (let nl = buf.indexOf('\n'); nl >= 0; nl = buf.indexOf('\n')) {
    const line = buf.slice(0, nl).trim()
    buf = buf.slice(nl + 1)
    if (!line) continue
    log(`IN ${line.slice(0, 2000)}`)
    try {
      handle(JSON.parse(line))
    } catch (e) {
      log(`bad line: ${e}`)
    }
  }
})
