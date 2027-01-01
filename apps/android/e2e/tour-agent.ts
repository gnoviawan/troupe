/**
 * The agent behind the `tour-*` flows. It speaks ACP on stdin and stdout like
 * `tests/e2e/fake-longrun-agent.ts`, but plays the chats of `tour-world.ts`: a prompt `[TOUR:<id>]`
 * runs the steps of that chat. The person's own words go to the host as `displayContent`, so the
 * marker is not in the picture. A chat started on the phone has no marker: it plays the chat whose first
 * words it repeats, and any other prompt gets one short reply, which names the files that came with it, or
 * with a film and a sound when it asks for one.
 *
 * Env TOUR_AGENT: claude, codex or gemini, whose models it lists.
 */
import { spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { writeFile } from 'node:fs/promises'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { crc32, deflateSync } from 'node:zlib'
import {
  type AgentKey,
  ASKED,
  ASKED_LARGE,
  CHATS,
  COMMANDS,
  type Edit,
  MODELS,
  type Step,
  texts
} from './tour-world'

type Json = string | number | boolean | null | Json[] | { [key: string]: Json }
type Fields = Record<string, Json>
type Message = { id?: number | string; method?: string; params?: Json; result?: Json; error?: Json }
type Program = { command: string; args: string[]; env: { name: string; value: string }[] }

const AGENT = (process.env.TOUR_AGENT ?? 'claude') as AgentKey

const write = (message: Fields) =>
  process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`)
const respond = (id: Message['id'], result: Json) => write({ id: id ?? null, result })
const update = (sessionId: string, body: Fields) =>
  write({ method: 'session/update', params: { sessionId, update: body } })

/** What the host answers to a request of ours, by the id we gave it. */
const waiting = new Map<string, (answer: Message) => void>()
function request(method: string, params: Json): Promise<Message> {
  const id = `tour-${randomUUID().slice(0, 8)}`
  return new Promise((done) => {
    waiting.set(id, done)
    write({ id, method, params })
  })
}

/** Each chat's prompt that has not ended, and the picks its composer shows. */
const turns = new Map<string, Message['id']>()
const picks = new Map<string, Record<string, string>>()
const troupe = new Map<string, Program>()
const folders = new Map<string, string>()

/** The last plan of each chat, sent again while it works. */
const plans = new Map<string, Fields>()
const PLAN_AGAIN_MS = 5_000
const WORD_MS = 45

const slug = (name: string) => name.toLowerCase().replace(/[^a-z0-9]+/g, '-')

function options(sessionId: string): Json {
  const picked = picks.get(sessionId) ?? {}
  return [
    {
      id: 'model',
      name: 'Model',
      category: 'model',
      type: 'select',
      currentValue: picked.model ?? slug(MODELS[AGENT][0][0]),
      options: MODELS[AGENT].map(([name, description]) => ({
        value: slug(name),
        name,
        description
      }))
    },
    {
      id: 'thought_level',
      name: 'Effort',
      category: 'thought_level',
      type: 'select',
      currentValue: picked.thought_level ?? 'high',
      options: ['Low', 'Medium', 'High', 'Max'].map((name) => ({ value: slug(name), name }))
    }
  ]
}

const modes = (sessionId: string): Json => ({
  currentModeId: picks.get(sessionId)?.mode ?? 'default',
  availableModes: [
    { id: 'default', name: 'Always ask', description: 'Asks before edits and commands' },
    {
      id: 'acceptEdits',
      name: 'Accept edits',
      description: 'Edits on its own, asks before commands'
    },
    { id: 'plan', name: 'Plan mode', description: 'Reads and plans, changes nothing' },
    {
      id: 'bypassPermissions',
      name: 'Bypass permissions',
      description: 'Never asks. For throwaway folders'
    }
  ]
})

function opened(id: Message['id'], sessionId: string, params: Fields): void {
  const servers = (params.mcpServers ?? []) as unknown as (Program & { name: string })[]
  const own = servers.find((server) => server.name === 'troupe' && server.command)
  if (own) troupe.set(sessionId, own)
  folders.set(sessionId, String(params.cwd))
  respond(id, { sessionId, modes: modes(sessionId), configOptions: options(sessionId) })
  setTimeout(
    () =>
      update(sessionId, {
        sessionUpdate: 'available_commands_update',
        availableCommands: COMMANDS.map(([name, description]) => ({ name, description }))
      }),
    50
  )
}

/** One call of the host's own tools (`src-tauri/src/acp/host_mcp`), which asks the person. */
function callTroupe(sessionId: string, name: string, args: Json): Promise<void> {
  const server = troupe.get(sessionId)
  if (!server) return Promise.reject(new Error('the host gave this chat no troupe tools'))
  const env = { ...process.env, ...Object.fromEntries(server.env.map((v) => [v.name, v.value])) }
  const child = spawn(server.command, server.args, { env, stdio: ['pipe', 'pipe', 'ignore'] })
  const send = (message: Fields) =>
    child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`)
  return new Promise((done, fail) => {
    lines(child.stdout, (line) => {
      const message = JSON.parse(line) as Message
      if (message.id === 1) {
        send({ method: 'notifications/initialized' })
        send({ id: 2, method: 'tools/call', params: { name, arguments: args } })
      } else if (message.id === 2) {
        child.kill()
        done()
      }
    })
    child.on('error', fail)
    child.on('exit', () => done())
    send({
      id: 1,
      method: 'initialize',
      params: {
        protocolVersion: '2025-06-18',
        capabilities: {},
        clientInfo: { name: 'tour-agent', version: '0.0.0' }
      }
    })
  })
}

