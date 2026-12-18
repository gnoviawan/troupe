import type { AcpCatalog, AcpCatalogApi } from '@shared/types/acp-catalog.types'
import type { IpcResult } from '@shared/types/ipc.types'
import { cachedListCatalog, invalidateCatalogCache } from './acp-catalog-cache'
import { getAcpTransport } from './acp-transport'
import { getActiveRemoteRoute, subscribeActiveRemoteRoute } from './active-remote-route'
import { getJson, postJson } from './ipc/http'
import { ipcResultFromTransport } from './ipc/transport-result'
import { logFrontendError } from './log-api'

subscribeActiveRemoteRoute(invalidateCatalogCache)

function isRelayRoute(): boolean {
  return getActiveRemoteRoute()?.route.kind === 'relay'
}

async function readCatalog(refresh: boolean): Promise<IpcResult<AcpCatalog>> {
  if (!isRelayRoute()) {
    const query = refresh ? '?refresh=true' : ''
    return getJson<AcpCatalog>(`/acp/catalog${query}`)
  }

  const result = await ipcResultFromTransport(() => getAcpTransport().listCatalog(refresh))
  if (!result.success) {
    void logFrontendError({
      level: 'warn',
      source: 'web-acp-catalog-api',
      message: 'Could not read the agent catalog over the Troupe Connect control connection'
    })
  }
  return result
}

/** Use the authenticated control socket on relay routes, where HTTP can be disabled. */
export const webAcpCatalogApi: AcpCatalogApi = {
  listCatalog(refresh?: boolean): Promise<IpcResult<AcpCatalog>> {
    // #844: in-flight dedupe + 2s staleness window around the HTTP read.
    // Re-render-driven repeat calls (the picker/launcher/settings hooks)
    // replay the cached response instead of re-fetching. `refresh=true`
    // (user-initiated "check for updates") bypasses the window.
    return cachedListCatalog(() => readCatalog(refresh ?? false), refresh)
  },

  async setCatalogOptIn(enabled: boolean): Promise<IpcResult<void>> {
    // #844: the opt-in changes what the next catalog read returns — drop the
    // cached response so the immediate follow-up read re-fetches.
    invalidateCatalogCache()
    const result = isRelayRoute()
      ? await ipcResultFromTransport(() => getAcpTransport().setCatalogOptIn(enabled))
      : await postJson<void>('/acp/catalog/opt-in', { enabled })
    // CodeRabbit: a fetch that raced the POST may still resolve pre-toggle
    // data; invalidate again once the mutation settles so nothing stale
    // re-enters the cache window.
    invalidateCatalogCache()
    return result
  },

  async isCatalogOptedIn(): Promise<IpcResult<boolean>> {
    // TODO(CAP-6 follow-up): this infers the opt-in from catalog contents
    // (any `source: 'registry'` agent ⇒ opted-in), which conflates "opt-in is
    // on" with "the CDN fetch succeeded". A dedicated host endpoint
    // (`GET /acp/catalog/opt-in`) is the correct fix; deferred as a heavy lift
    // (needs the endpoint across all three transports + parity tests).
    const result = await readCatalog(false)
    if (!result.success) {
      return result as IpcResult<boolean>
    }
    const optedIn = result.data?.agents.some((agent) => agent.source === 'registry') ?? false
    return { success: true, data: optedIn }
  }
}
