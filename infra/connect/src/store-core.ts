import type {
  AccountEntitlement,
  AdvertisedRouteRecord,
  ConnectUser,
  HostLinkRequestRecord,
  HostRecord,
  ManagedTunnelAllocation,
  PlanTier
} from './types'

export const INIT_SCHEMA_SQL = `
CREATE TABLE IF NOT EXISTS kv_meta (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS users (
  github_user_id INTEGER PRIMARY KEY,
  github_login TEXT NOT NULL,
  avatar_url TEXT,
  github_access_token TEXT,
  github_installation_id INTEGER,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
  session_id TEXT PRIMARY KEY,
  github_user_id INTEGER NOT NULL,
  expires_at_ms INTEGER NOT NULL,
  created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(github_user_id);

CREATE TABLE IF NOT EXISTS oauth_browser_polls (
  poll_id TEXT PRIMARY KEY,
  session_id TEXT NOT NULL,
  expires_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS account_entitlements (
  github_user_id INTEGER PRIMARY KEY,
  plan TEXT NOT NULL DEFAULT 'free',
  max_hosts INTEGER NOT NULL,
  override_max_hosts INTEGER,
  billing_customer_id TEXT,
  updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS hosts (
  host_id TEXT PRIMARY KEY,
  github_user_id INTEGER NOT NULL,
  display_name TEXT NOT NULL,
  public_spki TEXT NOT NULL,
  host_link_token_hash TEXT NOT NULL,
  e2ee_only INTEGER NOT NULL DEFAULT 0,
  routes_json TEXT NOT NULL DEFAULT '[]',
  repos_json TEXT NOT NULL DEFAULT '[]',
  managed_tunnel_id TEXT,
  managed_hostname TEXT,
  managed_dns_record_id TEXT,
  managed_tunnel_token TEXT,
  tunnel_released_at_ms INTEGER,
  last_seen_at_ms INTEGER NOT NULL,
  created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_hosts_user ON hosts(github_user_id);

CREATE TABLE IF NOT EXISTS host_link_requests (
  request_id TEXT PRIMARY KEY,
  code TEXT NOT NULL,
  target_github_login TEXT NOT NULL,
  host_id TEXT NOT NULL,
  display_name TEXT NOT NULL,
  public_spki TEXT NOT NULL,
  status TEXT NOT NULL,
  approved_github_user_id INTEGER,
  host_link_token TEXT,
  failed_attempts INTEGER NOT NULL DEFAULT 0,
  expires_at_ms INTEGER NOT NULL,
  created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_host_requests_login ON host_link_requests(target_github_login, status);

CREATE TABLE IF NOT EXISTS dpop_nonces (
  jti TEXT PRIMARY KEY,
  expires_at_ms INTEGER NOT NULL
);
`

export type SqlParam = string | number | null

export interface SqlDriver {
  execScript(sql: string): void
  run(sql: string, params?: SqlParam[]): void
  get(sql: string, params?: SqlParam[]): Record<string, unknown> | null
  all(sql: string, params?: SqlParam[]): Record<string, unknown>[]
  transaction<T>(fn: () => T): T
  close(): void
}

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

export class ConnectStore {
  constructor(protected readonly sql: SqlDriver) {
    this.sql.execScript(INIT_SCHEMA_SQL)
    try {
      this.sql.run(
        'ALTER TABLE host_link_requests ADD COLUMN failed_attempts INTEGER NOT NULL DEFAULT 0'
      )
    } catch {
      // Column already exists on fresh or already-migrated SQLite instances.
    }
  }

  close(): void {
    this.sql.close()
  }

  getMeta(key: string): string | null {
    const row = this.sql.get('SELECT value FROM kv_meta WHERE key = ?', [key])
    return row?.value != null ? String(row.value) : null
  }

  setMeta(key: string, value: string): void {
    this.sql.run(
      'INSERT INTO kv_meta (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value',
      [key, value]
    )
  }

  saveBrowserPollSession(pollId: string, sessionId: string, expiresAtMs: number): void {
    this.sql.run('DELETE FROM oauth_browser_polls WHERE expires_at_ms < ?', [expiresAtMs - 300_000])
    this.sql.run(
      'INSERT INTO oauth_browser_polls (poll_id, session_id, expires_at_ms) VALUES (?, ?, ?) ON CONFLICT(poll_id) DO UPDATE SET session_id = excluded.session_id, expires_at_ms = excluded.expires_at_ms',
      [pollId, sessionId, expiresAtMs]
    )
  }