const call = (sessionId: string, title: string, kind: string, more: Fields = {}) =>
  update(sessionId, {
    sessionUpdate: 'tool_call',
    toolCallId: `call-${randomUUID().slice(0, 8)}`,
    title,
    kind,
    status: 'completed',
    ...more
  })

function showEdit(sessionId: string, edit: Edit): void {
  const { before, after } = texts(edit)
  call(sessionId, `Edit ${edit.path}`, edit.kind === 'D' ? 'delete' : 'edit', {
    locations: [{ path: edit.path }],
    content: [
      { type: 'diff', path: edit.path, oldText: edit.kind === 'A' ? null : before, newText: after }
    ]
  })
}

/** A subagent that never ends, in the form of the Claude adapter (`fake-longrun-agent.ts` `[SUBAGENTS]`). */
function startSubagent(sessionId: string, name: string): void {
  const id = `agent-${randomUUID().slice(0, 8)}`
  update(sessionId, {
    sessionUpdate: 'tool_call',
    toolCallId: id,
    title: 'Agent',
    kind: 'think',
    status: 'pending',
    rawInput: {
      description: name,
      prompt: `${name}.`,
      subagent_type: 'general-purpose',
      run_in_background: true
    },
    _meta: { claudeCode: { toolName: 'Agent' } }
  })
  update(sessionId, {
    sessionUpdate: 'tool_call_update',
    toolCallId: id,
    status: 'completed',
    content: [{ type: 'content', content: { type: 'text', text: 'Async agent launched.' } }],
    _meta: {
      claudeCode: {
        toolName: 'Agent',
        toolResponse: { status: 'async_launched', isAsync: true, agentId: id }
      }
    }
  })
  call(sessionId, 'Read src/clients.ts', 'read', {
    locations: [{ path: 'src/clients.ts' }],
    _meta: { claudeCode: { toolName: 'Read', parentToolUseId: id } }
  })
}

/**
 * A black PNG of 67 million pixels in 9 KB. Its lines come in seven rounds, so a phone has to unpack
 * all of it.
 */
