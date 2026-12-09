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
