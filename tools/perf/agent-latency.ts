/**
 * Headless agent-latency lane (#2950): cold start and streaming cost of one
 * ACP agent through a real troupe-server, measured at the `/ws` boundary.
 *
 * Each run starts a fresh server (cold state dir), then over one socket:
 *   spawn_agent → create_session (cold) → subscribe → send_prompt
 *   → create_session again on the same agent (warm)
 * and records wall-clock timings, the frames/bytes the socket received per
 * streamed `message_chunk`, and the host's own boundary logs
 * (`initialized in Nms`, `mcp prepared in Nms`, `session/new ready in Nms`).
 *
 * Agent: the tools/perf fake agent by default. `--agent-command <path>
 * --agent-args acp` drives a real binary instead (e.g. OpenCode 2.x), so the
 * same numbers can be taken for `opencode acp` on a machine that has it.
 *
 * No browser: this isolates host + transport cost from renderer cost, which
 * the stream-storm and browser lanes cover.
 */

import { mkdir, readFile, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { WS_PROTOCOL_VERSION } from '../../src/shared/types/generated/protocol.ts'
import {
  defaultServerBinary,
  PERF_AGENT_CONFIG_ID,
  PERF_AGENT_NAME,
  PERF_DEVICE_ID,
  PERF_PROJECT_NAME,
  REPO_ROOT,
  startPerfServer,
  TOOLKIT_ROOT
} from './server.ts'
import { median } from './stats.ts'

export interface AgentLatencyArgs {
  runs: number
  port: number
  serverBin?: string
  agentCommand?: string
  agentArgs: string[]
  /** Fake agent: updates/sec and seconds per prompt. */
  rate: number
  duration: number
  seed: number
  prompt: string
  out?: string
}

export interface AgentLatencyRun {
  /** spawn_agent request → reply (process spawn + ACP initialize). */
  spawnMs: number
  /** create_session request → reply on a just-spawned agent. */
  coldSessionMs: number
  /** create_session on the already-running agent. */
  warmSessionMs: number
  /** send_prompt sent → first message_chunk event received. */
  firstChunkMs: number | null
  /** send_prompt sent → prompt_complete (or the reply, whichever first). */
  turnMs: number
  messageChunks: number
  eventsReceived: number
  framesReceived: number
  bytesReceived: number
  bytesPerChunk: number | null
  host: HostTimings
  errors: string[]
}

export interface HostTimings {
  initializeMs: number | null
  mcpPreparedMs: number[]
  sessionReadyMs: number[]
  sessionAgentMs: number[]
}

const USAGE_FLAGS = `agent-latency  Headless cold-start + streaming cost through troupe-server /ws.
                  --runs 5 --port 8197 --rate 200 --duration 5 --seed 42
                  --server-bin <path> (default $TROUPE_SERVER_BIN or target/release)
                  --agent-command <path> --agent-args acp  (real agent, e.g. opencode)
                  --prompt "Say hi" --out <dir>`
export const AGENT_LATENCY_USAGE = USAGE_FLAGS

export function parseAgentLatencyArgs(argv: string[]): AgentLatencyArgs {
  const args: AgentLatencyArgs = {
    runs: 5,
    port: 8197,
    agentArgs: [],
    rate: 200,
    duration: 5,
    seed: 42,
    prompt: 'Reply with a short greeting.'
  }
  for (let i = 0; i < argv.length; i++) {
    const flag = argv[i]
    const value = argv[i + 1]
    const take = (): string => {
      if (value === undefined) throw new Error(`${flag} needs a value`)
      i++
      return value
    }
    switch (flag) {
      case '--runs':
        args.runs = Number(take())
        break
      case '--port':
        args.port = Number(take())
        break
      case '--server-bin':
        args.serverBin = take()
        break
      case '--agent-command':
        args.agentCommand = take()
        break
      case '--agent-args':
        args.agentArgs = take().split(/\s+/).filter(Boolean)
        break
      case '--rate':
        args.rate = Number(take())
        break
      case '--duration':
        args.duration = Number(take())
        break
      case '--seed':
        args.seed = Number(take())
        break
      case '--prompt':
        args.prompt = take()
        break
      case '--out':
        args.out = take()
        break
      default:
        throw new Error(`agent-latency: unknown flag ${flag}`)
    }
  }
  if (!Number.isInteger(args.runs) || args.runs < 1) throw new Error('--runs must be >= 1')
  return args
}

interface Frame {
  id?: string
  ok?: boolean
  type?: string
  payload?: unknown
  events?: Frame[]
  err?: { code?: string; message?: string }
}

/** One authenticated socket that counts every byte and frame it receives. */
class MeteredSocket {
  framesReceived = 0
  bytesReceived = 0
  events: Array<{ at: number; type: string }> = []
  private socket: WebSocket
  private nextId = 0
  private pending = new Map<string, (frame: Frame) => void>()
  private listeners: Array<(type: string, at: number) => void> = []

  private constructor(socket: WebSocket) {
    this.socket = socket
    socket.onmessage = (message) => {
      const at = performance.now()
      const text = String(message.data)
      this.framesReceived++
      this.bytesReceived += Buffer.byteLength(text)
      const frame = JSON.parse(text) as Frame
      if (typeof frame.id === 'string' && typeof frame.ok === 'boolean') {
        this.pending.get(frame.id)?.(frame)
        this.pending.delete(frame.id)
        return
      }
      const inner = frame.type === 'events' && Array.isArray(frame.events) ? frame.events : [frame]
      for (const event of inner) {
        const type = String(event.type ?? 'unknown')
        this.events.push({ at, type })
        for (const listener of this.listeners) listener(type, at)
      }
    }
  }

  static async open(baseUrl: string, token: string): Promise<MeteredSocket> {
    const socket = new WebSocket(`${baseUrl.replace(/^http/, 'ws')}/ws`)
    await new Promise<void>((resolve, reject) => {
      socket.onopen = () => resolve()
      socket.onerror = () => reject(new Error('ws open failed'))
    })
    const metered = new MeteredSocket(socket)
    await metered.request('authenticate', {
      protocolVersion: WS_PROTOCOL_VERSION,
      deviceId: PERF_DEVICE_ID,
      clientInstanceId: 'perf-agent-latency',
      token
    })
    return metered
  }

  onEvent(listener: (type: string, at: number) => void): () => void {
    this.listeners.push(listener)
    return () => {
      this.listeners = this.listeners.filter((l) => l !== listener)
    }
  }

  request<T = unknown>(type: string, payload: unknown, timeoutMs = 120_000): Promise<T> {
    const id = `r${this.nextId++}`
    const { promise, resolve, reject } = Promise.withResolvers<T>()
    const timer = setTimeout(() => {
      this.pending.delete(id)
      reject(new Error(`ws ${type} timed out after ${timeoutMs}ms`))
    }, timeoutMs)
    this.pending.set(id, (frame) => {
      clearTimeout(timer)
      if (frame.ok) resolve(frame.payload as T)
      else reject(new Error(`ws ${type}: ${frame.err?.code} ${frame.err?.message}`))
    })
    // Mutating requests (spawn_agent, create_session, send_prompt) must carry
    // a client-minted command id; read-only ones ignore it.
    const commandId =
      type === 'send_prompt' && typeof (payload as { turnId?: unknown }).turnId === 'string'
        ? (payload as { turnId: string }).turnId
        : `perf-${id}-${Date.now()}`
    this.socket.send(JSON.stringify({ id, type, payload, command_id: commandId }))
    return promise
  }

  resetCounters(): void {
    this.framesReceived = 0
    this.bytesReceived = 0
    this.events = []
  }

  close(): void {
    this.socket.close()
  }
}

const isChunk = (type: string): boolean => /message_chunk$/.test(type)
const isTurnEnd = (type: string): boolean => /prompt_complete$/.test(type)

/** Parse the host's #2950 boundary logs out of server.log. */
export function parseHostTimings(log: string): HostTimings {
  const all = (re: RegExp): number[] => [...log.matchAll(re)].map((m) => Number(m[1]))
  const init = all(/initialized in (\d+)ms/g)
  return {
    initializeMs: init.length ? init[0] : null,
    mcpPreparedMs: all(/mcp prepared in (\d+)ms/g),
    sessionReadyMs: all(/session\/new ready in (\d+)ms/g),
    sessionAgentMs: all(/session\/new ready in \d+ms \(agent (\d+)ms/g)
  }
}

/** The spawn-time `AgentConfig` wire shape (no persistence-only fields). */
function agentConfig(args: AgentLatencyArgs): Record<string, unknown> {
  if (args.agentCommand) {
    return {
      configId: 'custom-perf-real',
      name: path.basename(args.agentCommand),
      command: args.agentCommand,
      args: args.agentArgs,
      env: {},
      allowTerminal: false
    }
  }
  return {
    configId: PERF_AGENT_CONFIG_ID,
    name: PERF_AGENT_NAME,
    command: 'bun',
    args: [path.join(REPO_ROOT, 'tools', 'perf', 'fake-agent', 'fake-agent.ts')],
    env: fakeAgentEnv(args),
    allowTerminal: false
  }
}

function fakeAgentEnv(args: AgentLatencyArgs): Record<string, string> {
  return {
    PERF_AGENT_SEED: String(args.seed),
    PERF_AGENT_RATE: String(args.rate),
    PERF_AGENT_DURATION: String(args.duration),
    // Text only: this lane measures the chunk path.
    PERF_AGENT_TOOL_EVERY: '0',
    PERF_AGENT_PLAN_EVERY: '0',
    PERF_AGENT_USAGE_EVERY: '0',
    PERF_AGENT_THOUGHT_FRACTION: '0'
  }
}

async function oneRun(args: AgentLatencyArgs, runDir: string): Promise<AgentLatencyRun> {
  const errors: string[] = []
  const server = await startPerfServer({
    binary: args.serverBin ?? defaultServerBinary(),
    port: args.port,
    stateRoot: runDir,
    agentEnv: fakeAgentEnv(args)
  })
  const socket = await MeteredSocket.open(server.baseUrl, server.token)
  const cwd = path.join(server.stateDir, PERF_PROJECT_NAME)
  try {
    let t = performance.now()
    const spawned = await socket.request<{ agentId?: string; agent_id?: string }>('spawn_agent', {
      config: agentConfig(args),
      projectId: 'perf-project-0001',
      sessionId: null
    })
    const spawnMs = performance.now() - t
    const agentId = spawned.agentId ?? spawned.agent_id
    if (!agentId) throw new Error(`spawn_agent reply had no agentId: ${JSON.stringify(spawned)}`)

    const createSession = async (): Promise<{ sessionId: string; ms: number }> => {
      const started = performance.now()
      const outcome = await socket.request<{ sessionId: string }>('create_session', {
        agentId,
        cwd,
        mcpServers: [],
        ephemeral: false,
        projectId: 'perf-project-0001'
      })
      return { sessionId: outcome.sessionId, ms: performance.now() - started }
    }

    const cold = await createSession()
    await socket.request('subscribe', { sessionId: cold.sessionId })

    socket.resetCounters()
    let firstChunkAt: number | null = null
    let turnEndAt: number | null = null
    const { promise: turnEnded, resolve: endTurn } = Promise.withResolvers<void>()
    const unlisten = socket.onEvent((type, at) => {
      if (isChunk(type) && firstChunkAt === null) firstChunkAt = at
      if (isTurnEnd(type) && turnEndAt === null) {
        turnEndAt = at
        endTurn()
      }
    })
    t = performance.now()
    const reply = socket
      .request(
        'send_prompt',
        {
          agentId,
          sessionId: cold.sessionId,
          text: args.prompt,
          turnId: `perf-turn-${Date.now()}`
        },
        300_000
      )
      .then(() => undefined)
      .catch((err: Error) => {
        errors.push(err.message)
      })
    await Promise.race([turnEnded, reply])
    // The turn's end is the event's time when it came first; the host replies
    // only after it flushes the session, so wait for that reply too: a failed
    // flush must reach the report before the socket closes.
    const turnEndedAt = turnEndAt ?? performance.now()
    await reply
    // Late chunks still in flight after the reply: give the writer a beat.
    await new Promise((r) => setTimeout(r, 250))
    unlisten()
    const turnMs = turnEndedAt - t
    const messageChunks = socket.events.filter((e) => isChunk(e.type)).length
    const framesReceived = socket.framesReceived
    const bytesReceived = socket.bytesReceived
    const eventsReceived = socket.events.length

    const warm = await createSession()

    const log = await readFile(path.join(server.stateDir, 'server.log'), 'utf8').catch(() => '')
    return {
      spawnMs,
      coldSessionMs: cold.ms,
      warmSessionMs: warm.ms,
      firstChunkMs: firstChunkAt === null ? null : firstChunkAt - t,
      turnMs,
      messageChunks,
      eventsReceived,
      framesReceived,
      bytesReceived,
      bytesPerChunk: messageChunks ? bytesReceived / messageChunks : null,
      host: parseHostTimings(log),
      errors
    }
  } finally {
    socket.close()
    await server.stop()
  }
}

type NumericKey = {
  [K in keyof AgentLatencyRun]: AgentLatencyRun[K] extends number | null ? K : never
}[keyof AgentLatencyRun]

const REPORTED: Array<[NumericKey, string]> = [
  ['spawnMs', 'spawn_agent (spawn + initialize), ms'],
  ['coldSessionMs', 'create_session cold, ms'],
  ['warmSessionMs', 'create_session warm, ms'],
  ['firstChunkMs', 'send_prompt → first chunk, ms'],
  ['turnMs', 'send_prompt → turn end, ms'],
  ['messageChunks', 'message_chunk events'],
  ['framesReceived', '/ws frames during turn'],
  ['bytesReceived', '/ws bytes during turn'],
  ['bytesPerChunk', '/ws bytes per chunk']
]

export function formatAgentLatency(runs: AgentLatencyRun[], args: AgentLatencyArgs): string {
  const fmt = (n: number): string => (Number.isInteger(n) ? String(n) : n.toFixed(1))
  const lines = [
    `agent: ${args.agentCommand ? `${args.agentCommand} ${args.agentArgs.join(' ')}` : `fake (rate ${args.rate}/s, ${args.duration}s, seed ${args.seed})`}`,
    `runs: ${runs.length}`,
    '',
    '| metric | median | min | max |',
    '|---|---|---|---|'
  ]
  for (const [key, label] of REPORTED) {
    const values = runs.map((r) => r[key]).filter((v): v is number => typeof v === 'number')
    if (!values.length) {
      lines.push(`| ${label} | n/a | | |`)
      continue
    }
    lines.push(
      `| ${label} | ${fmt(median(values))} | ${fmt(Math.min(...values))} | ${fmt(Math.max(...values))} |`
    )
  }
  const hostInit = runs.map((r) => r.host.initializeMs).filter((v): v is number => v !== null)
  const hostReady = runs.map((r) => r.host.sessionReadyMs[0]).filter((v) => v !== undefined)
  const hostAgent = runs.map((r) => r.host.sessionAgentMs[0]).filter((v) => v !== undefined)
  const hostMcp = runs.map((r) => r.host.mcpPreparedMs[0]).filter((v) => v !== undefined)
  lines.push('', 'Host boundary logs (first session of each run, median ms):')
  lines.push(`- initialize: ${hostInit.length ? fmt(median(hostInit)) : 'n/a'}`)
  lines.push(`- MCP prepared: ${hostMcp.length ? fmt(median(hostMcp)) : 'n/a'}`)
  lines.push(`- session/new agent: ${hostAgent.length ? fmt(median(hostAgent)) : 'n/a'}`)
  lines.push(
    `- session/new ready (agent + host): ${hostReady.length ? fmt(median(hostReady)) : 'n/a'}`
  )
  const errors = runs.flatMap((r) => r.errors)
  if (errors.length) lines.push('', `errors (${errors.length}):`, ...errors.map((e) => `- ${e}`))
  return lines.join('\n')
}

export async function runAgentLatency(args: AgentLatencyArgs): Promise<string> {
  // Absolute: the server compares the session cwd with the absolute project root.
  const outDir = path.resolve(
    args.out ??
      path.join(
        TOOLKIT_ROOT,
        'results',
        `agent-latency-${new Date().toISOString().replace(/[:.]/g, '-')}`
      )
  )
  await mkdir(outDir, { recursive: true })
  const runs: AgentLatencyRun[] = []
  for (let i = 0; i < args.runs; i++) {
    const runDir = path.join(outDir, `run-${i}`)
    await mkdir(runDir, { recursive: true })
    const run = await oneRun(args, runDir)
    runs.push(run)
    process.stdout.write(
      `run ${i + 1}/${args.runs}: spawn ${run.spawnMs.toFixed(0)}ms, cold session ${run.coldSessionMs.toFixed(0)}ms, first chunk ${run.firstChunkMs?.toFixed(0) ?? 'n/a'}ms, ${run.messageChunks} chunks\n`
    )
  }
  const report = formatAgentLatency(runs, args)
  await writeFile(path.join(outDir, 'result.json'), JSON.stringify({ args, runs }, null, 2))
  await writeFile(path.join(outDir, 'report.md'), `${report}\n`)
  return `${report}\n\nresults: ${outDir}`
}
