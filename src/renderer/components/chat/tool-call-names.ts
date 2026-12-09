/**
 * Human titles for tool calls whose ACP kind says nothing (`other` or none):
 * Troupe's own MCP tools ("Started sub-agent Review", "Asked Which branch?"),
 * other MCP servers' tools ("Create issue" · github) and Claude's native tools
 * the agent leaves untitled (`ToolSearch`). Apps/rune `chat/tool_names.rs`
 * ports these rules; `tools/parity/vectors/tool-call.ts` pins both.
 */
import type { ToolCall } from '@/lib/acp-api'
import type { ToolIconName } from './tool-call-format'

/** A tool name split into its MCP server (null for an agent's own tool) and tool. */
export interface ToolName {
  server: string | null
  tool: string
  /** From a `server: tool` title, which may also be prose ("Note: done"). */
  loose: boolean
}

/** What a named tool reads as: the row's verb, object, trailing meta and icon. */
export interface HumanToolTitle {
  verb: string
  primary: string
  detail: string | null
  icon: ToolIconName
}

type Input = Record<string, unknown> | null

interface NamedTool {
  running: string
  done: string
  primary: (input: Input) => string
  icon: ToolIconName
}

/** Server names Troupe's own MCP bridge registers under. */
const TROUPE_SERVERS = new Set(['troupe', 'termul'])

function text(input: Input, key: string): string {
  const value = input?.[key]
  return typeof value === 'string' ? value.trim() : ''
}

const none = (): string => ''

function taskTitles(input: Input): string {
  const tasks = Array.isArray(input?.tasks) ? input.tasks : []
  return tasks
    .map((task) => (task && typeof task === 'object' ? text(task as Input, 'title') : ''))
    .filter((title) => title.length > 0)
    .join(', ')
}

function tool(
  running: string,
  done: string,
  icon: ToolIconName,
  primary: (input: Input) => string = none
): NamedTool {
  return { running, done, primary, icon }
}

/** Troupe's MCP tools, by tool name. */
const TROUPE_TOOLS: Record<string, NamedTool> = {
  ask_user: tool('Asking', 'Asked', 'question', (input) => text(input, 'question')),
  subagent_start: tool(
    'Starting sub-agent',
    'Started sub-agent',
    'agent',
    (input) => text(input, 'title') || text(input, 'agent')
  ),
  subagent_list_agents: tool('Listing sub-agents', 'Listed sub-agents', 'agent'),
  subagent_send: tool('Messaging sub-agent', 'Messaged sub-agent', 'agent'),
  subagent_wait: tool('Waiting for sub-agent', 'Waited for sub-agent', 'agent'),
  subagent_status: tool('Checking sub-agents', 'Checked sub-agents', 'agent'),
  subagent_stop: tool('Stopping sub-agent', 'Stopped sub-agent', 'agent'),
  subagent_answer: tool('Answering sub-agent', 'Answered sub-agent', 'agent'),
  subagent_task_create: tool(
    'Creating sub-agent tasks',
    'Created sub-agent tasks',
    'agent',
    taskTitles
  ),
  subagent_task_list: tool('Listing sub-agent tasks', 'Listed sub-agent tasks', 'agent'),
  subagent_task_cancel: tool('Cancelling sub-agent task', 'Cancelled sub-agent task', 'agent'),
  message_parent: tool('Messaging parent chat', 'Messaged parent chat', 'chat'),
  start_chat: tool('Starting chat', 'Started chat', 'chat', (input) => text(input, 'title')),
  send_to_chat: tool('Messaging chat', 'Messaged chat', 'chat'),
  read_chat: tool('Reading chat', 'Read chat', 'chat'),
  list_started_chats: tool('Listing chats', 'Listed chats', 'chat'),
  set_session_title: tool('Naming chat', 'Named chat', 'chat', (input) => text(input, 'title')),
  mcp_install: tool('Installing MCP server', 'Installed MCP server', 'mcp'),
  browser: tool('Using browser', 'Used browser', 'fetch', (input) => text(input, 'action'))
}

/** `select:A,B` loads tools A and B by name; anything else is a search. */
function toolSearchPrimary(input: Input): string {
  const query = text(input, 'query')
  if (!query.startsWith('select:')) return query
  return query
    .slice('select:'.length)
    .split(',')
    .map((name) => name.trim())
    .filter((name) => name.length > 0)
    .join(', ')
}

