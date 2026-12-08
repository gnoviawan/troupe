import { Database } from 'bun:sqlite'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import type {
  AccountEntitlement,
  AdvertisedRouteRecord,
  ConnectUser,
  HostLinkRequestRecord,
  HostRecord,
  ManagedTunnelAllocation,
  PlanTier
} from './types'

export class HostLimitExceededError extends Error {
  readonly code = 'HOST_LIMIT_EXCEEDED'
  readonly plan: PlanTier
  readonly maxHosts: number
  readonly activeHosts: number

  constructor(plan: PlanTier, maxHosts: number, activeHosts: number) {
    super(
      `Your ${plan} plan supports up to ${maxHosts} connected computers (${activeHosts} in use). Remove an unused computer or upgrade your plan.`
    )
    this.plan = plan
    this.maxHosts = maxHosts
    this.activeHosts = activeHosts
  }
}

export interface UpsertHostInput {
  hostId: string
  githubUserId: number
  displayName: string
  publicSpki: string
  hostLinkTokenHash: string
  e2eeOnly: boolean
  routes: AdvertisedRouteRecord[]
  repos: string[]
  nowMs: number
  defaultMaxHosts: number
}

export class SqliteConnectStore {
  readonly db: Database

  constructor(filename = ':memory:') {
    this.db = new Database(filename)
    this.db.exec('PRAGMA journal_mode = WAL;')
    this.db.exec('PRAGMA foreign_keys = ON;')
    const sql = readFileSync(join(import.meta.dir, '../migrations/0001_init.sql'), 'utf8')
    this.db.exec(sql)
  }

  close(): void {
    this.db.close()
  }

  upsertUser(input: {
    githubUserId: number
    githubLogin: string
    avatarUrl?: string | null
    githubAccessToken?: string | null
    githubInstallationId?: number | null
    nowMs: number
    defaultMaxHosts: number
  }): ConnectUser {
    this.db
      .query(
        `INSERT INTO users (github_user_id, github_login, avatar_url, github_access_token, github_installation_id, created_at_ms, updated_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
         ON CONFLICT(github_user_id) DO UPDATE SET
           github_login = excluded.github_login,
           avatar_url = COALESCE(excluded.avatar_url, users.avatar_url),
           github_access_token = COALESCE(excluded.github_access_token, users.github_access_token),
           github_installation_id = COALESCE(excluded.github_installation_id, users.github_installation_id),
           updated_at_ms = excluded.updated_at_ms`
      )
      .run(
        input.githubUserId,
        input.githubLogin,
        input.avatarUrl ?? null,
        input.githubAccessToken ?? null,
        input.githubInstallationId ?? null,
        input.nowMs
      )

    this.db
      .query(
        `INSERT INTO account_entitlements (github_user_id, plan, max_hosts, updated_at_ms)
         VALUES (?1, 'free', ?2, ?3)
         ON CONFLICT(github_user_id) DO NOTHING`
      )
      .run(input.githubUserId, input.defaultMaxHosts, input.nowMs)

    return this.getUser(input.githubUserId)!
  }

  getUser(githubUserId: number): ConnectUser | null {
    const row = this.db
      .query('SELECT * FROM users WHERE github_user_id = ?1')
      .get(githubUserId) as Record<string, unknown> | null
    if (!row) return null
    return {
      githubUserId: Number(row.github_user_id),
      githubLogin: String(row.github_login),
      avatarUrl: (row.avatar_url as string | null) ?? null,
      githubAccessToken: (row.github_access_token as string | null) ?? null,
      githubInstallationId:
        row.github_installation_id != null ? Number(row.github_installation_id) : null,
      createdAtMs: Number(row.created_at_ms),
      updatedAtMs: Number(row.updated_at_ms)
    }
  }

  createSession(sessionId: string, githubUserId: number, nowMs: number, ttlMs: number): void {
    this.db
      .query(
        'INSERT INTO sessions (session_id, github_user_id, expires_at_ms, created_at_ms) VALUES (?1, ?2, ?3, ?4)'
      )
      .run(sessionId, githubUserId, nowMs + ttlMs, nowMs)
  }