function largePicture(): Buffer {
  const side = 8200
  const number = (value: number) => {
    const bytes = Buffer.alloc(4)
    bytes.writeUInt32BE(value)
    return bytes
  }
  const part = (name: string, data: Buffer) => {
    const body = Buffer.concat([Buffer.from(name), data])
    return Buffer.concat([number(data.length), body, number(crc32(body))])
  }
  const rounds = [
    [0, 0, 8, 8],
    [4, 0, 8, 8],
    [0, 4, 4, 8],
    [2, 0, 4, 4],
    [0, 2, 2, 4],
    [1, 0, 2, 2],
    [0, 1, 1, 2]
  ] as const
  const size = rounds
    .map(([x, y, right, down]) => {
      const width = Math.ceil((side - x) / right)
      return Math.ceil((side - y) / down) * (1 + Math.ceil(width / 8))
    })
    .reduce((sum, bytes) => sum + bytes)
  return Buffer.concat([
    Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'),
    part('IHDR', Buffer.concat([number(side), number(side), Buffer.from([1, 0, 0, 0, 1])])),
    part('IDAT', deflateSync(Buffer.alloc(size))),
    part('IEND', Buffer.alloc(0))
  ])
}

/** Runs one step, and returns when the next one may start: never, for the work that goes on. */
async function run(sessionId: string, step: Step): Promise<void> {
  if ('say' in step) {
    update(sessionId, {
      sessionUpdate: 'agent_message_chunk',
      content: { type: 'text', text: step.say }
    })
  } else if ('type' in step) {
    for (const word of step.type.split(/(?<=\s)(?=\S)/)) {
      if (!turns.has(sessionId)) return
      update(sessionId, {
        sessionUpdate: 'agent_message_chunk',
        content: { type: 'text', text: word }
      })
      await sleep(WORD_MS)
    }
  } else if ('large' in step) {
    await writeFile(join(folders.get(sessionId) ?? '', step.large), largePicture())
    update(sessionId, {
      sessionUpdate: 'agent_message_chunk',
      content: { type: 'text', text: `![The map](${step.large})` }
    })
  } else if ('read' in step) {
    for (let n = 1; n <= step.read; n++) {
      const path = `src/part-${n}.ts`
      call(sessionId, `Read ${path}`, 'read', { locations: [{ path }], rawInput: { path } })
    }
  } else if ('looked' in step) {
    for (let n = 1; n <= step.looked; n++)
      call(sessionId, `List folder ${n}`, 'search', { rawInput: { pattern: `folder-${n}/*` } })
  } else if ('edits' in step) {
    for (const edit of step.edits) showEdit(sessionId, edit)
  } else if ('plan' in step) {
    const plan: Fields = {
      sessionUpdate: 'plan',
      entries: step.plan.map((content, i) => ({
        content,
        priority: 'medium',
        status: i < step.at ? 'completed' : i === step.at ? 'in_progress' : 'pending'
      }))
    }
    plans.set(sessionId, plan)
    update(sessionId, plan)
  } else if ('usage' in step) {
    update(sessionId, { sessionUpdate: 'usage_update', used: step.usage, size: 200_000 })
  } else if ('command' in step) {
    await request('session/request_permission', {
      sessionId,
      toolCall: {
        toolCallId: `call-${randomUUID().slice(0, 8)}`,
        title: step.command,
        kind: 'execute',
        status: 'pending',
        rawInput: { command: step.command }
      },
      options: [
        { optionId: 'allow-once', name: 'Allow once', kind: 'allow_once' },
        { optionId: 'allow-always', name: 'Always allow', kind: 'allow_always' },
        { optionId: 'reject-once', name: 'Reject', kind: 'reject_once' }
      ]
    })
  } else if ('ready' in step) {
    // As the Claude adapter asks to leave plan mode: the plan is the tool's input.
    await request('session/request_permission', {
      sessionId,
      toolCall: {
        toolCallId: `call-${randomUUID().slice(0, 8)}`,
        title: 'Ready to code?',
        kind: 'switch_mode',
        status: 'pending',
        rawInput: { plan: step.ready.map((line, i) => `${i + 1}. ${line}`).join('\n') }
      },
      options: [
        { optionId: 'exit-plan-auto', name: 'Yes, and use auto mode', kind: 'allow_always' },
        { optionId: 'exit-plan-default', name: 'Yes, manually approve edits', kind: 'allow_once' },
        { optionId: 'reject', name: 'No, keep planning', kind: 'reject_once' }
      ]
    })
  } else if ('agents' in step) {
    for (const name of step.agents) startSubagent(sessionId, name)
  } else if ('question' in step) {
    await callTroupe(sessionId, 'ask_user', {
      question: step.question,
      options: step.options.map(([label, description]) => ({ label, description }))
    })
  } else if ('form' in step) {
    await request('elicitation/create', {
      mode: 'form',
      sessionId,
      message: step.form,
      requestedSchema: {
        type: 'object',
        properties: {
          database: {
            type: 'string',
            title: step.field,
            description: step.why,
            default: step.value
          },
          empty: { type: 'boolean', title: step.toggle, default: true }
        },
        required: ['database']
      }
    })
  } else if ('install' in step) {
    const { name, url } = step.install
    const json = JSON.stringify({ mcpServers: { [name]: { type: 'http', url } } })
    await callTroupe(sessionId, 'mcp_install', { source: { kind: 'import', json } })
  } else if ('work' in step) {
    // The host does not store a plan, so a phone that opens the chat later sees only one that comes then.
    if (plans.has(sessionId))
      setInterval(() => update(sessionId, plans.get(sessionId)!), PLAN_AGAIN_MS)
    await new Promise(() => {})
  } else {
    // -32000 would say that the agent wants a sign-in.
    write({ id: turns.get(sessionId) ?? null, error: { code: -32603, message: step.crash } })
    turns.delete(sessionId)
    // The host calls a chat failed when its agent ended with an error.
    setTimeout(() => process.exit(1), 500)
    await new Promise(() => {})
  }
}