  claimBrowserPollSession(pollId: string, nowMs: number): string | null {
    const row = this.sql.get(
      'SELECT session_id, expires_at_ms FROM oauth_browser_polls WHERE poll_id = ?',
      [pollId]
    )
    if (!row) return null
    this.sql.run('DELETE FROM oauth_browser_polls WHERE poll_id = ?', [pollId])
    if (Number(row.expires_at_ms) < nowMs) return null
    return String(row.session_id)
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
    this.sql.run(
      `INSERT INTO users (github_user_id, github_login, avatar_url, github_access_token, github_installation_id, created_at_ms, updated_at_ms)
       VALUES (?, ?, ?, ?, ?, ?, ?)
       ON CONFLICT(github_user_id) DO UPDATE SET
         github_login = excluded.github_login,
         avatar_url = COALESCE(excluded.avatar_url, users.avatar_url),
         github_access_token = COALESCE(excluded.github_access_token, users.github_access_token),
         github_installation_id = COALESCE(excluded.github_installation_id, users.github_installation_id),
         updated_at_ms = excluded.updated_at_ms`,
      [
        input.githubUserId,
        input.githubLogin,
        input.avatarUrl ?? null,
        input.githubAccessToken ?? null,
        input.githubInstallationId ?? null,
        input.nowMs,
        input.nowMs
      ]
    )

    this.sql.run(
      `INSERT INTO account_entitlements (github_user_id, plan, max_hosts, updated_at_ms)
       VALUES (?, 'free', ?, ?)
       ON CONFLICT(github_user_id) DO NOTHING`,
      [input.githubUserId, input.defaultMaxHosts, input.nowMs]
    )

    return this.getUser(input.githubUserId)!
  }

  getUser(githubUserId: number): ConnectUser | null {
    const row = this.sql.get('SELECT * FROM users WHERE github_user_id = ?', [githubUserId])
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
    this.sql.run(
      'INSERT INTO sessions (session_id, github_user_id, expires_at_ms, created_at_ms) VALUES (?, ?, ?, ?)',
      [sessionId, githubUserId, nowMs + ttlMs, nowMs]
    )
  }

  deleteSession(sessionId: string): void {
    this.sql.run('DELETE FROM sessions WHERE session_id = ?', [sessionId])
  }

  getUserBySession(sessionId: string, nowMs: number): ConnectUser | null {
    const row = this.sql.get(
      'SELECT github_user_id, expires_at_ms FROM sessions WHERE session_id = ?',
      [sessionId]
    )
    if (!row) return null
    if (Number(row.expires_at_ms) < nowMs) {
      this.deleteSession(sessionId)
      return null
    }
    return this.getUser(Number(row.github_user_id))
  }

  getEntitlement(githubUserId: number, defaultMaxHosts: number): AccountEntitlement {
    const row = this.sql.get('SELECT * FROM account_entitlements WHERE github_user_id = ?', [
      githubUserId
    ])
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
    this.sql.run(
      `INSERT INTO account_entitlements (github_user_id, plan, max_hosts, override_max_hosts, billing_customer_id, updated_at_ms)
       VALUES (?, ?, ?, ?, ?, ?)
       ON CONFLICT(github_user_id) DO UPDATE SET
         plan = excluded.plan,
         max_hosts = excluded.max_hosts,
         override_max_hosts = COALESCE(excluded.override_max_hosts, account_entitlements.override_max_hosts),
         billing_customer_id = COALESCE(excluded.billing_customer_id, account_entitlements.billing_customer_id),
         updated_at_ms = excluded.updated_at_ms`,
      [
        input.githubUserId,
        input.plan,
        input.maxHosts,
        input.overrideMaxHosts ?? null,
        input.billingCustomerId ?? null,
        input.nowMs
      ]
    )
    return this.getEntitlement(input.githubUserId, input.maxHosts)
  }

