import {
  type ApproveHostRequestResult,
  type BrowserPollRecord,
  completeBrowserPollConfirmationSql,
  consumeBrowserPollStartTicketSql,
  consumeOAuthTransactionSql,
  createBrowserPollSql,
  createOAuthTransactionSql,
  ensureConnectSchema,
  type HeartbeatUpdateResult,
  HostKeyConflictError,
  HostLimitExceededError,
  HostOwnershipConflictError,
  HostQuotaExceededError,
  INIT_SCHEMA_SQL,
  type OAuthTransactionRecord,
  type RedeemHostLinkCodeResult,
  runSqlChanges,
  type SqlDriver,
  type SqlParam,
  type UpsertHostInput
} from './store-schema'
import type {
  AccountEntitlement,
  AdvertisedRouteRecord,
  ConnectUser,
  HostLinkRequestRecord,
  HostRecord,
  HostRepoEntry,
  ManagedTunnelAllocation,
  PlanTier
} from './types'

export {
  type ApproveHostRequestResult,
  type BrowserPollRecord,
  type HeartbeatUpdateResult,
  HostKeyConflictError,
  HostLimitExceededError,
  HostOwnershipConflictError,
  HostQuotaExceededError,
  INIT_SCHEMA_SQL,
  type OAuthTransactionRecord,
  type RedeemHostLinkCodeResult,
  type SqlDriver,
  type SqlParam,
  type UpsertHostInput
}

export class ConnectStore {
  constructor(protected readonly sql: SqlDriver) {
    ensureConnectSchema(this.sql)
  }

  close(): void {
    this.sql.close()
  }

  private runChanges(query: string, params: SqlParam[] = []): number {
    return runSqlChanges(this.sql, query, params)
  }