async function play(sessionId: string, steps: Step[]): Promise<void> {
  for (const step of steps) {
    await run(sessionId, step)
    if (!turns.has(sessionId)) return
  }
  end(sessionId, 'end_turn')
}

/** A film of 20 seconds in the chat's folder and 20 of a tone in the reply itself, for a phone to play. */
async function filmed(sessionId: string): Promise<string> {
  const film = '-f lavfi -i testsrc2=size=1280x720:rate=30:duration=20 -f lavfi -i sine=330:duration=20'
  const args = `-nostdin -y -v error ${film} -preset ultrafast -b:v 4M -pix_fmt yuv420p switch.mp4`.split(' ')
  const code = await new Promise<number | null>((done, fail) =>
    spawn('ffmpeg', args, { cwd: folders.get(sessionId), stdio: ['ignore', 'ignore', 'inherit'] })
      .on('error', fail)
      .on('close', done)
  )
  if (code !== 0) throw new Error(`ffmpeg ended with ${code}`)
  const rate = 4_000
  const samples = Buffer.from({ length: rate * 20 }, (_, i) =>
    Math.round(128 + 60 * Math.sin((i * 2 * Math.PI * 440) / rate))
  )
  const head = Buffer.alloc(44)
  head.write('RIFF')
  head.writeUInt32LE(36 + samples.length, 4)
  head.write('WAVEfmt ', 8)
  head.writeUInt32LE(16, 16)
  head.writeUInt16LE(1, 20)
  head.writeUInt16LE(1, 22)
  head.writeUInt32LE(rate, 24)
  head.writeUInt32LE(rate, 28)
  head.writeUInt16LE(1, 32)
  head.writeUInt16LE(8, 34)
  head.write('data', 36)
  head.writeUInt32LE(samples.length, 40)
  const sound = Buffer.concat([head, samples]).toString('base64')
  return `This is how it goes.\n\n![The switch](switch.mp4)\n\n![The sound](data:audio/wav;base64,${sound})\n`
}