  deleteSession(sessionId: string): void {
    this.db.query('DELETE FROM sessions WHERE session_id = ?1').run(sessionId)
  }

  getUserBySession(sessionId: string, nowMs: number): ConnectUser | null {
    const row = this.db
      .query('SELECT github_user_id, expires_at_ms FROM sessions WHERE session_id = ?1')
      .get(sessionId) as { github_user_id: number; expires_at_ms: number } | null
    if (!row) return null
    if (row.expires_at_ms < nowMs) {
      this.deleteSession(sessionId)
      return null
    }
    return this.getUser(row.github_user_id)
  }

  getEntitlement(githubUserId: number, defaultMaxHosts: number): AccountEntitlement {
    const row = this.db
      .query('SELECT * FROM account_entitlements WHERE github_user_id = ?1')
      .get(githubUserId) as Record<string, unknown> | null
    if (!row) {
      return {
        githubUserId,
        plan: 'free',
        maxHosts: defaultMaxHosts,
        overrideMaxHosts: null,
        billingCustomerId: null,
        updatedAtMs: 0
      }
    }
    const override = row.override_max_hosts != null ? Number(row.override_max_hosts) : null
    return {
      githubUserId: Number(row.github_user_id),
      plan: (row.plan as PlanTier) ?? 'free',
      maxHosts: override ?? Number(row.max_hosts),
      overrideMaxHosts: override,
      billingCustomerId: (row.billing_customer_id as string | null) ?? null,
      updatedAtMs: Number(row.updated_at_ms)
    }
  }

  setEntitlement(input: {
    githubUserId: number
    plan: PlanTier
    maxHosts: number
    overrideMaxHosts?: number | null
    billingCustomerId?: string | null
    nowMs: number
  }): AccountEntitlement {
    this.db
      .query(
        `INSERT INTO account_entitlements (github_user_id, plan, max_hosts, override_max_hosts, billing_customer_id, updated_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(github_user_id) DO UPDATE SET
           plan = excluded.plan,
           max_hosts = excluded.max_hosts,
           override_max_hosts = COALESCE(excluded.override_max_hosts, account_entitlements.override_max_hosts),
           billing_customer_id = COALESCE(excluded.billing_customer_id, account_entitlements.billing_customer_id),
           updated_at_ms = excluded.updated_at_ms`
      )
      .run(
        input.githubUserId,
        input.plan,
        input.maxHosts,
        input.overrideMaxHosts ?? null,
        input.billingCustomerId ?? null,
        input.nowMs
      )
    return this.getEntitlement(input.githubUserId, input.maxHosts)
  }

  consumeDpopJti(jti: string, nowMs: number, ttlMs: number): boolean {
    this.db.query('DELETE FROM dpop_nonces WHERE expires_at_ms < ?1').run(nowMs)
    const existing = this.db.query('SELECT jti FROM dpop_nonces WHERE jti = ?1').get(jti)
    if (existing) return false
    this.db
      .query('INSERT INTO dpop_nonces (jti, expires_at_ms) VALUES (?1, ?2)')
      .run(jti, nowMs + ttlMs)
    return true
  }

  linkHostWithCapacity(input: UpsertHostInput): HostRecord {
    const tx = this.db.transaction(() => {
      const entitlement = this.getEntitlement(input.githubUserId, input.defaultMaxHosts)
      const existing = this.getHost(input.hostId)

      // Matching T3 ManagedTunnelLimits: an already-linked host owned by this user
      // always relinks even after a downgrade; only a brand-new host checks the cap.
      if (!existing || existing.githubUserId !== input.githubUserId) {
        const countRow = this.db
          .query('SELECT COUNT(*) as cnt FROM hosts WHERE github_user_id = ?1 AND host_id != ?2')
          .get(input.githubUserId, input.hostId) as { cnt: number }
        const activeHosts = Number(countRow?.cnt ?? 0)
        if (activeHosts >= entitlement.maxHosts) {
          throw new HostLimitExceededError(entitlement.plan, entitlement.maxHosts, activeHosts)
        }
      }

      this.db
        .query(
          `INSERT INTO hosts (
             host_id, github_user_id, display_name, public_spki, host_link_token_hash,
             e2ee_only, routes_json, repos_json, last_seen_at_ms, created_at_ms
           )
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
           ON CONFLICT(host_id) DO UPDATE SET
             github_user_id = excluded.github_user_id,
             display_name = excluded.display_name,
             public_spki = excluded.public_spki,
             host_link_token_hash = excluded.host_link_token_hash,
             e2ee_only = excluded.e2ee_only,
             routes_json = excluded.routes_json,
             repos_json = excluded.repos_json,
             last_seen_at_ms = excluded.last_seen_at_ms`
        )
        .run(
          input.hostId,
          input.githubUserId,
          input.displayName,
          input.publicSpki,
          input.hostLinkTokenHash,
          input.e2eeOnly ? 1 : 0,
          JSON.stringify(input.routes),
          JSON.stringify(input.repos),
          input.nowMs
        )
      return this.getHost(input.hostId)!
    })
    return tx()
  }