  transaction<T>(fn: () => T): T {
    return this.sql.transaction(fn)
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

  createBrowserPoll(input: {
    pollId: string
    claimSecretHash: string
    startTicketHash: string
    expiresAtMs: number
    nowMs: number
  }): void {
    createBrowserPollSql(this.sql, input)
  }

  consumeBrowserPollStartTicket(startTicketHash: string, nowMs: number): string | null {
    return consumeBrowserPollStartTicketSql(this.sql, startTicketHash, nowMs)
  }

  createOAuthTransaction(input: {
    stateId: string
    browserNonceHash: string
    redirectBack: string
    pollId: string | null
    expiresAtMs: number
    nowMs: number
  }): void {
    createOAuthTransactionSql(this.sql, input)
  }

  consumeOAuthTransaction(stateId: string, nowMs: number): OAuthTransactionRecord | null {
    return consumeOAuthTransactionSql(this.sql, stateId, nowMs)
  }

  stageBrowserPollConfirmation(input: {
    pollId: string
    encryptedSession: string
    confirmTokenHash: string
    confirmNonceHash: string
    nowMs: number
  }): boolean {
    return (
      this.runChanges(
        `UPDATE oauth_browser_polls SET
           status = 'awaiting_confirm',
           session_id = ?,
           confirm_token_hash = ?,
           confirm_nonce_hash = ?
         WHERE poll_id = ? AND status = 'pending' AND expires_at_ms >= ?`,
        [
          input.encryptedSession,
          input.confirmTokenHash,
          input.confirmNonceHash,
          input.pollId,
          input.nowMs
        ]
      ) > 0
    )
  }

  completeBrowserPollConfirmation(input: {
    pollId: string
    confirmTokenHash: string
    confirmNonceHash: string
    approve: boolean
    nowMs: number
  }) {
    return completeBrowserPollConfirmationSql(this.sql, input)
  }

  getBrowserPoll(pollId: string): BrowserPollRecord | null {
    const row = this.sql.get('SELECT * FROM oauth_browser_polls WHERE poll_id = ?', [pollId])
    if (!row) return null
    return {
      pollId: String(row.poll_id),
      claimSecretHash: String(row.claim_secret_hash),
      status: String(row.status) as BrowserPollRecord['status'],
      sessionId: row.session_id != null ? String(row.session_id) : null,
      expiresAtMs: Number(row.expires_at_ms)
    }
  }

  deleteBrowserPoll(pollId: string): void {
    this.sql.run('DELETE FROM oauth_browser_polls WHERE poll_id = ?', [pollId])
  }

  consumeCompletedBrowserPoll(
    pollId: string,
    claimSecretHash: string,
    nowMs: number
  ): string | null {
    return this.sql.transaction(() => {
      const row = this.sql.get(
        `SELECT session_id FROM oauth_browser_polls
         WHERE poll_id = ? AND claim_secret_hash = ? AND status = 'completed' AND expires_at_ms >= ?`,
        [pollId, claimSecretHash, nowMs]
      )
      if (!row || row.session_id == null) return null
      const changes = this.runChanges(
        `DELETE FROM oauth_browser_polls
         WHERE poll_id = ? AND claim_secret_hash = ? AND status = 'completed'`,
        [pollId, claimSecretHash]
      )
      return changes > 0 ? String(row.session_id) : null
    })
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

  /** Drop every expired session. `getUserBySession` drops only the one it is asked for. */
  deleteExpiredSessions(nowMs: number): void {
    this.sql.run('DELETE FROM sessions WHERE expires_at_ms < ?', [nowMs])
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
    return this.sql.transaction(() => {
      this.sql.run('DELETE FROM dpop_nonces WHERE expires_at_ms < ?', [nowMs])
      if (this.sql.get('SELECT jti FROM dpop_nonces WHERE jti = ?', [jti])) return false
      this.sql.run('INSERT INTO dpop_nonces (jti, expires_at_ms) VALUES (?, ?)', [
        jti,
        nowMs + ttlMs
      ])
      return true
    })
  }

  assertCanLinkHost(input: {
    hostId: string
    githubUserId: number
    publicSpki: string
    defaultMaxHosts: number
  }): HostRecord | null {
    const existing = this.getHost(input.hostId)
    if (existing) {
      if (existing.githubUserId !== input.githubUserId) throw new HostOwnershipConflictError()
      if (existing.publicSpki !== input.publicSpki) throw new HostKeyConflictError()
      return existing
    }
    const entitlement = this.getEntitlement(input.githubUserId, input.defaultMaxHosts)
    const countRow = this.sql.get(
      'SELECT COUNT(*) as cnt FROM hosts WHERE github_user_id = ? AND host_id != ?',
      [input.githubUserId, input.hostId]
    )
    const activeHosts = Number(countRow?.cnt ?? 0)
    if (activeHosts >= entitlement.maxHosts) {
      throw new HostLimitExceededError(entitlement.plan, entitlement.maxHosts, activeHosts)
    }
    return null
  }

  private upsertHostInTx(input: UpsertHostInput): HostRecord {
    this.assertCanLinkHost(input)
    const changes = this.runChanges(
      `INSERT INTO hosts (
         host_id, github_user_id, display_name, public_spki, host_link_token_hash,
         e2ee_only, routes_json, repos_json, last_seen_at_ms, created_at_ms
       )
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
       ON CONFLICT(host_id) DO UPDATE SET
         display_name = excluded.display_name,
         host_link_token_hash = excluded.host_link_token_hash,
         e2ee_only = excluded.e2ee_only,
         routes_json = excluded.routes_json,
         repos_json = excluded.repos_json,
         last_seen_at_ms = excluded.last_seen_at_ms
       WHERE hosts.github_user_id = excluded.github_user_id
         AND hosts.public_spki = excluded.public_spki`,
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
    if (changes === 0) {
      const raced = this.getHost(input.hostId)
      if (raced && raced.githubUserId !== input.githubUserId) {
        throw new HostOwnershipConflictError()
      }
      throw new HostKeyConflictError()
    }
    return this.getHost(input.hostId)!
  }

  linkHostWithCapacity(input: UpsertHostInput): HostRecord {
    return this.sql.transaction(() => this.upsertHostInTx(input))
  }

  removeHostIfTokenHash(hostId: string, expectedHostLinkTokenHash: string): boolean {
    return (
      this.runChanges('DELETE FROM hosts WHERE host_id = ? AND host_link_token_hash = ?', [
        hostId,
        expectedHostLinkTokenHash
      ]) > 0
    )
  }

  updateHostHeartbeat(input: {
    hostId: string
    displayName?: string
    e2eeOnly?: boolean
    routes?: AdvertisedRouteRecord[]
    repos?: HostRepoEntry[]
    nowMs: number
    expectedHostLinkTokenHash?: string
  }): HeartbeatUpdateResult {
    return this.sql.transaction(() => {
      const current = this.getHost(input.hostId)
      if (!current) return { status: 'not_found' }
      if (
        input.expectedHostLinkTokenHash !== undefined &&
        current.hostLinkTokenHash !== input.expectedHostLinkTokenHash
      ) {
        return { status: 'token_mismatch' }
      }
      const baseParams: SqlParam[] = [
        input.displayName ?? current.displayName,
        (input.e2eeOnly ?? current.e2eeOnly) ? 1 : 0,
        JSON.stringify(input.routes ?? current.routes),
        JSON.stringify(input.repos ?? current.repos),
        input.nowMs,
        input.hostId
      ]
      const sql =
        input.expectedHostLinkTokenHash !== undefined
          ? `UPDATE hosts SET display_name = ?, e2ee_only = ?, routes_json = ?, repos_json = ?, last_seen_at_ms = ?
             WHERE host_id = ? AND host_link_token_hash = ?`
          : `UPDATE hosts SET display_name = ?, e2ee_only = ?, routes_json = ?, repos_json = ?, last_seen_at_ms = ?
             WHERE host_id = ?`
      const params =
        input.expectedHostLinkTokenHash !== undefined
          ? [...baseParams, input.expectedHostLinkTokenHash]
          : baseParams
      const changes = this.runChanges(sql, params)
      if (changes === 0) {
        return this.getHost(input.hostId) ? { status: 'token_mismatch' } : { status: 'not_found' }
      }
      return { status: 'updated', host: this.getHost(input.hostId)! }
    })
  }

  touchHostLastSeen(hostId: string, nowMs: number): void {
    this.sql.run('UPDATE hosts SET last_seen_at_ms = ? WHERE host_id = ?', [nowMs, hostId])
  }

  /** Stamps an owner relay open and returns the time of the one before it, or null for the first. */
  stampRelayOpened(hostId: string, nowMs: number): number | null {
    return this.sql.transaction(() => {
      const row = this.sql.get('SELECT last_relay_opened_at_ms FROM hosts WHERE host_id = ?', [
        hostId
      ])
      this.sql.run('UPDATE hosts SET last_relay_opened_at_ms = ? WHERE host_id = ?', [
        nowMs,
        hostId
      ])
      return row?.last_relay_opened_at_ms != null ? Number(row.last_relay_opened_at_ms) : null
    })
  }

  saveManagedTunnel(
    hostId: string,
    allocation: ManagedTunnelAllocation,
    expectedHostLinkTokenHash?: string
  ): boolean {
    const baseParams: SqlParam[] = [
      allocation.tunnelId,
      allocation.hostname,
      allocation.dnsRecordId,
      allocation.tunnelToken,
      hostId
    ]
    const sql =
      expectedHostLinkTokenHash !== undefined
        ? `UPDATE hosts SET managed_tunnel_id = ?, managed_hostname = ?, managed_dns_record_id = ?, managed_tunnel_token = ?, tunnel_released_at_ms = NULL
           WHERE host_id = ? AND host_link_token_hash = ?`
        : `UPDATE hosts SET managed_tunnel_id = ?, managed_hostname = ?, managed_dns_record_id = ?, managed_tunnel_token = ?, tunnel_released_at_ms = NULL
           WHERE host_id = ?`
    const params =
      expectedHostLinkTokenHash !== undefined
        ? [...baseParams, expectedHostLinkTokenHash]
        : baseParams
    return this.runChanges(sql, params) > 0
  }

  clearManagedTunnel(hostId: string, releasedAtMs: number, expectedTunnelId?: string): boolean {
    const sql =
      expectedTunnelId !== undefined
        ? `UPDATE hosts SET managed_tunnel_id = NULL, managed_hostname = NULL, managed_dns_record_id = NULL, managed_tunnel_token = NULL, tunnel_released_at_ms = ?
           WHERE host_id = ? AND managed_tunnel_id = ?`
        : `UPDATE hosts SET managed_tunnel_id = NULL, managed_hostname = NULL, managed_dns_record_id = NULL, managed_tunnel_token = NULL, tunnel_released_at_ms = ?
           WHERE host_id = ?`
    const params: SqlParam[] =
      expectedTunnelId !== undefined
        ? [releasedAtMs, hostId, expectedTunnelId]
        : [releasedAtMs, hostId]
    return this.runChanges(sql, params) > 0
  }

  clearManagedDnsRecord(hostId: string, expectedTunnelId: string): boolean {
    return (
      this.runChanges(
        'UPDATE hosts SET managed_dns_record_id = NULL WHERE host_id = ? AND managed_tunnel_id = ?',
        [hostId, expectedTunnelId]
      ) > 0
    )
  }

  recordOrphanTunnel(tunnelId: string, dnsRecordId: string | null, nowMs: number): void {
    this.sql.run(
      `INSERT INTO orphan_tunnels (tunnel_id, dns_record_id, created_at_ms)
       VALUES (?, ?, ?)
       ON CONFLICT(tunnel_id) DO UPDATE SET dns_record_id = excluded.dns_record_id`,
      [tunnelId, dnsRecordId, nowMs]
    )
  }

  enqueueOrphanTunnel(
    orphan: { tunnelId: string; dnsRecordId: string | null },
    nowMs = Date.now()
  ): void {
    this.recordOrphanTunnel(orphan.tunnelId, orphan.dnsRecordId, nowMs)
  }

  listOrphanTunnels(): Array<{ tunnelId: string; dnsRecordId: string | null }> {
    return this.sql.all('SELECT tunnel_id, dns_record_id FROM orphan_tunnels').map((r) => ({
      tunnelId: String(r.tunnel_id),
      dnsRecordId: r.dns_record_id != null ? String(r.dns_record_id) : null
    }))
  }

  clearOrphanTunnelDns(tunnelId: string): void {
    this.sql.run('UPDATE orphan_tunnels SET dns_record_id = NULL WHERE tunnel_id = ?', [tunnelId])
  }

  removeOrphanTunnel(tunnelId: string): void {
    this.sql.run('DELETE FROM orphan_tunnels WHERE tunnel_id = ?', [tunnelId])
  }

  getHost(hostId: string): HostRecord | null {
    const row = this.sql.get('SELECT * FROM hosts WHERE host_id = ?', [hostId])
    return row ? this.mapHost(row) : null
  }

  listHostsForUser(githubUserId: number): HostRecord[] {
    return this.sql
      .all('SELECT * FROM hosts WHERE github_user_id = ? ORDER BY last_seen_at_ms DESC', [
        githubUserId
      ])
      .map((r) => this.mapHost(r))
  }

  listIdleTunnelHosts(cutoffMs: number): HostRecord[] {
    return this.sql
      .all('SELECT * FROM hosts WHERE managed_tunnel_id IS NOT NULL AND last_seen_at_ms < ?', [
        cutoffMs
      ])
      .map((r) => this.mapHost(r))
  }

  removeHost(hostId: string, githubUserId?: number): HostRecord | null {
    const existing = this.getHost(hostId)
    if (!existing) return null
    if (githubUserId !== undefined && existing.githubUserId !== githubUserId) return null
    this.sql.run('DELETE FROM hosts WHERE host_id = ?', [hostId])
    return existing
  }

  createHostLinkRequest(record: HostLinkRequestRecord): HostLinkRequestRecord {
    // An untargeted request stores '' so the NOT NULL column never matches a real login.
    const storedLogin = record.targetGithubLogin?.toLowerCase() ?? ''
    return this.sql.transaction(() => {
      this.sql.run(
        `DELETE FROM host_link_requests
         WHERE host_id = ? AND target_github_login = ? AND status = 'pending'`,
        [record.hostId, storedLogin]
      )
      this.sql.run(
        `INSERT INTO host_link_requests (
           request_id, code, target_github_login, host_id, display_name, public_spki,
           status, approved_github_user_id, host_link_token, link_code_hash, expires_at_ms,
           created_at_ms
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
        [
          record.requestId,
          record.code,
          storedLogin,
          record.hostId,
          record.displayName,
          record.publicSpki,
          record.status,
          record.approvedGithubUserId,
          record.hostLinkToken,
          record.linkCodeHash,
          record.expiresAtMs,
          record.createdAtMs
        ]
      )
      return { ...record, targetGithubLogin: storedLogin || null }
    })
  }

  listPendingRequestsForLogin(
    githubLogin: string,
    nowMs: number,
    githubUserId?: number
  ): HostLinkRequestRecord[] {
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
      if (seenHosts.has(mapped.hostId)) {
        this.sql.run(`DELETE FROM host_link_requests WHERE request_id = ?`, [mapped.requestId])
        continue
      }
      const existingHost = this.getHost(mapped.hostId)
      if (existingHost !== null) {
        if (githubUserId !== undefined) {
          if (existingHost.githubUserId !== githubUserId) continue
        } else {
          const owner = this.getUser(existingHost.githubUserId)
          if (owner && owner.githubLogin.toLowerCase() !== normalizedLogin) continue
        }
        if (existingHost.publicSpki !== mapped.publicSpki) continue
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

  getHostRequest(requestId: string): HostLinkRequestRecord | null {
    return this.getHostLinkRequest(requestId)
  }

  approveHostLinkRequestWithCapacity(input: {
    requestId: string
    code: string
    githubUserId: number
    githubLogin: string
    hostLinkTokenHash: string
    encryptedHostLinkToken: string
    e2eeOnly?: boolean
    nowMs: number
    defaultMaxHosts: number
    maxAttempts: number
  }): ApproveHostRequestResult {
    return this.sql.transaction(() => {
      const req = this.getHostLinkRequest(input.requestId)
      if (!req || req.targetGithubLogin !== input.githubLogin.toLowerCase()) {
        return { outcome: 'not_found' }
      }
      if (req.status !== 'pending' || req.expiresAtMs < input.nowMs) {
        return { outcome: 'expired' }
      }
      const currentAttempts = req.failedAttempts ?? 0
      if (currentAttempts >= input.maxAttempts) {
        this.sql.run('DELETE FROM host_link_requests WHERE request_id = ?', [input.requestId])
        return { outcome: 'too_many_attempts' }
      }
      if (req.code !== input.code.trim()) {
        const nextAttempts = currentAttempts + 1
        if (nextAttempts >= input.maxAttempts) {
          this.sql.run('DELETE FROM host_link_requests WHERE request_id = ?', [input.requestId])
          return { outcome: 'too_many_attempts' }
        }
        this.sql.run('UPDATE host_link_requests SET failed_attempts = ? WHERE request_id = ?', [
          nextAttempts,
          input.requestId
        ])
        return { outcome: 'code_invalid', attempts: nextAttempts }
      }

      return this.approvePendingRequestInTx(req, input)
        ? { outcome: 'approved', hostId: req.hostId }
        : { outcome: 'expired' }
    })
  }

  /** The request a one-click link code names, if any (pending or not). */
  getHostLinkRequestByLinkCodeHash(linkCodeHash: string): HostLinkRequestRecord | null {
    const row = this.sql.get('SELECT * FROM host_link_requests WHERE link_code_hash = ?', [
      linkCodeHash
    ])
    return row ? this.mapRequest(row) : null
  }

  /**
   * Redeem a one-click link code for the signed-in account. The pending ->
   * approved transition is a single conditional UPDATE inside the transaction,
   * so two concurrent redeems of one code produce exactly one approval.
   */
  redeemHostLinkCode(input: {
    linkCodeHash: string
    githubUserId: number
    githubLogin: string
    hostLinkTokenHash: string
    encryptedHostLinkToken: string
    nowMs: number
    defaultMaxHosts: number
  }): RedeemHostLinkCodeResult {
    return this.sql.transaction(() => {
      const req = this.getHostLinkRequestByLinkCodeHash(input.linkCodeHash)
      if (!req || !linkRequestAllowsLogin(req, input.githubLogin)) {
        return { outcome: 'not_found' }
      }
      if (req.status !== 'pending' || req.expiresAtMs < input.nowMs) {
        return { outcome: 'expired' }
      }
      return this.approvePendingRequestInTx(req, input)
        ? { outcome: 'approved', hostId: req.hostId, displayName: req.displayName }
        : { outcome: 'expired' }
    })
  }

  private approvePendingRequestInTx(
    req: HostLinkRequestRecord,
    input: {
      githubUserId: number
      hostLinkTokenHash: string
      encryptedHostLinkToken: string
      e2eeOnly?: boolean
      nowMs: number
      defaultMaxHosts: number
    }
  ): boolean {
    const existingHost = this.getHost(req.hostId)
    this.upsertHostInTx({
      hostId: req.hostId,
      githubUserId: input.githubUserId,
      displayName: req.displayName,
      publicSpki: req.publicSpki,
      hostLinkTokenHash: input.hostLinkTokenHash,
      e2eeOnly: input.e2eeOnly ?? existingHost?.e2eeOnly ?? false,
      routes: existingHost?.routes ?? [],
      repos: existingHost?.repos ?? [],
      nowMs: input.nowMs,
      defaultMaxHosts: input.defaultMaxHosts
    })
    const changes = this.runChanges(
      `UPDATE host_link_requests SET
         status = 'approved',
         approved_github_user_id = ?,
         host_link_token = ?
       WHERE request_id = ? AND status = 'pending'`,
      [input.githubUserId, input.encryptedHostLinkToken, req.requestId]
    )
    return changes > 0
  }

  markHostLinkRequestClaimed(requestId: string): boolean {
    return (
      this.runChanges(
        `UPDATE host_link_requests
         SET status = 'claimed', host_link_token = NULL
         WHERE request_id = ? AND status = 'approved' AND host_link_token IS NOT NULL`,
        [requestId]
      ) > 0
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
      repos: JSON.parse(String(row.repos_json || '[]')) as HostRepoEntry[],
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
      targetGithubLogin: row.target_github_login ? String(row.target_github_login) : null,
      linkCodeHash: (row.link_code_hash as string | null) ?? null,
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

/** A targeted request admits only its login; an untargeted one admits any signed-in account. */
export function linkRequestAllowsLogin(req: HostLinkRequestRecord, githubLogin: string): boolean {
  return req.targetGithubLogin === null || req.targetGithubLogin === githubLogin.toLowerCase()
}
