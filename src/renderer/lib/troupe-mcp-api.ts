/**
 * Troupe MCP facade: Settings → Troupe MCP reads and changes the host's
 * Troupe MCP identically from the desktop (Tauri commands) and from a browser
 * (HTTP routes). Components import from here, never `invoke` or `fetch`.
 */

import type { IpcResult } from '@shared/types/ipc.types'
import type { TroupeMcpSettingsChange, TroupeMcpStatus } from '@shared/types/troupe-mcp.types'
import { getJson, postJsonOnce } from './ipc/http'
import { invokeIpc } from './ipc/tauri'
import { logFrontendError } from './log-api'
import { isTauriContext } from './tauri-runtime'

const MCP_BASE = '/host/troupe-mcp'
const SOURCE = 'troupe-mcp-api'

export interface TroupeMcpApi {
  getStatus(): Promise<IpcResult<TroupeMcpStatus>>
  updateSettings(change: TroupeMcpSettingsChange): Promise<IpcResult<TroupeMcpStatus>>
  forgetClient(clientId: string): Promise<IpcResult<TroupeMcpStatus>>
}

export const desktopTroupeMcpApi: TroupeMcpApi = {
  getStatus: () => invokeIpc('troupe_mcp_get_status'),
  updateSettings: (change) => invokeIpc('troupe_mcp_update_settings', { change }),
  forgetClient: (clientId) => invokeIpc('troupe_mcp_forget_client', { clientId })
}

export const webTroupeMcpApi: TroupeMcpApi = {
  getStatus: () => getJson(MCP_BASE),
  updateSettings: (change) => postJsonOnce(`${MCP_BASE}/settings`, change),
  forgetClient: (clientId) => postJsonOnce(`${MCP_BASE}/clients/forget`, { clientId })
}

function transport(): TroupeMcpApi {
  return isTauriContext() ? desktopTroupeMcpApi : webTroupeMcpApi
}

function logged<T>(operation: string, result: IpcResult<T>): IpcResult<T> {
  if (!result.success) {
    void logFrontendError({
      level: 'warn',
      source: SOURCE,
      message: `${operation} failed: code=${result.code}`
    })
  }
  return result
}

export const troupeMcpApi: TroupeMcpApi = {
  // Read failures are logged once by `useTroupeMcp`, which polls this.
  getStatus: () => transport().getStatus(),
  updateSettings: async (change) =>
    logged(
      `change settings (${Object.keys(change).sort().join(',')})`,
      await transport().updateSettings(change)
    ),
  forgetClient: async (clientId) =>
    logged('forget client', await transport().forgetClient(clientId))
}
