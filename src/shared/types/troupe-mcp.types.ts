/**
 * Troupe MCP settings contract: what Settings → Troupe MCP reads and changes
 * on a host. Mirrors `McpStatus`, `SettingsChange`, `ConnectedClient` and
 * `ActivityEntry` in `src-tauri/src/web/troupe_mcp/`.
 */

/** How an AI app reached the host: the desktop's own listener or the web address. */
export type TroupeMcpTransport = 'local' | 'remote'

export interface TroupeMcpClient {
  /** Stable while the host runs; pass it to `forgetClient`. */
  id: string
  /** The name the app sent. Any app holding the token can claim any name. */
  name: string
  version: string | null
  transport: TroupeMcpTransport
  /** Where a remote app called from. */
  address: string | null
  firstSeenMs: number
  lastSeenMs: number
  /** Seen within the last two minutes. */
  active: boolean
  toolCalls: number
  lastTool: string | null
}

export interface TroupeMcpActivity {
  atMs: number
  clientId: string
  clientName: string
  tool: string
  threadId: string | null
  /** `false` when the call was refused or failed. */
  ok: boolean
}

export interface TroupeMcpLocal {
  /** Where the desktop's listener serves now; `null` while off or failed. */
  port: number | null
  /** The saved port was taken, so it listens on a fallback. */
  fellBack: boolean
  /** Why it is not listening although Troupe MCP is on. */
  error: string | null
  /** What an AI app on this computer runs to connect. */
  helperCommand: string | null
}

export interface TroupeMcpStatus {
  enabled: boolean
  allowApprovals: boolean
  /** The saved local port. */
  port: number
  /** Where `/mcp` is served on this host's web address. */
  path: string
  /** `null` on a host without a local listener (plain troupe-server). */
  local: TroupeMcpLocal | null
  clients: TroupeMcpClient[]
  /** Recent tool calls, newest first. */
  activity: TroupeMcpActivity[]
  /** Whether this device may change the settings; `false` for a view-only remote viewer. */
  canChange: boolean
  /** This device runs beside the host's local listener, so AI apps here use the helper. */
  sameComputer: boolean
  /** Why the settings in effect are not saved (they reset on restart); saving again clears it. */
  notSaved: string | null
}

/** Fields left out stay as they are. */
export interface TroupeMcpSettingsChange {
  enabled?: boolean
  allowApprovals?: boolean
  port?: number
}

/** Refusal codes the service returns besides transport ones. */
export type TroupeMcpErrorCode =
  | 'CAPABILITY_UNAVAILABLE'
  | 'INVALID_PORT'
  | 'NOT_SAVED'
  | 'INVALID_REQUEST'
  | 'FORBIDDEN'