  consumeDpopJti(jti: string, nowMs: number, ttlMs: number): boolean {
    this.sql.run('DELETE FROM dpop_nonces WHERE expires_at_ms < ?', [nowMs])
    const existing = this.sql.get('SELECT jti FROM dpop_nonces WHERE jti = ?', [jti])
    if (existing) return false
    this.sql.run('INSERT INTO dpop_nonces (jti, expires_at_ms) VALUES (?, ?)', [jti, nowMs + ttlMs])
    return true
  }

  linkHostWithCapacity(input: UpsertHostInput): HostRecord {
    return this.sql.transaction(() => {
      const entitlement = this.getEntitlement(input.githubUserId, input.defaultMaxHosts)
      const existing = this.getHost(input.hostId)

      if (!existing || existing.githubUserId !== input.githubUserId) {
        const countRow = this.sql.get(
          'SELECT COUNT(*) as cnt FROM hosts WHERE github_user_id = ? AND host_id != ?',
          [input.githubUserId, input.hostId]
        )
        const activeHosts = Number(countRow?.cnt ?? 0)
        if (activeHosts >= entitlement.maxHosts) {
          throw new HostLimitExceededError(entitlement.plan, entitlement.maxHosts, activeHosts)
        }
      }

      this.sql.run(
        `INSERT INTO hosts (
           host_id, github_user_id, display_name, public_spki, host_link_token_hash,
           e2ee_only, routes_json, repos_json, last_seen_at_ms, created_at_ms
         )
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(host_id) DO UPDATE SET
           github_user_id = excluded.github_user_id,
           display_name = excluded.display_name,
           public_spki = excluded.public_spki,
           host_link_token_hash = excluded.host_link_token_hash,
           e2ee_only = excluded.e2ee_only,
           routes_json = excluded.routes_json,
           repos_json = excluded.repos_json,
           last_seen_at_ms = excluded.last_seen_at_ms`,
        [
          input.hostId,
          input.githubUserId,
          input.displayName,
          input.publicSpki,
          input.hostLinkTokenHash,
          input.e2eeOnly ? 1 : 0,
          JSON.stringify(input.routes),
          JSON.stringify(input.repos),
          input.nowMs,
          input.nowMs
        ]
      )
      return this.getHost(input.hostId)!
    })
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
    this.sql.run(
      `UPDATE hosts SET
         display_name = ?,
         e2ee_only = ?,
         routes_json = ?,
         repos_json = ?,
         last_seen_at_ms = ?
       WHERE host_id = ?`,
      [
        input.displayName ?? current.displayName,
        (input.e2eeOnly ?? current.e2eeOnly) ? 1 : 0,
        JSON.stringify(input.routes ?? current.routes),
        JSON.stringify(input.repos ?? current.repos),
        input.nowMs,
        input.hostId
      ]
    )
    return this.getHost(input.hostId)
  }

  saveManagedTunnel(hostId: string, allocation: ManagedTunnelAllocation): void {
    this.sql.run(
      `UPDATE hosts SET
         managed_tunnel_id = ?,
         managed_hostname = ?,
         managed_dns_record_id = ?,
         managed_tunnel_token = ?,
         tunnel_released_at_ms = NULL
       WHERE host_id = ?`,
      [
        allocation.tunnelId,
        allocation.hostname,
        allocation.dnsRecordId,
        allocation.tunnelToken,
        hostId
      ]
    )
  }

  clearManagedTunnel(hostId: string, releasedAtMs: number): void {
    this.sql.run(
      `UPDATE hosts SET
         managed_tunnel_id = NULL,
         managed_hostname = NULL,
         managed_dns_record_id = NULL,
         managed_tunnel_token = NULL,
         tunnel_released_at_ms = ?
       WHERE host_id = ?`,
      [releasedAtMs, hostId]
    )
  }

  getHost(hostId: string): HostRecord | null {
    const row = this.sql.get('SELECT * FROM hosts WHERE host_id = ?', [hostId])
    return row ? this.mapHost(row) : null
  }

  listHostsForUser(githubUserId: number): HostRecord[] {
    const rows = this.sql.all(
      'SELECT * FROM hosts WHERE github_user_id = ? ORDER BY last_seen_at_ms DESC',
      [githubUserId]
    )
    return rows.map((r) => this.mapHost(r))
  }

  listIdleTunnelHosts(cutoffMs: number): HostRecord[] {
    const rows = this.sql.all(
      'SELECT * FROM hosts WHERE managed_tunnel_id IS NOT NULL AND last_seen_at_ms < ?',
      [cutoffMs]
    )
    return rows.map((r) => this.mapHost(r))
  }

