import { randomToken, sha256B64Url } from './crypto'
import type { SqliteConnectStore } from './store'
import { type ConnectConfig, IDLE_TUNNEL_REAP_MS, type ManagedTunnelAllocation } from './types'

export interface TunnelProvider {
  provision(input: {
    githubUserId: number
    hostId: string
    originPort?: number
  }): Promise<ManagedTunnelAllocation | null>
  deprovision(input: { tunnelId: string; dnsRecordId: string | null }): Promise<void>
}

/** No-op tunnel provider when Cloudflare Named Tunnel credentials are omitted (uses LAN + E2EE Relay). */
export class RelayOnlyTunnelProvider implements TunnelProvider {
  async provision(): Promise<ManagedTunnelAllocation | null> {
    return null
  }
  async deprovision(): Promise<void> {}
}

/**
 * Programmatic Cloudflare Named Tunnel allocator modeled after T3 Connect's
 * `ManagedEndpointProvider.ts`: creates a per-host tunnel + CNAME DNS record +
 * runtime token via Cloudflare v4 API, and deletes idle tunnels via the reaper.
 */
export class CloudflareApiTunnelProvider implements TunnelProvider {
  constructor(
    private readonly cfg: {
      apiToken: string
      accountId: string
      zoneId: string
      tunnelDomain: string
      fetchImpl?: typeof fetch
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
    const createJson = (await createRes.json()) as {
      success: boolean
      result?: { id: string; token?: string }
    }
    if (!createRes.ok || !createJson.success || !createJson.result?.id) {
      throw new Error(`Cloudflare tunnel creation failed (${createRes.status})`)
    }
    const tunnelId = createJson.result.id

    const port = input.originPort ?? 4123
    await this.fetcher(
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
    const dnsJson = (await dnsRes.json()) as { success: boolean; result?: { id: string } }
    const dnsRecordId = dnsJson.result?.id ?? ''

    let tunnelToken = createJson.result.token ?? ''
    if (!tunnelToken) {
      const tokRes = await this.fetcher(
        `https://api.cloudflare.com/client/v4/accounts/${this.cfg.accountId}/cfd_tunnel/${tunnelId}/token`,
        { headers: this.headers() }
      )
      const tokJson = (await tokRes.json()) as { result?: string }
      tunnelToken = tokJson.result ?? ''
    }

    return { tunnelId, hostname, dnsRecordId, tunnelToken }
  }

  async deprovision(input: { tunnelId: string; dnsRecordId: string | null }): Promise<void> {
    if (input.dnsRecordId) {
      await this.fetcher(
        `https://api.cloudflare.com/client/v4/zones/${this.cfg.zoneId}/dns_records/${input.dnsRecordId}`,
        { method: 'DELETE', headers: this.headers() }
      ).catch(() => undefined)
    }
    await this.fetcher(
      `https://api.cloudflare.com/client/v4/accounts/${this.cfg.accountId}/cfd_tunnel/${input.tunnelId}?cascade=true`,
      { method: 'DELETE', headers: this.headers() }
    ).catch(() => undefined)
  }
}

export function createTunnelProvider(config: ConnectConfig): TunnelProvider {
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
      tunnelDomain: config.cloudflareTunnelDomain
    })
  }
  return new RelayOnlyTunnelProvider()
}

export async function reapIdleTunnels(
  store: SqliteConnectStore,
  tunnels: TunnelProvider,
  nowMs: number,
  idleThresholdMs = IDLE_TUNNEL_REAP_MS
): Promise<number> {
  const idleHosts = store.listIdleTunnelHosts(nowMs - idleThresholdMs)
  let reaped = 0
  for (const host of idleHosts) {
    if (!host.managedTunnelId) continue
    await tunnels.deprovision({
      tunnelId: host.managedTunnelId,
      dnsRecordId: host.managedDnsRecordId
    })
    store.clearManagedTunnel(host.hostId, nowMs)
    reaped++
  }
  return reaped
}