/** Claude's native tools that reach the client with kind `other`, by tool name. */
const NATIVE_TOOLS: Record<string, NamedTool> = {
  ToolSearch: tool('Loading tools', 'Loaded tools', 'search', toolSearchPrimary),
  Skill: tool('Using skill', 'Used skill', 'skill', (input) => text(input, 'skill')),
  ListMcpResourcesTool: tool('Listing MCP resources', 'Listed MCP resources', 'mcp'),
  ReadMcpResourceTool: tool('Reading MCP resource', 'Read MCP resource', 'mcp', (input) =>
    text(input, 'uri')
  ),
  BashOutput: tool('Reading command output', 'Read command output', 'execute'),
  KillShell: tool('Stopping command', 'Stopped command', 'execute'),
  KillBash: tool('Stopping command', 'Stopped command', 'execute')
}

const IDENT = /^[A-Za-z0-9_-]+$/

/** `mcp__server__tool`, `server: tool`, `tool (server MCP Server)`, `troupe.tool`, or a native name. */
function parseName(raw: string): ToolName | null {
  const name = raw.trim()
  const mcp = /^mcp__(.+?)__(.+)$/.exec(name)
  if (mcp) return { server: mcp[1], tool: mcp[2], loose: false }
  const colon = /^([A-Za-z0-9_-]+):\s*([A-Za-z0-9_-]+)$/.exec(name)
  if (colon) return { server: colon[1], tool: colon[2], loose: true }
  const gemini = /^([A-Za-z0-9_-]+) \(([A-Za-z0-9_-]+) MCP Server\)$/.exec(name)
  if (gemini) return { server: gemini[2], tool: gemini[1], loose: false }
  const dotted = /^(troupe|termul)\.([A-Za-z0-9_-]+)$/i.exec(name)
  if (dotted) return { server: dotted[1], tool: dotted[2], loose: false }
  if (Object.hasOwn(NATIVE_TOOLS, name)) return { server: null, tool: name, loose: false }
  return null
}

/** The call's tool name: Claude's `_meta.claudeCode.toolName`, else its title. */
export function toolCallName(toolCall: ToolCall): ToolName | null {
  const meta = toolCall._meta
  const claude =
    meta && typeof meta === 'object' ? (meta as Record<string, unknown>).claudeCode : null
  const metaName =
    claude && typeof claude === 'object' ? (claude as Record<string, unknown>).toolName : null
  for (const candidate of [metaName, toolCall.title]) {
    if (typeof candidate !== 'string') continue
    const parsed = parseName(candidate)
    if (parsed) return parsed
  }
  return null
}

/** The Troupe MCP tool a call ran (`ask_user`, `subagent_start`, ...), or null. */
export function troupeToolName(toolCall: ToolCall): string | null {
  const name = toolCallName(toolCall)
  return name?.server != null && TROUPE_SERVERS.has(name.server.toLowerCase()) ? name.tool : null
}

/** `create_issue` → "Create issue". */
function sentence(tool: string): string {
  const words = tool.replace(/[_-]+/g, ' ').trim().toLowerCase()
  return words.charAt(0).toUpperCase() + words.slice(1)
}

/**
 * The human title of an untyped tool call, or null to keep the agent's own
 * title (no recognizable tool name, or a `server: word` that may be prose).
 */
export function humanToolTitle(toolCall: ToolCall, running: boolean): HumanToolTitle | null {
  const name = toolCallName(toolCall)
  if (!name || !IDENT.test(name.tool)) return null
  const input =
    toolCall.rawInput && typeof toolCall.rawInput === 'object'
      ? (toolCall.rawInput as Record<string, unknown>)
      : null
  const troupe = name.server !== null && TROUPE_SERVERS.has(name.server.toLowerCase())
  const known =
    name.server === null
      ? NATIVE_TOOLS[name.tool]
      : troupe && Object.hasOwn(TROUPE_TOOLS, name.tool)
        ? TROUPE_TOOLS[name.tool]
        : undefined
  if (known) {
    const verb = running ? known.running : known.done
    const primary = known.primary(input)
    // With nothing to name, the phrase itself is the row's subject.
    return primary
      ? { verb, primary, detail: null, icon: known.icon }
      : { verb: '', primary: verb, detail: null, icon: known.icon }
  }
  if (name.server === null) return null
  if (troupe) return { verb: '', primary: sentence(name.tool), detail: null, icon: 'mcp' }
  // A one-word `server: tool` title may be prose; only a snake/kebab tool reads as a tool.
  if (name.loose && !/[_-]/.test(name.tool)) return null
  return { verb: '', primary: sentence(name.tool), detail: name.server, icon: 'mcp' }
}