  updateHostHeartbeat(input: {
    hostId: string
    displayName?: string
    e2eeOnly?: boolean
    routes?: AdvertisedRouteRecord[]
    repos?: string[]
    nowMs: number
  }): HostRecord | null {
    const current = this.getHost(input.hostId)
    if (!current) return null
    this.db
      .query(
        `UPDATE hosts SET
           display_name = ?2,
           e2ee_only = ?3,
           routes_json = ?4,
           repos_json = ?5,
           last_seen_at_ms = ?6
         WHERE host_id = ?1`
      )
      .run(
        input.hostId,
        input.displayName ?? current.displayName,
        (input.e2eeOnly ?? current.e2eeOnly) ? 1 : 0,
        JSON.stringify(input.routes ?? current.routes),
        JSON.stringify(input.repos ?? current.repos),
        input.nowMs
      )
    return this.getHost(input.hostId)
  }

  saveManagedTunnel(hostId: string, allocation: ManagedTunnelAllocation): void {
    this.db
      .query(
        `UPDATE hosts SET
           managed_tunnel_id = ?2,
           managed_hostname = ?3,
           managed_dns_record_id = ?4,
           managed_tunnel_token = ?5,
           tunnel_released_at_ms = NULL
         WHERE host_id = ?1`
      )
      .run(
        hostId,
        allocation.tunnelId,
        allocation.hostname,
        allocation.dnsRecordId,
        allocation.tunnelToken
      )
  }

  clearManagedTunnel(hostId: string, releasedAtMs: number): void {
    this.db
      .query(
        `UPDATE hosts SET
           managed_tunnel_id = NULL,
           managed_hostname = NULL,
           managed_dns_record_id = NULL,
           managed_tunnel_token = NULL,
           tunnel_released_at_ms = ?2
         WHERE host_id = ?1`
      )
      .run(hostId, releasedAtMs)
  }

  getHost(hostId: string): HostRecord | null {
    const row = this.db.query('SELECT * FROM hosts WHERE host_id = ?1').get(hostId) as Record<
      string,
      unknown
    > | null
    return row ? this.mapHost(row) : null
  }

  listHostsForUser(githubUserId: number): HostRecord[] {
    const rows = this.db
      .query('SELECT * FROM hosts WHERE github_user_id = ?1 ORDER BY last_seen_at_ms DESC')
      .all(githubUserId) as Record<string, unknown>[]
    return rows.map((r) => this.mapHost(r))
  }

  listIdleTunnelHosts(cutoffMs: number): HostRecord[] {
    const rows = this.db
      .query('SELECT * FROM hosts WHERE managed_tunnel_id IS NOT NULL AND last_seen_at_ms < ?1')
      .all(cutoffMs) as Record<string, unknown>[]
    return rows.map((r) => this.mapHost(r))
  }

  removeHost(hostId: string, githubUserId?: number): HostRecord | null {
    const existing = this.getHost(hostId)
    if (!existing) return null
    if (githubUserId !== undefined && existing.githubUserId !== githubUserId) return null
    this.db.query('DELETE FROM hosts WHERE host_id = ?1').run(hostId)
    return existing
  }

