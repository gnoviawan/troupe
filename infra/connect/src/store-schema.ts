import type { AdvertisedRouteRecord, HostRecord, HostRepoEntry, PlanTier } from './types'

export type SqlParam = string | number | null

export interface SqlDriver {
  execScript(sql: string): void
  run(sql: string, params?: SqlParam[]): number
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

export { HostLimitExceededError as HostQuotaExceededError }

export class HostOwnershipConflictError extends Error {
  readonly code = 'HOST_OWNERSHIP_CONFLICT'

  constructor() {
    super('This host ID is already linked to another account.')
  }
}

export class HostKeyConflictError extends Error {
  readonly code = 'HOST_KEY_MISMATCH'

  constructor() {
    super(
      'Host public key does not match the linked host identity. Unlink the existing computer before linking a new key.'
    )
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
  repos: HostRepoEntry[]
  nowMs: number
  defaultMaxHosts: number
}

export interface OAuthTransactionRecord {
  stateId: string
  browserNonceHash: string
  redirectBack: string
  pollId: string | null
  expiresAtMs: number
}

export interface BrowserPollRecord {
  pollId: string
  claimSecretHash: string
  status: 'pending' | 'awaiting_confirm' | 'completed' | 'cancelled'
  sessionId: string | null
  expiresAtMs: number
}

export type HeartbeatUpdateResult =
  | { status: 'updated'; host: HostRecord }
  | { status: 'not_found' }
  | { status: 'token_mismatch' }

export type ApproveHostRequestResult =
  | { outcome: 'approved'; hostId: string }
  | { outcome: 'not_found' }
  | { outcome: 'expired' }
  | { outcome: 'code_invalid'; attempts: number }
  | { outcome: 'too_many_attempts' }

export type RedeemHostLinkCodeResult =
  | { outcome: 'approved'; hostId: string; displayName: string }
  | { outcome: 'not_found' }
  | { outcome: 'expired' }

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

CREATE TABLE IF NOT EXISTS oauth_transactions (
  state_id TEXT PRIMARY KEY,
  browser_nonce_hash TEXT NOT NULL,
  redirect_back TEXT NOT NULL,
  poll_id TEXT,
  expires_at_ms INTEGER NOT NULL,
  created_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS oauth_browser_polls (
  poll_id TEXT PRIMARY KEY,
  claim_secret_hash TEXT NOT NULL,
  start_ticket_hash TEXT,
  status TEXT NOT NULL,
  session_id TEXT,
  confirm_token_hash TEXT,
  confirm_nonce_hash TEXT,
  expires_at_ms INTEGER NOT NULL,
  created_at_ms INTEGER NOT NULL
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
  last_relay_opened_at_ms INTEGER,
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
  link_code_hash TEXT,
  expires_at_ms INTEGER NOT NULL,
  created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_host_requests_login ON host_link_requests(target_github_login, status);

CREATE TABLE IF NOT EXISTS dpop_nonces (
  jti TEXT PRIMARY KEY,
  expires_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS orphan_tunnels (
  tunnel_id TEXT PRIMARY KEY,
  dns_record_id TEXT,
  created_at_ms INTEGER NOT NULL
);
`

function getTableColumns(sql: SqlDriver, tableName: string): Set<string> {
  const rows = sql.all(`PRAGMA table_info(${tableName})`)
  const cols = new Set<string>()
  for (const row of rows) {
    if (row.name != null) cols.add(String(row.name))
  }
  return cols
}

export function runSqlChanges(sql: SqlDriver, query: string, params: SqlParam[] = []): number {
  const res = sql.run(query, params)
  if (typeof res === 'number') return res
  const row = sql.get('SELECT changes() AS c')
  return Number(row?.c ?? 0)
}

export function ensureConnectSchema(sql: SqlDriver): void {
  const existingPollCols = getTableColumns(sql, 'oauth_browser_polls')
  if (
    existingPollCols.size > 0 &&
    (!existingPollCols.has('claim_secret_hash') ||
      !existingPollCols.has('start_ticket_hash') ||
      !existingPollCols.has('confirm_token_hash'))
  ) {
    // Ephemeral 10-minute browser sign-in rows from older local dev DBs are safely recreated.
    sql.execScript('DROP TABLE oauth_browser_polls;')
  }

  sql.execScript(INIT_SCHEMA_SQL)

  const hostReqCols = getTableColumns(sql, 'host_link_requests')
  if (!hostReqCols.has('failed_attempts')) {
    sql.run('ALTER TABLE host_link_requests ADD COLUMN failed_attempts INTEGER NOT NULL DEFAULT 0')
    const afterCols = getTableColumns(sql, 'host_link_requests')
    if (!afterCols.has('failed_attempts')) {
      throw new Error(
        'ConnectStore migration failed: host_link_requests.failed_attempts missing after ALTER TABLE'
      )
    }
  }

  if (!getTableColumns(sql, 'host_link_requests').has('link_code_hash')) {
    sql.run('ALTER TABLE host_link_requests ADD COLUMN link_code_hash TEXT')
  }
  sql.run(
    'CREATE UNIQUE INDEX IF NOT EXISTS idx_host_requests_link_code ON host_link_requests(link_code_hash)'
  )

  if (!getTableColumns(sql, 'hosts').has('last_relay_opened_at_ms')) {
    sql.run('ALTER TABLE hosts ADD COLUMN last_relay_opened_at_ms INTEGER')
  }

  if (!getTableColumns(sql, 'oauth_browser_polls').has('claim_secret_hash')) {
    throw new Error('ConnectStore schema verification failed: oauth_browser_polls malformed')
  }
  if (!getTableColumns(sql, 'oauth_transactions').has('state_id')) {
    throw new Error('ConnectStore schema verification failed: oauth_transactions missing')
  }
  if (!getTableColumns(sql, 'orphan_tunnels').has('tunnel_id')) {
    throw new Error('ConnectStore schema verification failed: orphan_tunnels missing')
  }
}

export function createBrowserPollSql(
  sql: SqlDriver,
  input: {
    pollId: string
    claimSecretHash: string
    startTicketHash: string
    expiresAtMs: number
    nowMs: number
  }
): void {
  sql.run('DELETE FROM oauth_browser_polls WHERE expires_at_ms < ?', [input.nowMs - 300_000])
  sql.run(
    `INSERT INTO oauth_browser_polls (
       poll_id, claim_secret_hash, start_ticket_hash, status, session_id,
       confirm_token_hash, confirm_nonce_hash, expires_at_ms, created_at_ms
     ) VALUES (?, ?, ?, 'pending', NULL, NULL, NULL, ?, ?)`,
    [input.pollId, input.claimSecretHash, input.startTicketHash, input.expiresAtMs, input.nowMs]
  )
}

export function consumeBrowserPollStartTicketSql(
  sql: SqlDriver,
  startTicketHash: string,
  nowMs: number
): string | null {
  return sql.transaction(() => {
    const row = sql.get(
      `SELECT poll_id FROM oauth_browser_polls
       WHERE start_ticket_hash = ? AND status = 'pending' AND expires_at_ms >= ?`,
      [startTicketHash, nowMs]
    )
    if (!row) return null
    const pollId = String(row.poll_id)
    const changes = runSqlChanges(
      sql,
      `UPDATE oauth_browser_polls
       SET start_ticket_hash = NULL
       WHERE poll_id = ? AND start_ticket_hash = ? AND status = 'pending'`,
      [pollId, startTicketHash]
    )
    return changes > 0 ? pollId : null
  })
}

export function createOAuthTransactionSql(
  sql: SqlDriver,
  input: {
    stateId: string
    browserNonceHash: string
    redirectBack: string
    pollId: string | null
    expiresAtMs: number
    nowMs: number
  }
): void {
  sql.run('DELETE FROM oauth_transactions WHERE expires_at_ms < ?', [input.nowMs])
  sql.run(
    `INSERT INTO oauth_transactions (
       state_id, browser_nonce_hash, redirect_back, poll_id, expires_at_ms, created_at_ms
     ) VALUES (?, ?, ?, ?, ?, ?)`,
    [
      input.stateId,
      input.browserNonceHash,
      input.redirectBack,
      input.pollId,
      input.expiresAtMs,
      input.nowMs
    ]
  )
}

export function consumeOAuthTransactionSql(
  sql: SqlDriver,
  stateId: string,
  nowMs: number
): OAuthTransactionRecord | null {
  return sql.transaction(() => {
    const row = sql.get('SELECT * FROM oauth_transactions WHERE state_id = ?', [stateId])
    if (!row) return null
    const changes = runSqlChanges(sql, 'DELETE FROM oauth_transactions WHERE state_id = ?', [
      stateId
    ])
    if (changes === 0) return null
    const expiresAtMs = Number(row.expires_at_ms)
    if (expiresAtMs < nowMs) return null
    return {
      stateId: String(row.state_id),
      browserNonceHash: String(row.browser_nonce_hash),
      redirectBack: String(row.redirect_back),
      pollId: row.poll_id != null ? String(row.poll_id) : null,
      expiresAtMs
    }
  })
}

export function completeBrowserPollConfirmationSql(
  sql: SqlDriver,
  input: {
    pollId: string
    confirmTokenHash: string
    confirmNonceHash: string
    approve: boolean
    nowMs: number
  }
):
  | { ok: false }
  | {
      ok: true
      status: 'completed' | 'cancelled'
      cancelledEncryptedSession: string | null
    } {
  return sql.transaction(() => {
    const row = sql.get('SELECT * FROM oauth_browser_polls WHERE poll_id = ?', [input.pollId])
    if (!row) return { ok: false }
    if (String(row.status) !== 'awaiting_confirm' || Number(row.expires_at_ms) < input.nowMs) {
      return { ok: false }
    }
    if (
      row.confirm_token_hash !== input.confirmTokenHash ||
      row.confirm_nonce_hash !== input.confirmNonceHash
    ) {
      return { ok: false }
    }
    if (!input.approve) {
      const cancelledEncryptedSession = row.session_id != null ? String(row.session_id) : null
      const changes = runSqlChanges(
        sql,
        `UPDATE oauth_browser_polls SET
           status = 'cancelled',
           session_id = NULL,
           confirm_token_hash = NULL,
           confirm_nonce_hash = NULL
         WHERE poll_id = ? AND status = 'awaiting_confirm'`,
        [input.pollId]
      )
      return changes > 0
        ? { ok: true, status: 'cancelled', cancelledEncryptedSession }
        : { ok: false }
    }
    const changes = runSqlChanges(
      sql,
      `UPDATE oauth_browser_polls SET
         status = 'completed',
         confirm_token_hash = NULL,
         confirm_nonce_hash = NULL
       WHERE poll_id = ? AND status = 'awaiting_confirm'`,
      [input.pollId]
    )
    return changes > 0
      ? { ok: true, status: 'completed', cancelledEncryptedSession: null }
      : { ok: false }
  })
}