/** What came with a prompt besides its words. The first bytes tell a picture from one that only says it is. */
function enclosed(prompt: Json): string[] {
  return ((prompt ?? []) as Fields[]).flatMap((block) => {
    if (block.type === 'image') {
      const bytes = Buffer.from(String(block.data), 'base64')
      return `${block.mimeType} of ${Math.ceil(bytes.length / 1024)} KB that begins with ${bytes.toString('hex', 0, 3)}`
    }
    const file = block.type === 'resource' ? (block.resource as Fields) : undefined
    return file ? `${file.mimeType} that says "${String(file.text).slice(0, 40).trim()}"` : []
  })
}

function end(sessionId: string, stopReason: string): void {
  if (!turns.has(sessionId)) return
  respond(turns.get(sessionId), { stopReason })
  turns.delete(sessionId)
}

function handle({ id, method, params, result, error }: Message): void {
  if (method === undefined) {
    waiting.get(String(id))?.({ id, result, error })
    waiting.delete(String(id))
    return
  }
  const p = (params ?? {}) as Fields
  const sessionId = String(p.sessionId ?? `tour-${randomUUID().slice(0, 8)}`)
  switch (method) {
    case 'initialize':
      respond(id, {
        protocolVersion: 1,
        agentCapabilities: {
          loadSession: true,
          promptCapabilities: { image: true },
          mcpCapabilities: { http: true, sse: true }
        },
        authMethods: [],
        _meta: { steering: { supported: true } }
      })
      break
    case 'session/new':
    case 'session/load':
    case 'session/resume':
      opened(id, sessionId, p)
      break
    case 'session/set_config_option':
      picks.set(sessionId, { ...picks.get(sessionId), [String(p.configId)]: String(p.value) })
      respond(id, { configOptions: options(sessionId) })
      break
    case 'session/set_mode':
      picks.set(sessionId, { ...picks.get(sessionId), mode: String(p.modeId) })
      respond(id, {})
      break
    case 'session/prompt': {
      const text = JSON.stringify(p.prompt)
      const marked = CHATS[/\[TOUR:(\w+)\]/.exec(text)?.[1] ?? '']
      const chat =
        marked ??
        [ASKED, ASKED_LARGE, ...Object.values(CHATS)].find(({ you }) => text.includes(you))
      turns.set(sessionId, id)
      const came = enclosed(p.prompt)
      const reply = async (): Promise<Step[]> => {
        if (chat) return chat.steps
        if (text.includes('Show me a film of it')) return [{ say: await filmed(sessionId) }]
        const sent = came.length ? `You sent ${came.join(' and ')}.` : undefined
        return [{ say: sent ?? 'Done. The change is small and the tests pass.' }]
      }
      const played = reply().then((steps) => play(sessionId, steps))
      played.catch((failure) => {
        update(sessionId, {
          sessionUpdate: 'agent_message_chunk',
          content: { type: 'text', text: `The tour agent failed: ${failure}` }
        })
        end(sessionId, 'end_turn')
      })
      break
    }
    case '_session/steering':
      respond(id, turns.has(sessionId) ? { outcome: 'injected' } : { outcome: 'promptRequired' })
      break
    case 'session/cancel':
      end(sessionId, 'cancelled')
      break
    default:
      if (id !== undefined) respond(id, {})
  }
}

function lines(stream: NodeJS.ReadableStream, take: (line: string) => void): void {
  let rest = ''
  stream.setEncoding('utf8')
  stream.on('data', (data) => {
    const parts = (rest + data).split('\n')
    rest = parts.pop() ?? ''
    for (const line of parts) if (line.trim()) take(line)
  })
}

lines(process.stdin, (line) => handle(JSON.parse(line) as Message))
