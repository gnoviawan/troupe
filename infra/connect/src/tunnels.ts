import { type KeyedMutex, randomToken, sha256B64Url } from './crypto'
import type { ConnectStore } from './store-core'
import { type ConnectConfig, IDLE_TUNNEL_REAP_MS, type ManagedTunnelAllocation } from './types'

export interface TunnelProvider {
  provision(input: {
    githubUserId: number
    hostId: string
    originPort?: number
  }): Promise<ManagedTunnelAllocation | null>
  deprovision(input: { tunnelId: string; dnsRecordId: string | null }): Promise<void>
}

export class TunnelDeprovisionError extends Error {
  readonly dnsDeleted: boolean

  constructor(message: string, dnsDeleted: boolean) {
    super(message)
    this.dnsDeleted = dnsDeleted
  }
}

/** No-op tunnel provider when Cloudflare Named Tunnel credentials are omitted (uses LAN + E2EE Relay). */
export class RelayOnlyTunnelProvider implements TunnelProvider {
  async provision(): Promise<ManagedTunnelAllocation | null> {
    return null
  }
  async deprovision(): Promise<void> {}
}

interface CloudflareApiEnvelope<T = unknown> {
  success?: boolean
  result?: T
  errors?: Array<{ code?: number; message?: string }>
}

function isCloudflareAlreadyDeleted(status: number, body: CloudflareApiEnvelope | null): boolean {
  if (status === 404) return true
  if (!Array.isArray(body?.errors)) return false
  return body.errors.some(
    (e) => e.code === 81044 || /already deleted|not found/i.test(e.message ?? '')
  )
}

/**
 * Programmatic Cloudflare Named Tunnel allocator modeled after T3 Connect's
 * `ManagedEndpointProvider.ts`: creates a per-host tunnel + CNAME DNS record +
 * runtime token via Cloudflare v4 API, rolls back partial allocations on error,
 * and deletes idle tunnels via the serialized reaper.
 */
export class CloudflareApiTunnelProvider implements TunnelProvider {
  constructor(
    private readonly cfg: {
      apiToken: string
      accountId: string
      zoneId: string
      tunnelDomain: string
      fetchImpl?: typeof fetch
      onOrphanedTunnel?: (orphan: { tunnelId: string; dnsRecordId: string | null }) => void
    }
  ) {}

  private get fetcher(): typeof fetch {
    return this.cfg.fetchImpl ?? fetch
  }

  private headers(): Record<string, string> {
    return {
      Authorization: `Bearer ${this.cfg.apiToken}`,
      'Content-Type': 'application/json'
    }
  }

