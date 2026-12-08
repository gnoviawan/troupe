/**
 * Icons for configured MCP servers (`POST /mcp-servers/icons` and the desktop
 * `mcp_server_icons_resolve` command). The host resolves a `data:` URI. This
 * module asks once per server list and keeps the answer for the Connectors
 * menu and tool-call rows. A miss stays a letter tile or the plug glyph.
 *
 * The request carries no secret: no headers, env, or token.
 */

import type { IpcResult } from '@shared/types/ipc.types'
import type { StoredMcpServer } from '@/lib/acp-mcp-persistence'
import { postJson } from '@/lib/ipc/http'
import { invokeIpc } from '@/lib/ipc/tauri'
import { isTauriContext } from '@/lib/tauri-runtime'

/** What an MCP server said about itself in `initialize`, trimmed by the host. */
export interface McpServerInfo {
  title?: string
  websiteUrl?: string
  icons?: Array<{ src: string; mimeType?: string; sizes?: string[]; theme?: string }>
}

export interface IconQuery {
  id: string
  type?: string
  url?: string
  catalogName?: string
  serverInfo?: McpServerInfo
}

/** How long a failed ask waits before the next one. Not on every render. */
export const ICON_RETRY_MS = 5_000

/** Lowercase, and every character outside `[a-z0-9_-]` becomes `_`. */
export function normalizeServerName(name: string): string {
  return Array.from(name)
    .map((ch) => {
      const lower = ch.toLowerCase()
      return /[a-z0-9_-]/.test(lower) ? lower : '_'
    })
    .join('')
}

function text(value: unknown): string | undefined {
  return typeof value === 'string' && value.length > 0 ? value : undefined
}

/** The probe's `serverInfo`, or null when it is not that object. */
export function serverInfoOf(value: unknown): McpServerInfo | null {
  if (typeof value !== 'object' || value === null) return null
  const raw = value as Record<string, unknown>
  const info: McpServerInfo = {}
  const title = text(raw.title)
  const websiteUrl = text(raw.websiteUrl)
  if (title) info.title = title
  if (websiteUrl) info.websiteUrl = websiteUrl
  if (Array.isArray(raw.icons)) {
    const icons = raw.icons.flatMap((icon) => {
      if (typeof icon !== 'object' || icon === null) return []
      const row = icon as Record<string, unknown>
      const src = text(row.src)
      if (!src) return []
      return [
        {
          src,
          ...(text(row.mimeType) ? { mimeType: text(row.mimeType) } : {}),
          ...(Array.isArray(row.sizes)
            ? { sizes: row.sizes.filter((s) => typeof s === 'string') }
            : {}),
          ...(text(row.theme) ? { theme: text(row.theme) } : {})
        }
      ]
    })
    if (icons.length > 0) info.icons = icons
  }
  return info.title || info.websiteUrl || info.icons ? info : null
}

/** One server for the icon route. Headers, env and tokens are not copied. */
export function iconQuery(
  server: StoredMcpServer,
  info: McpServerInfo | undefined
): IconQuery | null {
  if (!server.id) return null
  const query: IconQuery = { id: server.id, type: server.type ?? 'stdio' }
  if ('url' in server && server.url) query.url = server.url
  if (server.catalog?.name) query.catalogName = server.catalog.name
  if (info) query.serverInfo = info
  return query
}

export function iconsFingerprint(
  servers: readonly StoredMcpServer[],
  info: ReadonlyMap<string, McpServerInfo>,
  theme: 'light' | 'dark'
): string {
  const parts = servers
    .map((server) => {
      const url = 'url' in server ? server.url : ''
      return `${server.id}|${server.type ?? 'stdio'}|${url}|${server.catalog?.name ?? ''}|${JSON.stringify(info.get(server.id) ?? null)}`
    })
    .sort()
  return `${theme}:${parts.join('\n')}`
}

/** The icon URI for a tool's server name. Two names that normalize the same get none. */
export function uriForServer(
  servers: readonly { id: string; name: string }[],
  icons: Readonly<Record<string, string | null>>,
  serverName: string
): string | undefined {
  const key = normalizeServerName(serverName)
  let found: string | undefined
  for (const server of servers) {
    if (normalizeServerName(server.name) !== key) continue
    if (found !== undefined) return undefined
    found = server.id
  }
  if (!found) return undefined
  const uri = icons[found]
  return typeof uri === 'string' ? uri : undefined
}

interface IconWire {
  dataUri?: unknown
}

function parsed(data: unknown): Record<string, string | null> | null {
  if (typeof data !== 'object' || data === null || !('icons' in data)) return null
  const icons = (data as { icons?: unknown }).icons
  if (typeof icons !== 'object' || icons === null) return null
  const out: Record<string, string | null> = {}
  for (const [id, icon] of Object.entries(icons)) {
    if (icon === null) {
      out[id] = null
      continue
    }
    const uri = (icon as IconWire).dataUri
    out[id] = typeof uri === 'string' && uri.startsWith('data:image/') ? uri : null
  }
  return out
}

/**
 * Ask the host. `null` when the request failed or the body is unreadable, so
 * the caller can retry later. A miss for one server is `null` inside the map.
 */
export async function resolveMcpServerIcons(
  servers: readonly IconQuery[],
  theme: 'light' | 'dark'
): Promise<Record<string, string | null> | null> {
  const body = { servers, theme }
  const result: IpcResult<{ icons: unknown }> = isTauriContext()
    ? await invokeIpc('mcp_server_icons_resolve', { request: body })
    : await postJson('/mcp-servers/icons', body)
  if (!result.success) return null
  return parsed(result.data)
}

let info = new Map<string, McpServerInfo>()
const listeners = new Set<() => void>()

function emit(): void {
  for (const listener of listeners) listener()
}

export function subscribeServerInfo(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

export function serverInfoSnapshot(): ReadonlyMap<string, McpServerInfo> {
  return info
}

/** Keep a connected probe's `serverInfo`. A missing one drops the previous copy. */
export function rememberServerInfo(id: string, raw: unknown): void {
  const next = serverInfoOf(raw)
  if (!next) {
    forgetServerInfo(id)
    return
  }
  const map = new Map(info)
  map.set(id, next)
  info = map
  emit()
}

export function forgetServerInfo(id: string): void {
  if (!info.has(id)) return
  const map = new Map(info)
  map.delete(id)
  info = map
  emit()
}
