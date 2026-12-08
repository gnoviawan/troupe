import { useEffect, useSyncExternalStore } from 'react'
import {
  ensureResolvedIcons,
  resolvedIconsSnapshot,
  serverInfoSnapshot,
  subscribeResolvedIcons,
  subscribeServerInfo,
  uriForServer
} from '@/lib/mcp-server-icons'
import { useAcpStore } from '@/stores/acp-store'
import { useAppearanceMode } from '@/stores/app-settings-store'

export interface McpIcons {
  /** A ready `data:` URI for this server id, when the host resolved one. */
  byId: (id: string) => string | undefined
  /** The same URI matched on the server name a tool call carries. */
  byName: (name: string) => string | undefined
}

const none: McpIcons = {
  byId: () => undefined,
  byName: () => undefined
}

/**
 * Resolved MCP icons for the current registry. Every card and the Connectors
 * button share one ask. A failed ask is retried later, not on every render.
 * Brand logos still win in the tile.
 */
export function useMcpServerIcons(): McpIcons {
  const servers = useAcpStore((s) => s.mcpServers)
  const loaded = useAcpStore((s) => s.mcpServersLoaded)
  const appearance = useAppearanceMode()
  const theme = appearance === 'light' ? 'light' : 'dark'
  const known = useSyncExternalStore(subscribeServerInfo, serverInfoSnapshot)
  const icons = useSyncExternalStore(subscribeResolvedIcons, resolvedIconsSnapshot)

  useEffect(() => {
    ensureResolvedIcons(servers, known, theme, loaded)
  }, [servers, known, theme, loaded])

  if (!loaded) return none
  return {
    byId: (id) => {
      const uri = icons[id]
      return typeof uri === 'string' ? uri : undefined
    },
    byName: (name) => uriForServer(servers, icons, name)
  }
}