  async provision(input: {
    githubUserId: number
    hostId: string
    originPort?: number
  }): Promise<ManagedTunnelAllocation> {
    const hash = (await sha256B64Url(`${input.githubUserId}:${input.hostId}`))
      .toLowerCase()
      .replace(/[^a-z0-9]/g, '')
      .slice(0, 16)
    const tunnelName = `troupe-${hash}`
    const hostname = `${hash}.${this.cfg.tunnelDomain}`

    const createRes = await this.fetcher(
      `https://api.cloudflare.com/client/v4/accounts/${this.cfg.accountId}/cfd_tunnel`,
      {
        method: 'POST',
        headers: this.headers(),
        body: JSON.stringify({
          name: tunnelName,
          config_src: 'cloudflare',
          tunnel_secret: btoa(randomToken(32).slice(0, 32))
        })
      }
    )
    const createJson = (await createRes.json().catch(() => null)) as CloudflareApiEnvelope<{
      id?: string
      token?: string
    }> | null
    if (!createRes.ok || createJson?.success !== true || !createJson.result?.id) {
      throw new Error(`Cloudflare tunnel creation failed (${createRes.status})`)
    }
    const tunnelId = createJson.result.id
    let dnsRecordId: string | null = null

    try {
      const port = input.originPort ?? 4123
      const cfgRes = await this.fetcher(
        `https://api.cloudflare.com/client/v4/accounts/${this.cfg.accountId}/cfd_tunnel/${tunnelId}/configurations`,
        {
          method: 'PUT',
          headers: this.headers(),
          body: JSON.stringify({
            config: {
              ingress: [
                { hostname, service: `http://127.0.0.1:${port}` },
                { service: 'http_status:404' }
              ]
            }
          })
        }
      )
      const cfgJson = (await cfgRes.json().catch(() => null)) as CloudflareApiEnvelope | null
      if (!cfgRes.ok || cfgJson?.success !== true) {
        throw new Error(`Cloudflare tunnel configuration failed (${cfgRes.status})`)
      }

      const dnsRes = await this.fetcher(
        `https://api.cloudflare.com/client/v4/zones/${this.cfg.zoneId}/dns_records`,
        {
          method: 'POST',
          headers: this.headers(),
          body: JSON.stringify({
            type: 'CNAME',
            name: hostname,
            content: `${tunnelId}.cfargotunnel.com`,
            proxied: true
          })
        }
      )
      const dnsJson = (await dnsRes.json().catch(() => null)) as CloudflareApiEnvelope<{
        id?: string
      }> | null
      if (!dnsRes.ok || dnsJson?.success !== true || !dnsJson.result?.id) {
        throw new Error(`Cloudflare tunnel DNS record creation failed (${dnsRes.status})`)
      }
      dnsRecordId = dnsJson.result.id

      let tunnelToken = createJson.result.token ?? ''
      if (!tunnelToken) {
        const tokRes = await this.fetcher(
          `https://api.cloudflare.com/client/v4/accounts/${this.cfg.accountId}/cfd_tunnel/${tunnelId}/token`,
          { headers: this.headers() }
        )
        const tokJson = (await tokRes
          .json()
          .catch(() => null)) as CloudflareApiEnvelope<string> | null
        if (
          !tokRes.ok ||
          tokJson?.success === false ||
          typeof tokJson?.result !== 'string' ||
          tokJson.result.length === 0
        ) {
          throw new Error(`Cloudflare tunnel token fetch failed (${tokRes.status})`)
        }
        tunnelToken = tokJson.result
      }

      return { tunnelId, hostname, dnsRecordId, tunnelToken }
    } catch (stageErr) {
      try {
        await this.deprovision({ tunnelId, dnsRecordId })
      } catch (rollbackErr) {
        const remainingDns =
          rollbackErr instanceof TunnelDeprovisionError && rollbackErr.dnsDeleted
            ? null
            : dnsRecordId
        this.cfg.onOrphanedTunnel?.({ tunnelId, dnsRecordId: remainingDns })
      }
      throw stageErr
    }
  }

  async deprovision(input: { tunnelId: string; dnsRecordId: string | null }): Promise<void> {
    let dnsDeleted = !input.dnsRecordId
    if (input.dnsRecordId) {
      let dnsRes: Response
      try {
        dnsRes = await this.fetcher(
          `https://api.cloudflare.com/client/v4/zones/${this.cfg.zoneId}/dns_records/${input.dnsRecordId}`,
          { method: 'DELETE', headers: this.headers() }
        )
      } catch (err) {
        throw new TunnelDeprovisionError(
          `Cloudflare DNS record deletion network error: ${err instanceof Error ? err.message : String(err)}`,
          false
        )
      }
      const dnsJson = (await dnsRes.json().catch(() => null)) as CloudflareApiEnvelope | null
      if (
        !isCloudflareAlreadyDeleted(dnsRes.status, dnsJson) &&
        (!dnsRes.ok || dnsJson?.success !== true)
      ) {
        throw new TunnelDeprovisionError(
          `Cloudflare DNS record deletion failed (${dnsRes.status})`,
          false
        )
      }
      dnsDeleted = true
    }

    let tunRes: Response
    try {
      tunRes = await this.fetcher(
        `https://api.cloudflare.com/client/v4/accounts/${this.cfg.accountId}/cfd_tunnel/${input.tunnelId}?cascade=true`,
        { method: 'DELETE', headers: this.headers() }
      )
    } catch (err) {
      throw new TunnelDeprovisionError(
        `Cloudflare tunnel deletion network error: ${err instanceof Error ? err.message : String(err)}`,
        dnsDeleted && Boolean(input.dnsRecordId)
      )
    }
    const tunJson = (await tunRes.json().catch(() => null)) as CloudflareApiEnvelope | null
    if (
      !isCloudflareAlreadyDeleted(tunRes.status, tunJson) &&
      (!tunRes.ok || tunJson?.success !== true)
    ) {
      throw new TunnelDeprovisionError(
        `Cloudflare tunnel deletion failed (${tunRes.status})`,
        dnsDeleted && Boolean(input.dnsRecordId)
      )
    }
  }
}