  createHostLinkRequest(record: HostLinkRequestRecord): HostLinkRequestRecord {
    this.db
      .query(
        `INSERT INTO host_link_requests (
           request_id, code, target_github_login, host_id, display_name, public_spki,
           status, approved_github_user_id, host_link_token, expires_at_ms, created_at_ms
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)`
      )
      .run(
        record.requestId,
        record.code,
        record.targetGithubLogin.toLowerCase(),
        record.hostId,
        record.displayName,
        record.publicSpki,
        record.status,
        record.approvedGithubUserId,
        record.hostLinkToken,
        record.expiresAtMs,
        record.createdAtMs
      )
    return record
  }

  listPendingRequestsForLogin(githubLogin: string, nowMs: number): HostLinkRequestRecord[] {
    const rows = this.db
      .query(
        `SELECT * FROM host_link_requests
         WHERE target_github_login = ?1 AND status = 'pending' AND expires_at_ms >= ?2
         ORDER BY created_at_ms DESC`
      )
      .all(githubLogin.toLowerCase(), nowMs) as Record<string, unknown>[]
    return rows.map((r) => this.mapRequest(r))
  }

  getHostLinkRequest(requestId: string): HostLinkRequestRecord | null {
    const row = this.db
      .query('SELECT * FROM host_link_requests WHERE request_id = ?1')
      .get(requestId) as Record<string, unknown> | null
    return row ? this.mapRequest(row) : null
  }

  approveHostLinkRequest(
    requestId: string,
    code: string,
    githubUserId: number,
    hostLinkToken: string,
    nowMs: number
  ): HostLinkRequestRecord | null {
    const current = this.getHostLinkRequest(requestId)
    if (current?.status !== 'pending' || current.expiresAtMs < nowMs) return null
    if (current.code !== code.trim()) return null
    this.db
      .query(
        `UPDATE host_link_requests SET
           status = 'approved',
           approved_github_user_id = ?2,
           host_link_token = ?3
         WHERE request_id = ?1`
      )
      .run(requestId, githubUserId, hostLinkToken)
    return this.getHostLinkRequest(requestId)
  }

  markHostLinkRequestClaimed(requestId: string): void {
    this.db
      .query(
        `UPDATE host_link_requests SET status = 'claimed', host_link_token = NULL WHERE request_id = ?1`
      )
      .run(requestId)
  }

  private mapHost(row: Record<string, unknown>): HostRecord {
    return {
      hostId: String(row.host_id),
      githubUserId: Number(row.github_user_id),
      displayName: String(row.display_name),
      publicSpki: String(row.public_spki),
      hostLinkTokenHash: String(row.host_link_token_hash),
      e2eeOnly: Number(row.e2ee_only) === 1,
      routes: JSON.parse(String(row.routes_json || '[]')) as AdvertisedRouteRecord[],
      repos: JSON.parse(String(row.repos_json || '[]')) as string[],
      managedTunnelId: (row.managed_tunnel_id as string | null) ?? null,
      managedHostname: (row.managed_hostname as string | null) ?? null,
      managedDnsRecordId: (row.managed_dns_record_id as string | null) ?? null,
      managedTunnelToken: (row.managed_tunnel_token as string | null) ?? null,
      tunnelReleasedAtMs:
        row.tunnel_released_at_ms != null ? Number(row.tunnel_released_at_ms) : null,
      lastSeenAtMs: Number(row.last_seen_at_ms),
      createdAtMs: Number(row.created_at_ms)
    }
  }

  private mapRequest(row: Record<string, unknown>): HostLinkRequestRecord {
    return {
      requestId: String(row.request_id),
      code: String(row.code),
      targetGithubLogin: String(row.target_github_login),
      hostId: String(row.host_id),
      displayName: String(row.display_name),
      publicSpki: String(row.public_spki),
      status: row.status as HostLinkRequestRecord['status'],
      approvedGithubUserId:
        row.approved_github_user_id != null ? Number(row.approved_github_user_id) : null,
      hostLinkToken: (row.host_link_token as string | null) ?? null,
      expiresAtMs: Number(row.expires_at_ms),
      createdAtMs: Number(row.created_at_ms)
    }
  }
}
