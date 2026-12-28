import { startConnectServer } from './server'
import type { DevRepoSeed } from './types'

export function parseDevReposJson(raw: string): DevRepoSeed[] {
  let parsed: unknown
  try {
    parsed = JSON.parse(raw)
  } catch (err) {
    throw new Error(
      `Invalid CONNECT_DEV_REPOS_JSON: malformed JSON (${err instanceof Error ? err.message : String(err)})`
    )
  }
  if (!Array.isArray(parsed)) {
    throw new Error('Invalid CONNECT_DEV_REPOS_JSON: expected a JSON array of repository seeds')
  }

  return parsed.map((item, idx) => {
    if (typeof item !== 'object' || item === null || Array.isArray(item)) {
      throw new Error(`Invalid CONNECT_DEV_REPOS_JSON[${idx}]: expected an object`)
    }
    const rec = item as Record<string, unknown>
    if (typeof rec.fullName !== 'string') {
      throw new Error(
        `Invalid CONNECT_DEV_REPOS_JSON[${idx}].fullName: expected 'owner/repo' string`
      )
    }
    const fullName = rec.fullName.trim()
    const parts = fullName.split('/')
    if (parts.length !== 2 || !parts[0] || !parts[1] || fullName.includes('..')) {
      throw new Error(
        `Invalid CONNECT_DEV_REPOS_JSON[${idx}].fullName: '${rec.fullName}' must be a valid 'owner/repo' slug`
      )
    }
    if (typeof rec.defaultBranch !== 'string' || rec.defaultBranch.trim().length === 0) {
      throw new Error(
        `Invalid CONNECT_DEV_REPOS_JSON[${idx}].defaultBranch: expected a non-empty branch string`
      )
    }
    if (typeof rec.isPrivate !== 'boolean') {
      throw new Error(`Invalid CONNECT_DEV_REPOS_JSON[${idx}].isPrivate: expected a boolean`)
    }
    if (rec.description !== undefined && typeof rec.description !== 'string') {
      throw new Error(`Invalid CONNECT_DEV_REPOS_JSON[${idx}].description: expected a string`)
    }
    if (
      rec.cloneBaseUrl !== undefined &&
      (typeof rec.cloneBaseUrl !== 'string' || rec.cloneBaseUrl.trim().length === 0)
    ) {
      throw new Error(
        `Invalid CONNECT_DEV_REPOS_JSON[${idx}].cloneBaseUrl: expected a non-empty URL string`
      )
    }

    return {
      fullName,
      defaultBranch: rec.defaultBranch.trim(),
      isPrivate: rec.isPrivate,
      ...(typeof rec.description === 'string' ? { description: rec.description } : {}),
      ...(typeof rec.cloneBaseUrl === 'string' ? { cloneBaseUrl: rec.cloneBaseUrl.trim() } : {})
    }
  })
}

export function resolveDevDbPath(raw = process.env.CONNECT_DB_PATH): string {
  const trimmed = raw?.trim()
  return trimmed ? trimmed : ':memory:'
}

export function shouldAllowEphemeralEncryptionKey(
  dbPath: string,
  tokenEncryptionSecret = process.env.TOKEN_ENCRYPTION_SECRET
): boolean {
  return dbPath === ':memory:' && !tokenEncryptionSecret?.trim()
}

if (import.meta.main) {
  const port = Number(process.env.CONNECT_PORT ?? '8787')
  const hostname = process.env.CONNECT_HOST ?? '127.0.0.1'
  const connectPublicUrl = process.env.CONNECT_PUBLIC_URL?.trim() ?? ''
  const appPublicUrl = process.env.APP_PUBLIC_URL ?? 'http://localhost:5173'
  const dbPath = resolveDevDbPath(process.env.CONNECT_DB_PATH)
  const devRepos = process.env.CONNECT_DEV_REPOS_JSON
    ? parseDevReposJson(process.env.CONNECT_DEV_REPOS_JSON)
    : undefined

  const running = await startConnectServer({
    port,
    hostname,
    dbPath,
    config: {
      connectPublicUrl,
      appPublicUrl,
      defaultMaxHosts: Number(process.env.DEFAULT_MAX_HOSTS ?? '3'),
      proMaxHosts: Number(process.env.PRO_MAX_HOSTS ?? '15'),
      teamMaxHosts: Number(process.env.TEAM_MAX_HOSTS ?? '50'),
      issuerPrivateKeyPkcs8: process.env.CONNECT_ISSUER_PRIVATE_PKCS8,
      issuerPublicKeySpki: process.env.CONNECT_ISSUER_PUBLIC_SPKI,
      tokenEncryptionSecret: process.env.TOKEN_ENCRYPTION_SECRET,
      allowEphemeralEncryptionKey: shouldAllowEphemeralEncryptionKey(
        dbPath,
        process.env.TOKEN_ENCRYPTION_SECRET
      ),
      githubClientId: process.env.GITHUB_CLIENT_ID,
      githubClientSecret: process.env.GITHUB_CLIENT_SECRET,
      githubAppId: process.env.GITHUB_APP_ID,
      githubAppPrivateKeyPem: process.env.GITHUB_APP_PRIVATE_KEY_PEM,
      billingWebhookSecret: process.env.BILLING_WEBHOOK_SECRET ?? 'dev_billing_secret',
      cloudflareApiToken: process.env.CLOUDFLARE_API_TOKEN,
      cloudflareAccountId: process.env.CLOUDFLARE_ACCOUNT_ID,
      cloudflareTunnelZoneId: process.env.CLOUDFLARE_TUNNEL_ZONE_ID,
      cloudflareTunnelDomain: process.env.CLOUDFLARE_TUNNEL_DOMAIN,
      ownerHashSecret: process.env.OWNER_HASH_SECRET,
      telemetryEndpoint: process.env.TELEMETRY_ENDPOINT,
      enableDevAuth: process.env.CONNECT_DEV_AUTH !== '0',
      devRepos
    }
  })

  console.log(
    `[troupe-connect] listening on ${running.url} (issuer=${running.runtime.issuerPublicSpki.slice(0, 16)}…)`
  )
}