export function createTunnelProvider(
  config: ConnectConfig,
  options?: {
    fetchImpl?: typeof fetch
    onOrphanedTunnel?: (orphan: { tunnelId: string; dnsRecordId: string | null }) => void
  }
): TunnelProvider {
  if (
    config.cloudflareApiToken &&
    config.cloudflareAccountId &&
    config.cloudflareTunnelZoneId &&
    config.cloudflareTunnelDomain
  ) {
    return new CloudflareApiTunnelProvider({
      apiToken: config.cloudflareApiToken,
      accountId: config.cloudflareAccountId,
      zoneId: config.cloudflareTunnelZoneId,
      tunnelDomain: config.cloudflareTunnelDomain,
      fetchImpl: options?.fetchImpl,
      onOrphanedTunnel: options?.onOrphanedTunnel
    })
  }
  return new RelayOnlyTunnelProvider()
}

const inFlightReapers = new WeakSet<ConnectStore>()

export async function reapIdleTunnels(
  store: ConnectStore,
  tunnels: TunnelProvider,
  nowMs: number,
  idleThresholdMs = IDLE_TUNNEL_REAP_MS,
  hostLocks?: KeyedMutex
): Promise<number> {
  if (inFlightReapers.has(store)) {
    return 0
  }
  inFlightReapers.add(store)
  try {
    let reaped = 0

    for (const orphan of store.listOrphanTunnels()) {
      try {
        await tunnels.deprovision({
          tunnelId: orphan.tunnelId,
          dnsRecordId: orphan.dnsRecordId
        })
        store.removeOrphanTunnel(orphan.tunnelId)
        reaped++
      } catch (err) {
        if ((err as { dnsDeleted?: boolean })?.dnsDeleted) {
          store.clearOrphanTunnelDns(orphan.tunnelId)
        }
      }
    }

    const cutoffMs = nowMs - idleThresholdMs
    const idleHosts = store.listIdleTunnelHosts(cutoffMs)
    for (const candidate of idleHosts) {
      const reapHost = async () => {
        const current = store.getHost(candidate.hostId)
        if (!current?.managedTunnelId || current.lastSeenAtMs >= cutoffMs) {
          return
        }
        try {
          await tunnels.deprovision({
            tunnelId: current.managedTunnelId,
            dnsRecordId: current.managedDnsRecordId
          })
          if (store.clearManagedTunnel(current.hostId, nowMs, current.managedTunnelId)) {
            reaped++
          }
        } catch (err) {
          if ((err as { dnsDeleted?: boolean })?.dnsDeleted) {
            store.clearManagedDnsRecord(current.hostId, current.managedTunnelId)
          }
        }
      }

      if (hostLocks) {
        await hostLocks.run(candidate.hostId, reapHost)
      } else {
        await reapHost()
      }
    }

    return reaped
  } finally {
    inFlightReapers.delete(store)
  }
}
