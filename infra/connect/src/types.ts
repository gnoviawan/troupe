export type PlanTier = 'free' | 'pro' | 'team'

export interface ConnectConfig {
  connectPublicUrl: string
  appPublicUrl: string
  defaultMaxHosts: number
  proMaxHosts: number
  teamMaxHosts: number
  issuerPrivateKeyPkcs8?: string
  issuerPublicKeySpki?: string
  tokenEncryptionSecret?: string
  allowEphemeralEncryptionKey?: boolean
  githubClientId?: string
  githubClientSecret?: string
  githubAppId?: string
  githubAppPrivateKeyPem?: string
  billingWebhookSecret?: string
  cloudflareApiToken?: string
  cloudflareAccountId?: string
  cloudflareTunnelZoneId?: string
  cloudflareTunnelDomain?: string
  enableDevAuth?: boolean
  devRepos?: DevRepoSeed[]
  /** HMAC key for owner hashes. Never rotate it: every person count would split in two. */
  ownerHashSecret?: string
  /** The telemetry ingest Worker's `/batch` URL. */
  telemetryEndpoint?: string
}

export interface DevRepoSeed {
  fullName: string
  defaultBranch: string
  isPrivate: boolean
  description?: string
  cloneBaseUrl?: string
}

export interface ConnectUser {
  githubUserId: number
  githubLogin: string
  avatarUrl: string | null
  githubAccessToken: string | null
  githubInstallationId: number | null
  createdAtMs: number
  updatedAtMs: number
}

export interface AccountEntitlement {
  githubUserId: number
  plan: PlanTier
  maxHosts: number
  overrideMaxHosts: number | null
  billingCustomerId: string | null
  updatedAtMs: number
}

export type AdvertisedRouteKind =
  | 'lan'
  | 'tailnet'
  | 'tunnel'
  | 'relay'
  | 'custom'
  | 'cloudflared'
  | 'connect_relay'

export interface AdvertisedRouteRecord {
  url: string
  kind: AdvertisedRouteKind
  source: 'advertised'
}

export interface HostRepoSummary {
  fullName?: string
  repoFullName?: string
  name?: string
  path?: string
  branch?: string
  defaultBranch?: string
}

export type HostRepoEntry = string | HostRepoSummary

export interface HostRecord {
  hostId: string
  githubUserId: number
  displayName: string
  publicSpki: string
  hostLinkTokenHash: string
  e2eeOnly: boolean
  routes: AdvertisedRouteRecord[]
  repos: HostRepoEntry[]
  managedTunnelId: string | null
  managedHostname: string | null
  managedDnsRecordId: string | null
  managedTunnelToken: string | null
  tunnelReleasedAtMs: number | null
  lastSeenAtMs: number
  createdAtMs: number
}

export interface HostLinkRequestRecord {
  requestId: string
  code: string
  /** The only account allowed to approve; `null` lets any signed-in account redeem the link code. */
  targetGithubLogin: string | null
  /** SHA-256 of the one-click link code; the code itself is never stored. */
  linkCodeHash: string | null
  hostId: string
  displayName: string
  publicSpki: string
  status: 'pending' | 'approved' | 'claimed' | 'cancelled'
  approvedGithubUserId: number | null
  hostLinkToken: string | null
  failedAttempts?: number
  expiresAtMs: number
  createdAtMs: number
}

export interface ManagedTunnelAllocation {
  tunnelId: string
  hostname: string
  dnsRecordId: string
  tunnelToken: string
}

export const HOST_ONLINE_WINDOW_MS = 90_000
export const IDLE_TUNNEL_REAP_MS = 10 * 60 * 1000
export const ENROLLMENT_GRANT_TTL_MS = 5 * 60 * 1000
export const SESSION_TTL_MS = 30 * 24 * 60 * 60 * 1000
export const HOST_REQUEST_TTL_MS = 7 * 24 * 60 * 60 * 1000
export const HOST_LINK_CODE_TTL_MS = 15 * 60 * 1000
/** 24 random bytes (192 bits); a 6-digit code has about 20. */
export const HOST_LINK_CODE_BYTES = 24
export const DPOP_SKEW_MS = 60_000
export const MAX_HOST_REQUEST_ATTEMPTS = 5
export const RELAY_CONNECT_AUTH_HEADER = 'X-Troupe-Connect-Authorization'
