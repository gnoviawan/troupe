import { useEffect, useState, useSyncExternalStore } from 'react'
import { logFrontendError } from '@/lib/log-api'
import {
  ICON_RETRY_MS,
  iconQuery,
  type McpServerInfo,
  resolveMcpServerIcons,
  serverInfoSnapshot,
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
 * Resolved MCP icons for the current registry. A failed ask is retried after
 * {@link ICON_RETRY_MS}, not on every render. Brand logos still win in the tile.
 */
export function useMcpServerIcons(): McpIcons {
  const servers = useAcpStore((s) => s.mcpServers)
  const loaded = useAcpStore((s) => s.mcpServersLoaded)
  const appearance = useAppearanceMode()
  const theme = appearance === 'light' ? 'light' : 'dark'
  const known = useSyncExternalStore(subscribeServerInfo, serverInfoSnapshot)
  const [icons, setIcons] = useState<Record<string, string | null>>({})

  useEffect(() => {
    if (!loaded || servers.length === 0) {
      setIcons({})
      return
    }
    let cancelled = false
    let timer = 0
    const ask = (): void => {
      const queries = servers.flatMap((server) => {
        const query = iconQuery(server, known.get(server.id))
        return query ? [query] : []
      })
      void resolveMcpServerIcons(queries, theme).then((result) => {
        if (cancelled) return
        if (!result) {
          void logFrontendError({
            level: 'warn',
            source: 'use-mcp-server-icons',
            message: `MCP icon resolve failed for ${queries.length} servers`
          })
          timer = window.setTimeout(ask, ICON_RETRY_MS)
          return
        }
        setIcons(result)
      })
    }
    ask()
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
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

export type { McpServerInfo }
