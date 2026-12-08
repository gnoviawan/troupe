import { startConnectServer } from './server'
import type { DevRepoSeed } from './types'

const port = Number(process.env.CONNECT_PORT ?? '8787')
const hostname = process.env.CONNECT_HOST ?? '127.0.0.1'
const publicUrl = process.env.CONNECT_PUBLIC_URL ?? `http://${hostname}:${port}`
const appPublicUrl = process.env.APP_PUBLIC_URL ?? 'http://localhost:5173'
const dbPath = process.env.CONNECT_DB_PATH ?? ':memory:'

let devRepos: DevRepoSeed[] | undefined
if (process.env.CONNECT_DEV_REPOS_JSON) {
  try {
    devRepos = JSON.parse(process.env.CONNECT_DEV_REPOS_JSON) as DevRepoSeed[]
  } catch {
    devRepos = undefined
  }
}

const running = await startConnectServer({
  port,
  hostname,
  dbPath,
  config: {
    connectPublicUrl: publicUrl,
    appPublicUrl,
    defaultMaxHosts: Number(process.env.DEFAULT_MAX_HOSTS ?? '3'),
    proMaxHosts: Number(process.env.PRO_MAX_HOSTS ?? '15'),
    teamMaxHosts: Number(process.env.TEAM_MAX_HOSTS ?? '50'),
    issuerPrivateKeyPkcs8: process.env.CONNECT_ISSUER_PRIVATE_PKCS8,
    issuerPublicKeySpki: process.env.CONNECT_ISSUER_PUBLIC_SPKI,
    githubClientId: process.env.GITHUB_CLIENT_ID,
    githubClientSecret: process.env.GITHUB_CLIENT_SECRET,
    billingWebhookSecret: process.env.BILLING_WEBHOOK_SECRET ?? 'dev_billing_secret',
    cloudflareApiToken: process.env.CLOUDFLARE_API_TOKEN,
    cloudflareAccountId: process.env.CLOUDFLARE_ACCOUNT_ID,
    cloudflareTunnelZoneId: process.env.CLOUDFLARE_TUNNEL_ZONE_ID,
    cloudflareTunnelDomain: process.env.CLOUDFLARE_TUNNEL_DOMAIN,
    enableDevAuth: process.env.CONNECT_DEV_AUTH !== '0',
    devRepos
  }
})

console.log(
  `[troupe-connect] listening on ${running.url} (issuer=${running.runtime.issuerPublicSpki.slice(0, 16)}…)`
)