  removeHost(hostId: string, githubUserId?: number): HostRecord | null {
    const existing = this.getHost(hostId)
    if (!existing) return null
    if (githubUserId !== undefined && existing.githubUserId !== githubUserId) return null
    this.sql.run('DELETE FROM hosts WHERE host_id = ?', [hostId])
    return existing
  }

  createHostLinkRequest(record: HostLinkRequestRecord): HostLinkRequestRecord {
    const normalizedLogin = record.targetGithubLogin.toLowerCase()
    return this.sql.transaction(() => {
      this.sql.run(
        `DELETE FROM host_link_requests
         WHERE host_id = ? AND target_github_login = ? AND status = 'pending'`,
        [record.hostId, normalizedLogin]
      )
      this.sql.run(
        `INSERT INTO host_link_requests (
           request_id, code, target_github_login, host_id, display_name, public_spki,
           status, approved_github_user_id, host_link_token, expires_at_ms, created_at_ms
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
        [
          record.requestId,
          record.code,
          normalizedLogin,
          record.hostId,
          record.displayName,
          record.publicSpki,
          record.status,
          record.approvedGithubUserId,
          record.hostLinkToken,
          record.expiresAtMs,
          record.createdAtMs
        ]
      )
      return record
    })
  }

  listPendingRequestsForLogin(githubLogin: string, nowMs: number): HostLinkRequestRecord[] {
    const normalizedLogin = githubLogin.toLowerCase()
    this.sql.run(`DELETE FROM host_link_requests WHERE status = 'pending' AND expires_at_ms < ?`, [
      nowMs
    ])
    const rows = this.sql.all(
      `SELECT * FROM host_link_requests
       WHERE target_github_login = ? AND status = 'pending' AND expires_at_ms >= ?
       ORDER BY created_at_ms DESC`,
      [normalizedLogin, nowMs]
    )
    const seenHosts = new Set<string>()
    const deduped: HostLinkRequestRecord[] = []
    for (const row of rows) {
      const mapped = this.mapRequest(row)
      if (seenHosts.has(mapped.hostId) || this.getHost(mapped.hostId) !== null) {
        this.sql.run(`DELETE FROM host_link_requests WHERE request_id = ?`, [mapped.requestId])
        continue
      }
      seenHosts.add(mapped.hostId)
      deduped.push(mapped)
    }
    return deduped
  }

  getHostLinkRequest(requestId: string): HostLinkRequestRecord | null {
    const row = this.sql.get('SELECT * FROM host_link_requests WHERE request_id = ?', [requestId])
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
    this.sql.run(
      `UPDATE host_link_requests SET
         status = 'approved',
         approved_github_user_id = ?,
         host_link_token = ?
       WHERE request_id = ?`,
      [githubUserId, hostLinkToken, requestId]
    )
    return this.getHostLinkRequest(requestId)
  }

  recordFailedHostLinkAttempt(
    requestId: string,
    maxAttempts: number
  ): { attempts: number; invalidated: boolean } {
    return this.sql.transaction(() => {
      const row = this.sql.get(
        'SELECT failed_attempts FROM host_link_requests WHERE request_id = ?',
        [requestId]
      )
      if (!row) return { attempts: maxAttempts, invalidated: true }
      const nextAttempts = Number(row.failed_attempts ?? 0) + 1
      if (nextAttempts >= maxAttempts) {
        this.sql.run('DELETE FROM host_link_requests WHERE request_id = ?', [requestId])
        return { attempts: nextAttempts, invalidated: true }
      }
      this.sql.run('UPDATE host_link_requests SET failed_attempts = ? WHERE request_id = ?', [
        nextAttempts,
        requestId
      ])
      return { attempts: nextAttempts, invalidated: false }
    })
  }

  markHostLinkRequestClaimed(requestId: string): void {
    this.sql.run(
      `UPDATE host_link_requests SET status = 'claimed', host_link_token = NULL WHERE request_id = ?`,
      [requestId]
    )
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
      failedAttempts: Number(row.failed_attempts ?? 0),
      expiresAtMs: Number(row.expires_at_ms),
      createdAtMs: Number(row.created_at_ms)
    }
  }
}
