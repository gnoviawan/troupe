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

/** No-op provisioner when Cloudflare Named Tunnel credentials are omitted (uses LAN + E2EE Relay); refuses silent deprovision so cleanup IDs are preserved if credentials are temporarily absent. */
export class RelayOnlyTunnelProvider implements TunnelProvider {
  async provision(): Promise<ManagedTunnelAllocation | null> {
    return null
  }
  async deprovision(_input?: { tunnelId: string; dnsRecordId: string | null }): Promise<void> {
    throw new Error(
      'Managed tunnel deprovision requires Cloudflare credentials; refusing no-op delete in relay-only mode'
    )
  }
}

export const CLOUDFLARE_API_TIMEOUT_MS = 15_000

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
      requestTimeoutMs?: number
      fetchImpl?: typeof fetch
      onOrphanedTunnel?: (orphan: { tunnelId: string; dnsRecordId: string | null }) => void
    }
  ) {}

  // Workers throws "Illegal invocation" when the platform fetch runs with a
  // `this` other than the global, so it is never called as a method here.
  private fetcher(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
    const fetchImpl = this.cfg.fetchImpl ?? fetch
    return fetchImpl(input, init)
  }

  private headers(): Record<string, string> {
    return {
      Authorization: `Bearer ${this.cfg.apiToken}`,
      'Content-Type': 'application/json'
    }
  }

  private async fetchEnvelope<T = unknown>(
    url: string,
    init?: RequestInit,
    throwOnMalformedBody = false
  ): Promise<{ status: number; ok: boolean; body: CloudflareApiEnvelope<T> | null }> {
    const timeoutMs = this.cfg.requestTimeoutMs ?? CLOUDFLARE_API_TIMEOUT_MS
    const controller = new AbortController()
    let timer: ReturnType<typeof setTimeout> | undefined
    const timeoutPromise = new Promise<never>((_, reject) => {
      timer = setTimeout(() => {
        const err = new Error(`Cloudflare API request timed out after ${timeoutMs}ms`)
        controller.abort(err)
        reject(err)
      }, timeoutMs)
    })

    try {
      return await Promise.race([
        (async () => {
          const res = await this.fetcher(url, { ...init, signal: controller.signal })
          let body: CloudflareApiEnvelope<T> | null = null
          if (typeof res.text === 'function') {
            const text = await res.text()
            if (text) {
              try {
                body = JSON.parse(text) as CloudflareApiEnvelope<T>
              } catch (parseErr) {
                if (throwOnMalformedBody) throw parseErr
                body = null
              }
            }
          } else {
            body = (await res.json().catch((parseErr) => {
              if (throwOnMalformedBody) throw parseErr
              return null
            })) as CloudflareApiEnvelope<T> | null
          }
          return { status: res.status, ok: res.ok, body }
        })(),
        timeoutPromise
      ])
    } finally {
      if (timer !== undefined) clearTimeout(timer)
    }
  }

  private async lookupTunnelIdByName(tunnelName: string): Promise<string | null> {
    try {
      const { ok, body } = await this.fetchEnvelope<Array<{ id?: unknown; name?: unknown }>>(
        `https://api.cloudflare.com/client/v4/accounts/${this.cfg.accountId}/cfd_tunnel?name=${encodeURIComponent(tunnelName)}&is_deleted=false`,
        { headers: this.headers() }
      )
      if (!ok || !Array.isArray(body?.result)) return null
      for (const item of body.result) {
        if (
          typeof item?.id === 'string' &&
          item.id.length > 0 &&
          (!item.name || item.name === tunnelName)
        ) {
          return item.id
        }
      }
      return null
    } catch {
      return null
    }
  }

  private async lookupDnsRecordIdByHostname(hostname: string): Promise<string | null> {
    try {
      const { ok, body } = await this.fetchEnvelope<Array<{ id?: unknown; name?: unknown }>>(
        `https://api.cloudflare.com/client/v4/zones/${this.cfg.zoneId}/dns_records?type=CNAME&name=${encodeURIComponent(hostname)}`,
        { headers: this.headers() }
      )
      if (!ok || !Array.isArray(body?.result)) return null
      const lowerExpected = hostname.toLowerCase()
      for (const item of body.result) {
        if (
          typeof item?.id === 'string' &&
          item.id.length > 0 &&
          (typeof item.name !== 'string' || item.name.toLowerCase() === lowerExpected)
        ) {
          return item.id
        }
      }
      return null
    } catch {
      return null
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
    const nonce =
      randomToken(6)
        .toLowerCase()
        .replace(/[^a-z0-9]/g, '')
        .slice(0, 6) || '0'
    const tunnelName = `troupe-${hash}-${nonce}`
    const hostname = `${hash}.${this.cfg.tunnelDomain}`

    let tunnelId: string | null = null
    let dnsRecordId: string | null = null

    try {
      let createOut: {
        status: number
        ok: boolean
        body: CloudflareApiEnvelope<{ id?: string; token?: string }> | null
      }
      try {
        createOut = await this.fetchEnvelope<{ id?: string; token?: string }>(
          `https://api.cloudflare.com/client/v4/accounts/${this.cfg.accountId}/cfd_tunnel`,
          {
            method: 'POST',
            headers: this.headers(),
            body: JSON.stringify({
              name: tunnelName,
              config_src: 'cloudflare',
              tunnel_secret: btoa(randomToken(32).slice(0, 32))
            })
          },
          true
        )
      } catch (postErr) {
        tunnelId = await this.lookupTunnelIdByName(tunnelName)
        throw postErr
      }

      if (!createOut.ok || createOut.body?.success !== true || !createOut.body.result?.id) {
        throw new Error(`Cloudflare tunnel creation failed (${createOut.status})`)
      }
      tunnelId = createOut.body.result.id

      const port = input.originPort ?? 4123
      const cfgOut = await this.fetchEnvelope(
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
      if (!cfgOut.ok || cfgOut.body?.success !== true) {
        throw new Error(`Cloudflare tunnel configuration failed (${cfgOut.status})`)
      }

      let dnsOut: {
        status: number
        ok: boolean
        body: CloudflareApiEnvelope<{ id?: string }> | null
      }
      try {
        dnsOut = await this.fetchEnvelope<{ id?: string }>(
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
          },
          true
        )
      } catch (dnsPostErr) {
        dnsRecordId = await this.lookupDnsRecordIdByHostname(hostname)
        throw dnsPostErr
      }

      if (!dnsOut.ok || dnsOut.body?.success !== true || !dnsOut.body.result?.id) {
        throw new Error(`Cloudflare tunnel DNS record creation failed (${dnsOut.status})`)
      }
      dnsRecordId = dnsOut.body.result.id

      let tunnelToken = createOut.body.result.token ?? ''
      if (!tunnelToken) {
        const tokOut = await this.fetchEnvelope<string>(
          `https://api.cloudflare.com/client/v4/accounts/${this.cfg.accountId}/cfd_tunnel/${tunnelId}/token`,
          { headers: this.headers() }
        )
        if (
          !tokOut.ok ||
          tokOut.body?.success === false ||
          typeof tokOut.body?.result !== 'string' ||
          tokOut.body.result.length === 0
        ) {
          throw new Error(`Cloudflare tunnel token fetch failed (${tokOut.status})`)
        }
        tunnelToken = tokOut.body.result
      }

      return { tunnelId, hostname, dnsRecordId, tunnelToken }
    } catch (stageErr) {
      if (tunnelId) {
        try {
          await this.deprovision({ tunnelId, dnsRecordId })
        } catch (rollbackErr) {
          const remainingDns =
            rollbackErr instanceof TunnelDeprovisionError && rollbackErr.dnsDeleted
              ? null
              : dnsRecordId
          this.cfg.onOrphanedTunnel?.({ tunnelId, dnsRecordId: remainingDns })
        }
      }
      throw stageErr
    }
  }

  async deprovision(input: { tunnelId: string; dnsRecordId: string | null }): Promise<void> {
    let dnsDeleted = !input.dnsRecordId
    if (input.dnsRecordId) {
      let dnsOut: { status: number; ok: boolean; body: CloudflareApiEnvelope | null }
      try {
        dnsOut = await this.fetchEnvelope(
          `https://api.cloudflare.com/client/v4/zones/${this.cfg.zoneId}/dns_records/${input.dnsRecordId}`,
          { method: 'DELETE', headers: this.headers() }
        )
      } catch (err) {
        throw new TunnelDeprovisionError(
          `Cloudflare DNS record deletion network error: ${err instanceof Error ? err.message : String(err)}`,
          false
        )
      }
      if (
        !isCloudflareAlreadyDeleted(dnsOut.status, dnsOut.body) &&
        (!dnsOut.ok || dnsOut.body?.success !== true)
      ) {
        throw new TunnelDeprovisionError(
          `Cloudflare DNS record deletion failed (${dnsOut.status})`,
          false
        )
      }
      dnsDeleted = true
    }

    let tunOut: { status: number; ok: boolean; body: CloudflareApiEnvelope | null }
    try {
      tunOut = await this.fetchEnvelope(
        `https://api.cloudflare.com/client/v4/accounts/${this.cfg.accountId}/cfd_tunnel/${input.tunnelId}?cascade=true`,
        { method: 'DELETE', headers: this.headers() }
      )
    } catch (err) {
      throw new TunnelDeprovisionError(
        `Cloudflare tunnel deletion network error: ${err instanceof Error ? err.message : String(err)}`,
        dnsDeleted && Boolean(input.dnsRecordId)
      )
    }
    if (
      !isCloudflareAlreadyDeleted(tunOut.status, tunOut.body) &&
      (!tunOut.ok || tunOut.body?.success !== true)
    ) {
      throw new TunnelDeprovisionError(
        `Cloudflare tunnel deletion failed (${tunOut.status})`,
        dnsDeleted && Boolean(input.dnsRecordId)
      )
    }
  }
}

export function createTunnelProvider(
  config: ConnectConfig,
  options?: {
    fetchImpl?: typeof fetch
    requestTimeoutMs?: number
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
      requestTimeoutMs: options?.requestTimeoutMs,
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
        const tunnelId = current.managedTunnelId
        try {
          await tunnels.deprovision({
            tunnelId,
            dnsRecordId: current.managedDnsRecordId
          })
          if (store.clearManagedTunnel(current.hostId, nowMs, tunnelId)) {
            reaped++
          }
        } catch (err) {
          const dnsDeletedInAttempt = Boolean((err as { dnsDeleted?: boolean })?.dnsDeleted)
          const dnsAlreadyGone =
            dnsDeletedInAttempt ||
            (current.managedDnsRecordId === null && err instanceof TunnelDeprovisionError)
          if (dnsAlreadyGone) {
            store.transaction(() => {
              store.enqueueOrphanTunnel({ tunnelId, dnsRecordId: null }, nowMs)
              store.clearManagedTunnel(current.hostId, nowMs, tunnelId)
            })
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
