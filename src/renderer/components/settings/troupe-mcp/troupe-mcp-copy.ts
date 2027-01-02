/**
 * Words and pure helpers for Settings → Troupe MCP, kept apart from the
 * components so tests and the search index share them.
 */

import type { TroupeMcpActivity, TroupeMcpClient } from '@shared/types/troupe-mcp.types'

/** Switch ids (their rows are `rowId(id)`) and card ids for search jumps. */
export const TROUPE_MCP_ANCHORS = {
  enabled: 'troupe-mcp-enabled',
  endpoint: 'settings-troupe-mcp-endpoint',
  approvals: 'troupe-mcp-approvals',
  clients: 'settings-troupe-mcp-clients',
  connect: 'settings-troupe-mcp-connect'
} as const

/** The AI apps named under "Works with". Any MCP app works. */
export const WORKS_WITH = [
  'Claude Code',
  'Cursor',
  'Codex',
  'Gemini CLI',
  'Claude Desktop',
  'ChatGPT'
]

const PROMPT_STEPS = `1. Add it to your own MCP settings for all my projects.
2. If you can't add it yourself, give me the exact steps for this app.
3. Reload, or tell me to restart you. Then call troupe-app's list_projects and tell me how many projects you see.`

/**
 * The one prompt for every AI app. It never holds the token: on this
 * computer the helper finds it, and a remote app reads it from its own
 * environment.
 */
export function connectPrompt(
  target: { kind: 'local'; command: string } | { kind: 'remote'; url: string }
): string {
  const details =
    target.kind === 'local'
      ? `Name:     troupe-app\nCommand:  ${target.command}`
      : `Name:     troupe-app\nURL:      ${target.url}\nToken:    read it from the TROUPE_TOKEN env variable (send it as a Bearer token)`
  return `Connect yourself to my Troupe app with MCP, then check it works.\n\n${details}\n\n${PROMPT_STEPS}`
}

/** What each tool call reads as in the activity log. */
const TOOL_LABELS: Record<string, string> = {
  list_projects: 'Listed projects',
  list_agents: 'Listed agents',
  list_threads: 'Listed chats',
  get_thread_status: 'Checked status',
  read_thread: 'Read a chat',
  start_thread: 'Started a chat',
  send_to_thread: 'Sent a message',
  cancel_thread: 'Stopped a turn',
  list_pending_approvals: 'Checked approvals',
  respond_approval: 'Answered approval'
}

export function toolLabel(tool: string): string {
  return Object.hasOwn(TOOL_LABELS, tool) ? TOOL_LABELS[tool] : tool
}

/** Two-letter badge for an app: "claude-code" → "CC", "cursor" → "Cu". */
export function clientInitials(name: string): string {
  const words = name.split(/[\s\-_.]+/).filter(Boolean)
  if (words.length >= 2) return `${words[0][0]}${words[1][0]}`.toUpperCase()
  const word = words[0] ?? '?'
  return `${word[0].toUpperCase()}${word.slice(1, 2)}`
}

export function clockTime(ms: number): string {
  // The Rune client prints the same `4:30 AM` (`ids::clock_time`).
  return new Date(ms).toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit' })
}

/** "this computer" or "remote · 203.0.113.24", then since/last seen. */
export function clientWhere(client: TroupeMcpClient): string {
  const via =
    client.transport === 'local'
      ? 'This computer'
      : `Remote · ${client.address ?? 'unknown address'}`
  const when = client.active
    ? `since ${clockTime(client.firstSeenMs)}`
    : `last seen ${clockTime(client.lastSeenMs)}`
  return `${via} · ${when}`
}

/** "2 active · 1 idle", or `null` with no apps. */
export function clientsSummary(clients: TroupeMcpClient[]): string | null {
  if (clients.length === 0) return null
  const active = clients.filter((client) => client.active).length
  const idle = clients.length - active
  return [active > 0 ? `${active} active` : null, idle > 0 ? `${idle} idle` : null]
    .filter(Boolean)
    .join(' · ')
}

/** Human-friendly message when the host cannot be reached over HTTP. */
export const SERVER_UNREACHABLE_ERROR =
  'Could not reach Troupe. Check that the server is running and try again.'

/** Turn an IPC/HTTP failure into words suited for the Settings → Troupe MCP banner. */
export function describeTroupeMcpError(failure: { code: string; error: string }): string {
  if (failure.code === 'NETWORK_ERROR') return SERVER_UNREACHABLE_ERROR
  return failure.error
}

/**
 * The newest successful list_projects call: the prompt's own check, so the
 * page can say the connection works.
 */
export function verifiedCall(activity: TroupeMcpActivity[]): TroupeMcpActivity | null {
  return activity.find((entry) => entry.tool === 'list_projects' && entry.ok) ?? null
}
