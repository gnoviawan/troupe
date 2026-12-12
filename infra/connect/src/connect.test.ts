import { Database } from 'bun:sqlite'
import { afterEach, describe, expect, test } from 'bun:test'
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { redactCliArgs } from '../../../scripts/dev-connect-demo'
import { atRestSecretMaterial, createConnectRuntime, sessionTokenStorageId } from './app'
import {
  createDpopHeader,
  decodeJsonB64Url,
  fromBase64Url,
  generateP256KeyPair,
  hostAttestationTranscript,
  hostRelayAuthTranscript,
  randomToken,
  type SerializedP256KeyPair,
  signGithubAppJwt,
  signHmacSha256Hex,
  signP256Transcript,
  toBase64Url,
  verifyEnrollmentGrant
} from './crypto'
import {
  parseDevReposJson,
  resolveDevDbPath,
  shouldAllowEphemeralEncryptionKey
} from './dev-server'
import { listUserGithubRepos, mintEphemeralRepoCloneToken, RepoAccessDeniedError } from './github'
import { isAllowedOAuthRedirect } from './oauth'
import { HostRelayRoom, RelayRoomHub, type RelaySocketLike } from './relay-room'
import { type RunningConnectServer, startConnectServer, wrapBunRelaySocket } from './server'
import { SqliteConnectStore } from './store'
import {
  CloudflareApiTunnelProvider,
  RelayOnlyTunnelProvider,
  reapIdleTunnels,
  TunnelDeprovisionError,
  type TunnelProvider
} from './tunnels'
import {
  type ConnectConfig,
  type ConnectUser,
  IDLE_TUNNEL_REAP_MS,
  type ManagedTunnelAllocation
} from './types'
import workerEntry, { ControlPlaneRoom, RelayHostRoom, type WorkerEnv } from './worker'

const REPO_ROOT = resolve(import.meta.dir, '../../..')
const TEST_SCRATCH_BASE = join(REPO_ROOT, '.termul', 'test-scratch')

class FakeTunnelProvider implements TunnelProvider {
  public provisioned: string[] = []
  public deprovisioned: string[] = []
  public onProvision?: (hostId: string) => Promise<void> | void
  public onDeprovision?: (tunnelId: string) => Promise<void> | void

  async provision(input: {
    githubUserId: number
    hostId: string
  }): Promise<ManagedTunnelAllocation> {
    if (this.onProvision) {
      await this.onProvision(input.hostId)
    }
    this.provisioned.push(input.hostId)
    return {
      tunnelId: `tun_${input.hostId}_${this.provisioned.length}`,
      hostname: `${input.hostId}.host.usetroupe.dev`,
      dnsRecordId: `dns_${input.hostId}_${this.provisioned.length}`,
      tunnelToken: `cf_tok_${input.hostId}_${this.provisioned.length}`
    }
  }

  async deprovision(input: { tunnelId: string; dnsRecordId: string | null }): Promise<void> {
    if (this.onDeprovision) {
      await this.onDeprovision(input.tunnelId)
    }
    this.deprovisioned.push(input.tunnelId)
  }
}

async function generateTestRsaKeys(): Promise<{
  pkcs8Pem: string
  pkcs1Pem: string
  publicKey: CryptoKey
}> {
  const pair = await crypto.subtle.generateKey(
    {
      name: 'RSASSA-PKCS1-v1_5',
      modulusLength: 2048,
      publicExponent: new Uint8Array([1, 0, 1]),
      hash: 'SHA-256'
    },
    true,
    ['sign', 'verify']
  )
  const pkcs8Bytes = new Uint8Array(await crypto.subtle.exportKey('pkcs8', pair.privateKey))
  let bin8 = ''
  for (const b of pkcs8Bytes) bin8 += String.fromCharCode(b)
  const pkcs8Pem = `-----BEGIN PRIVATE KEY-----\n${btoa(bin8)}\n-----END PRIVATE KEY-----`

  // Extract inner RSAPrivateKey OCTET STRING from PKCS#8 PrivateKeyInfo to produce a real PKCS#1 PEM
  let offset = 0
  if (pkcs8Bytes[offset++] !== 0x30) throw new Error('expected SEQUENCE')
  const seqLenByte = pkcs8Bytes[offset++]!
  if (seqLenByte & 0x80) offset += seqLenByte & 0x7f
  // version INTEGER (02 01 00) + AlgorithmIdentifier SEQUENCE (30 0d ...) = 18 bytes
  offset += 18
  if (pkcs8Bytes[offset++] !== 0x04) throw new Error('expected OCTET STRING')
  const octLenByte = pkcs8Bytes[offset++]!
  let pkcs1Len = octLenByte
  if (octLenByte & 0x80) {
    const nBytes = octLenByte & 0x7f
    pkcs1Len = 0
    for (let i = 0; i < nBytes; i++) pkcs1Len = (pkcs1Len << 8) | pkcs8Bytes[offset++]!
  }
  const pkcs1Bytes = pkcs8Bytes.subarray(offset, offset + pkcs1Len)
  let bin1 = ''
  for (const b of pkcs1Bytes) bin1 += String.fromCharCode(b)
  const pkcs1Pem = `-----BEGIN RSA PRIVATE KEY-----\n${btoa(bin1)}\n-----END RSA PRIVATE KEY-----`

  return { pkcs8Pem, pkcs1Pem, publicKey: pair.publicKey }
}

function extractSetCookies(headers: Headers): Record<string, string> {
  const rawList =
    typeof (headers as unknown as { getSetCookie?: () => string[] }).getSetCookie === 'function'
      ? (headers as unknown as { getSetCookie: () => string[] }).getSetCookie()
      : [headers.get('Set-Cookie') ?? ''].filter(Boolean)
  const out: Record<string, string> = {}
  for (const cookie of rawList) {
    const first = cookie.split(';')[0] ?? ''
    const eq = first.indexOf('=')
    if (eq > 0) {
      out[first.slice(0, eq).trim()] = first.slice(eq + 1).trim()
    }
  }
  return out
}

describe('Troupe Connect control plane, security hardening, OAuth polls, GitHub App minting, tunnels, and relay', () => {
  let srv: RunningConnectServer | null = null
  let currentNow = 1_800_000_000_000
  const scratchDirs: string[] = []

  afterEach(() => {
    srv?.stop()
    srv = null
    while (scratchDirs.length > 0) {
      const dir = scratchDirs.pop()!
      rmSync(dir, { recursive: true, force: true })
    }
  })

  async function boot(
    tunnels?: TunnelProvider,
    configOverrides?: Partial<ConnectConfig>,
    fetchImpl?: typeof fetch
  ): Promise<RunningConnectServer> {
    currentNow = 1_800_000_000_000
    srv = await startConnectServer({
      tunnels,
      now: () => currentNow,
      fetchImpl,
      config: {
        connectPublicUrl: '',
        appPublicUrl: 'http://localhost:5173',
        defaultMaxHosts: 3,
        proMaxHosts: 15,
        teamMaxHosts: 50,
        billingWebhookSecret: 'whsec_test_polar_stripe',
        enableDevAuth: true,
        ...configOverrides
      }
    })
    if (!configOverrides?.connectPublicUrl) {
      srv.runtime.config.connectPublicUrl = srv.url
    }
    return srv
  }

  async function loginDev(s: RunningConnectServer, devLogin = 'gnoviawan', devUserId = 101) {
    const res = await fetch(`${s.url}/v1/auth/token-login`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ devLogin, devUserId })
    })
    expect(res.status).toBe(200)
    return (await res.json()) as {
      sessionToken: string
      issuerPublicSpki: string
      user: { githubUserId: number; githubLogin: string }
    }
  }

  async function linkHost(
    s: RunningConnectServer,
    sessionToken: string,
    githubUserId: number,
    hostId: string,
    displayName: string,
    options?: {
      keys?: SerializedP256KeyPair
      e2eeOnly?: boolean
      routes?: unknown
      repos?: unknown
    }
  ) {
    const hostKeys = options?.keys ?? (await generateP256KeyPair())
    const sig = await signP256Transcript(
      hostKeys.privatePkcs8,
      hostAttestationTranscript(hostId, githubUserId, currentNow)
    )
    const body: Record<string, unknown> = {
      hostId,
      displayName,
      publicSpki: hostKeys.publicSpki,
      timestampMs: currentNow,
      signature: sig,
      ...(options?.e2eeOnly !== undefined ? { e2eeOnly: options.e2eeOnly } : {}),
      routes:
        options && 'routes' in options
          ? options.routes
          : [{ url: 'http://192.168.1.20:4123', kind: 'lan', source: 'advertised' }],
      repos: options && 'repos' in options ? options.repos : ['gnoviawan/troupe']
    }
    const res = await fetch(`${s.url}/v1/hosts/link`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify(body)
    })
    return { res, hostKeys }
  }

  test('enforces 3-host Free plan limit, blocks cross-account takeover and key replacement, preserves same-owner pending relink in fleet, and upgrades via billing webhook', async () => {
    const fakeTunnels = new FakeTunnelProvider()
    const s = await boot(fakeTunnels)
    const auth = await loginDev(s)
    const hostKeysByIndex = new Map<number, SerializedP256KeyPair>()

    for (let i = 1; i <= 3; i++) {
      const { res, hostKeys } = await linkHost(
        s,
        auth.sessionToken,
        auth.user.githubUserId,
        `host-${i}`,
        `Mac ${i}`
      )
      expect(res.status).toBe(200)
      hostKeysByIndex.set(i, hostKeys)
    }

    // Same-owner, same-key relink of host-2 succeeds even at the 3-host cap
    const host2Keys = hostKeysByIndex.get(2)!
    const relink = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'host-2',
      'Mac 2 Renamed',
      { keys: host2Keys }
    )
    expect(relink.res.status).toBe(200)

    // Key-replacement without unlinking first MUST fail with 409 HOST_KEY_MISMATCH
    const mismatchedKeyRelink = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'host-2',
      'Mac 2 Forged Key'
    )
    expect(mismatchedKeyRelink.res.status).toBe(409)
    expect(((await mismatchedKeyRelink.res.json()) as { code: string }).code).toBe(
      'HOST_KEY_MISMATCH'
    )

    // Cross-account takeover of host-2 MUST fail with 409 HOST_OWNERSHIP_CONFLICT
    const intruder = await loginDev(s, 'other-dev', 909)
    const takeoverAttempt = await linkHost(
      s,
      intruder.sessionToken,
      intruder.user.githubUserId,
      'host-2',
      'Stolen Host',
      { keys: host2Keys }
    )
    expect(takeoverAttempt.res.status).toBe(409)
    expect(((await takeoverAttempt.res.json()) as { code: string }).code).toBe(
      'HOST_OWNERSHIP_CONFLICT'
    )

    // Headless cross-account takeover & headless key-mismatch are also blocked at /approve
    const crossHeadlessReq = (await (
      await fetch(`${s.url}/v1/host-requests`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          targetGithubLogin: 'other-dev',
          hostId: 'host-2',
          displayName: 'Stolen via Headless',
          publicSpki: host2Keys.publicSpki
        })
      })
    ).json()) as { requestId: string; code: string }

    // Cross-owner pending request for host-2 is hidden from intruder's /v1/fleet
    const intruderFleet = (await (
      await fetch(`${s.url}/v1/fleet`, {
        headers: { Authorization: `Bearer ${intruder.sessionToken}` }
      })
    ).json()) as { pendingRequests: Array<{ requestId: string }> }
    expect(intruderFleet.pendingRequests).toHaveLength(0)

    const crossApprove = await fetch(
      `${s.url}/v1/host-requests/${crossHeadlessReq.requestId}/approve`,
      {
        method: 'POST',
        headers: {
          Authorization: `Bearer ${intruder.sessionToken}`,
          'Content-Type': 'application/json'
        },
        body: JSON.stringify({ code: crossHeadlessReq.code })
      }
    )
    expect(crossApprove.status).toBe(409)
    expect(((await crossApprove.json()) as { code: string }).code).toBe('HOST_OWNERSHIP_CONFLICT')

    // Same-owner, matching-publicSpki pending relink request stays visible in /v1/fleet and approves cleanly!
    const sameOwnerRelinkReq = (await (
      await fetch(`${s.url}/v1/host-requests`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          targetGithubLogin: 'gnoviawan',
          hostId: 'host-2',
          displayName: 'Mac 2 Headless Relink',
          publicSpki: host2Keys.publicSpki
        })
      })
    ).json()) as { requestId: string; code: string }

    const ownerFleet = (await (
      await fetch(`${s.url}/v1/fleet`, {
        headers: { Authorization: `Bearer ${auth.sessionToken}` }
      })
    ).json()) as { pendingRequests: Array<{ requestId: string; hostId: string }> }
    expect(ownerFleet.pendingRequests.map((r) => r.requestId)).toContain(
      sameOwnerRelinkReq.requestId
    )

    const sameOwnerApprove = await fetch(
      `${s.url}/v1/host-requests/${sameOwnerRelinkReq.requestId}/approve`,
      {
        method: 'POST',
        headers: {
          Authorization: `Bearer ${auth.sessionToken}`,
          'Content-Type': 'application/json'
        },
        body: JSON.stringify({ code: sameOwnerRelinkReq.code })
      }
    )
    expect(sameOwnerApprove.status).toBe(200)

    // Linking a 4th distinct host fails with HOST_LIMIT_EXCEEDED
    const fourth = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'host-4',
      'Cloud Box 4'
    )
    expect(fourth.res.status).toBe(403)
    const errBody = (await fourth.res.json()) as { code: string; details: { maxHosts: number } }
    expect(errBody.code).toBe('HOST_LIMIT_EXCEEDED')
    expect(errBody.details.maxHosts).toBe(3)

    // Upgrade to Pro via signed billing webhook
    const webhookBody = JSON.stringify({
      githubUserId: auth.user.githubUserId,
      plan: 'pro',
      billingCustomerId: 'cus_polar_123'
    })
    const badWebhook = await fetch(`${s.url}/v1/webhooks/billing`, {
      method: 'POST',
      headers: { 'X-Billing-Signature': 'deadbeef' },
      body: webhookBody
    })
    expect(badWebhook.status).toBe(401)

    const goodSig = await signHmacSha256Hex('whsec_test_polar_stripe', webhookBody)
    const okWebhook = await fetch(`${s.url}/v1/webhooks/billing`, {
      method: 'POST',
      headers: { 'X-Billing-Signature': goodSig },
      body: webhookBody
    })
    expect(okWebhook.status).toBe(200)

    const fourthAfterPro = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'host-4',
      'Cloud Box 4'
    )
    expect(fourthAfterPro.res.status).toBe(200)
  })

  test('validates routes and repos payloads in /v1/hosts/link and /v1/hosts/heartbeat while preserving undefined vs []', async () => {
    const s = await boot()
    const auth = await loginDev(s)

    const badRoutes = await linkHost(s, auth.sessionToken, auth.user.githubUserId, 'val-1', 'Box', {
      routes: [{ url: 'http://127.0.0.1:4123', kind: 'bogus_kind' }]
    })
    expect(badRoutes.res.status).toBe(400)

    const badRepos = await linkHost(s, auth.sessionToken, auth.user.githubUserId, 'val-1', 'Box', {
      repos: [{}]
    })
    expect(badRepos.res.status).toBe(400)

    const linked = await linkHost(s, auth.sessionToken, auth.user.githubUserId, 'val-1', 'Box', {
      e2eeOnly: true,
      routes: [
        { url: 'http://100.64.0.2:4123', kind: 'tailnet' },
        { url: 'https://cf.usetroupe.dev', kind: 'cloudflared' }
      ],
      repos: [{ fullName: 'gnoviawan/troupe', defaultBranch: 'dev' }]
    })
    expect(linked.res.status).toBe(200)
    const { hostLinkToken } = (await linked.res.json()) as { hostLinkToken: string }

    // Malformed heartbeat routes/repos rejected with 400
    const badHb = await fetch(`${s.url}/v1/hosts/heartbeat`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${hostLinkToken}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ hostId: 'val-1', routes: 'not-an-array' })
    })
    expect(badHb.status).toBe(400)

    // Omitting routes/repos on heartbeat preserves existing arrays
    const keepHb = await fetch(`${s.url}/v1/hosts/heartbeat`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${hostLinkToken}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ hostId: 'val-1' })
    })
    expect(keepHb.status).toBe(200)
    expect(s.runtime.store.getHost('val-1')?.repos).toHaveLength(1)

    // Passing [] explicitly clears repos
    const clearHb = await fetch(`${s.url}/v1/hosts/heartbeat`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${hostLinkToken}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ hostId: 'val-1', repos: [] })
    })
    expect(clearHb.status).toBe(200)
    expect(s.runtime.store.getHost('val-1')?.repos).toEqual([])
  })

  test('rejects leaked sha256:... session digests as Bearer tokens and enforces external TOKEN_ENCRYPTION_SECRET on persistent DBs', async () => {
    const s = await boot()
    const auth = await loginDev(s)
    const leakedDigest = await sessionTokenStorageId(auth.sessionToken)
    expect(leakedDigest.startsWith('sha256:')).toBe(true)

    // Stored digest exists in SQLite sessions table, yet presenting it as Bearer MUST fail with 401!
    expect(s.runtime.store.getUserBySession(leakedDigest, currentNow)).not.toBeNull()

    const meWithDigest = await fetch(`${s.url}/v1/me`, {
      headers: { Authorization: `Bearer ${leakedDigest}` }
    })
    expect(meWithDigest.status).toBe(401)

    // Calling /v1/auth/logout with a leaked digest must NOT revoke the user's real session
    await fetch(`${s.url}/v1/auth/logout`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${leakedDigest}` }
    })
    const meWithRealToken = await fetch(`${s.url}/v1/me`, {
      headers: { Authorization: `Bearer ${auth.sessionToken}` }
    })
    expect(meWithRealToken.status).toBe(200)

    // Ephemeral encryption key is never derived from issuerPrivatePkcs8 and never persisted in kv_meta
    expect(atRestSecretMaterial(s.runtime)).not.toBe(s.runtime.issuerPrivatePkcs8)
    expect(s.runtime.store.getMeta('token_encryption_secret')).toBeNull()

    // Persistent SQLite path without TOKEN_ENCRYPTION_SECRET (and without allowEphemeralEncryptionKey) MUST fail
    mkdirSync(TEST_SCRATCH_BASE, { recursive: true, mode: 0o700 })
    const dir = mkdtempSync(join(TEST_SCRATCH_BASE, 'persist-sec-'))
    scratchDirs.push(dir)

    await expect(
      startConnectServer({
        dbPath: join(dir, 'connect.sqlite'),
        config: {
          connectPublicUrl: 'https://connect.usetroupe.dev',
          appPublicUrl: 'https://app.usetroupe.dev',
          defaultMaxHosts: 3,
          proMaxHosts: 15,
          teamMaxHosts: 50
        }
      })
    ).rejects.toThrow(/TOKEN_ENCRYPTION_SECRET/)

    // Direct createConnectRuntime without allowEphemeralEncryptionKey also rejects
    const memStore = new SqliteConnectStore(':memory:')
    try {
      await expect(
        createConnectRuntime({
          config: {
            connectPublicUrl: 'https://connect.usetroupe.dev',
            appPublicUrl: 'https://app.usetroupe.dev',
            defaultMaxHosts: 3,
            proMaxHosts: 15,
            teamMaxHosts: 50
          },
          store: memStore,
          tunnels: new RelayOnlyTunnelProvider(),
          relayHub: new RelayRoomHub()
        })
      ).rejects.toThrow(/TOKEN_ENCRYPTION_SECRET/)
    } finally {
      memStore.close()
    }
  })

  test('preserves old hostLinkToken when relink provision throws, rolls back failed first link, deprovisions on concurrent unlink, and deprovisions tunnel when switching to e2eeOnly', async () => {
    const fakeTunnels = new FakeTunnelProvider()
    const s = await boot(fakeTunnels)
    const auth = await loginDev(s)

    // 1. First-time link where provision() throws rolls back the host row so quota is not leaked
    fakeTunnels.onProvision = () => {
      throw new Error('Cloudflare 503 outage')
    }
    const failedFirst = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'rollback-host',
      'Rollback Host'
    )
    expect(failedFirst.res.status).toBe(502)
    expect(s.runtime.store.getHost('rollback-host')).toBeNull()
    fakeTunnels.onProvision = undefined

    // 2. Link host in e2eeOnly: true mode (no tunnel yet), then relink with e2eeOnly: false while provision() throws:
    //    existing hostLinkToken MUST remain valid!
    const initial = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'safe-relink',
      'Safe Relink',
      { e2eeOnly: true }
    )
    expect(initial.res.status).toBe(200)
    const initialJson = (await initial.res.json()) as { hostLinkToken: string }

    fakeTunnels.onProvision = () => {
      throw new Error('Tunnel allocate failed during relink')
    }
    const failedRelink = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'safe-relink',
      'Safe Relink Cloud',
      { keys: initial.hostKeys, e2eeOnly: false }
    )
    expect(failedRelink.res.status).toBe(502)
    fakeTunnels.onProvision = undefined

    // Old hostLinkToken still authenticates heartbeat and host is still e2eeOnly: true!
    const hbStillValid = await fetch(`${s.url}/v1/hosts/heartbeat`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${initialJson.hostLinkToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ hostId: 'safe-relink' })
    })
    expect(hbStillValid.status).toBe(200)
    expect(s.runtime.store.getHost('safe-relink')?.e2eeOnly).toBe(true)

    // 3. Relink into e2eeOnly: false succeeds and provisions tunnel; switching back to e2eeOnly: true via heartbeat deprovisions it!
    const upgradedRelink = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'safe-relink',
      'Safe Relink Cloud',
      { keys: initial.hostKeys, e2eeOnly: false }
    )
    expect(upgradedRelink.res.status).toBe(200)
    const upgradedJson = (await upgradedRelink.res.json()) as {
      hostLinkToken: string
      managedHostname: string | null
    }
    expect(upgradedJson.managedHostname).toBe('safe-relink.host.usetroupe.dev')
    const allocatedTunnelId = s.runtime.store.getHost('safe-relink')?.managedTunnelId ?? ''
    expect(allocatedTunnelId).toBeTruthy()

    // If deprovision throws when heartbeat tries to switch to e2eeOnly: true, e2eeOnly is NOT flipped!
    fakeTunnels.onDeprovision = () => {
      throw new Error('CF delete failed')
    }
    const failedSwitchHb = await fetch(`${s.url}/v1/hosts/heartbeat`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${upgradedJson.hostLinkToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ hostId: 'safe-relink', e2eeOnly: true })
    })
    expect(failedSwitchHb.status).toBe(502)
    expect(s.runtime.store.getHost('safe-relink')?.e2eeOnly).toBe(false)
    expect(s.runtime.store.getHost('safe-relink')?.managedTunnelId).toBe(allocatedTunnelId)

    // DELETE /v1/hosts/:id also refuses to delete host row when deprovision fails
    const failedDelete = await fetch(`${s.url}/v1/hosts/safe-relink`, {
      method: 'DELETE',
      headers: { Authorization: `Bearer ${auth.sessionToken}` }
    })
    expect(failedDelete.status).toBe(502)
    expect(s.runtime.store.getHost('safe-relink')).not.toBeNull()

    // Once deprovision succeeds, heartbeat switching to e2eeOnly: true deprovisions and clears managed tunnel
    fakeTunnels.onDeprovision = undefined
    const okSwitchHb = await fetch(`${s.url}/v1/hosts/heartbeat`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${upgradedJson.hostLinkToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ hostId: 'safe-relink', e2eeOnly: true })
    })
    expect(okSwitchHb.status).toBe(200)
    expect(fakeTunnels.deprovisioned).toContain(allocatedTunnelId)
    expect(s.runtime.store.getHost('safe-relink')?.e2eeOnly).toBe(true)
    expect(s.runtime.store.getHost('safe-relink')?.managedTunnelId).toBeNull()

    // Also verify switching to e2eeOnly: true via direct /v1/hosts/link deprovisions existing tunnel
    const withTunnel = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'link-e2ee-switch',
      'Switch Box',
      { e2eeOnly: false }
    )
    expect(withTunnel.res.status).toBe(200)
    const switchTunId = s.runtime.store.getHost('link-e2ee-switch')?.managedTunnelId ?? ''
    const switchedViaLink = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'link-e2ee-switch',
      'Switch Box E2EE',
      { keys: withTunnel.hostKeys, e2eeOnly: true }
    )
    expect(switchedViaLink.res.status).toBe(200)
    expect(fakeTunnels.deprovisioned).toContain(switchTunId)
    expect(s.runtime.store.getHost('link-e2ee-switch')?.managedTunnelId).toBeNull()

    // 4. Concurrent unlink while provision() is in flight immediately deprovisions orphan allocation
    fakeTunnels.onProvision = (hid) => {
      if (hid === 'race-unlink') {
        s.runtime.store.removeHost('race-unlink')
      }
    }
    const raced = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'race-unlink',
      'Race Unlink'
    )
    expect(raced.res.status).toBe(409)
    expect(((await raced.res.json()) as { code: string }).code).toBe('HOST_UNLINKED')
    expect(fakeTunnels.deprovisioned.some((id) => id.startsWith('tun_race-unlink_'))).toBe(true)
  })

  test('verifies DPoP proof, rejects replayed jti, issues signed AccountEnrollmentGrant, and serializes 10-min idle tunnel reaper', async () => {
    const fakeTunnels = new FakeTunnelProvider()
    const s = await boot(fakeTunnels)
    const auth = await loginDev(s)

    const h1 = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'mac-studio',
      'Home Mac Studio'
    )
    const h1Json = (await h1.res.json()) as { hostLinkToken: string; managedHostname: string }
    expect(h1Json.managedHostname).toBe('mac-studio.host.usetroupe.dev')

    const h2 = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'sleeping-laptop',
      'Laptop'
    )
    expect(h2.res.status).toBe(200)
    const laptopTunId = s.runtime.store.getHost('sleeping-laptop')?.managedTunnelId ?? ''

    const clientKeys = await generateP256KeyPair()
    const jti = randomToken(16)
    const dpop = await createDpopHeader(clientKeys.privatePkcs8, {
      jti,
      htm: 'POST',
      htu: '/v1/grants',
      iat: currentNow,
      publicSpki: clientKeys.publicSpki
    })
    const grantRes = await fetch(`${s.url}/v1/grants`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${auth.sessionToken}`,
        'X-Troupe-Dpop': dpop,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ hostId: 'mac-studio' })
    })
    expect(grantRes.status).toBe(200)
    const grantBody = (await grantRes.json()) as { connectGrant: string }
    const verified = await verifyEnrollmentGrant(auth.issuerPublicSpki, grantBody.connectGrant)
    expect(verified?.hostId).toBe('mac-studio')
    expect(verified?.devicePublicSpki).toBe(clientKeys.publicSpki)

    const replayRes = await fetch(`${s.url}/v1/grants`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${auth.sessionToken}`,
        'X-Troupe-Dpop': dpop,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ hostId: 'mac-studio' })
    })
    expect(replayRes.status).toBe(401)

    currentNow += 8 * 60 * 1000
    const hb = await fetch(`${s.url}/v1/hosts/heartbeat`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${h1Json.hostLinkToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ hostId: 'mac-studio' })
    })
    expect(hb.status).toBe(200)

    currentNow += 3 * 60 * 1000

    // Overlapping reaper calls are serialized so the tunnel is deprovisioned only once
    let releaseDeprov!: () => void
    const gate = new Promise<void>((r) => {
      releaseDeprov = r
    })
    fakeTunnels.onDeprovision = async () => {
      await gate
    }
    const run1 = reapIdleTunnels(
      s.runtime.store,
      fakeTunnels,
      currentNow,
      IDLE_TUNNEL_REAP_MS,
      s.runtime.hostLocks
    )
    const run2 = reapIdleTunnels(
      s.runtime.store,
      fakeTunnels,
      currentNow,
      IDLE_TUNNEL_REAP_MS,
      s.runtime.hostLocks
    )
    expect(await run2).toBe(0)
    releaseDeprov()
    expect(await run1).toBe(1)
    expect(fakeTunnels.deprovisioned).toEqual([laptopTunId])
  })

  test('supports single-winner headless request claim, strips Origin on relayed POST, and handles brute-force lockout', async () => {
    const s = await boot()
    const auth = await loginDev(s, 'gnoviawan', 202)
    const headlessKeys = await generateP256KeyPair()

    const reqRes = await fetch(`${s.url}/v1/host-requests`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        targetGithubLogin: 'gnoviawan',
        hostId: 'vps-headless',
        displayName: 'Staging Linux Box',
        publicSpki: headlessKeys.publicSpki
      })
    })
    expect(reqRes.status).toBe(200)
    const { requestId, code } = (await reqRes.json()) as { requestId: string; code: string }

    const appRes = await fetch(`${s.url}/v1/host-requests/${requestId}/approve`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${auth.sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ code })
    })
    expect(appRes.status).toBe(200)

    // Concurrent pollers racing on GET /v1/host-requests/:id -> strictly ONE winner gets hostLinkToken!
    const claims = await Promise.all(
      Array.from({ length: 6 }, async () => {
        const r = await fetch(`${s.url}/v1/host-requests/${requestId}`)
        return (await r.json()) as { status: string; hostLinkToken?: string }
      })
    )
    const winners = claims.filter((c) => c.status === 'approved' && Boolean(c.hostLinkToken))
    const losers = claims.filter((c) => c.status === 'claimed' && c.hostLinkToken === undefined)
    expect(winners).toHaveLength(1)
    expect(losers).toHaveLength(5)
    expect(winners[0]!.hostLinkToken!.startsWith('thl_')).toBe(true)

    const wsBase = s.url.replace('http://', 'ws://')
    const ts = currentNow
    const relaySig = await signP256Transcript(
      headlessKeys.privatePkcs8,
      hostRelayAuthTranscript('vps-headless', ts)
    )
    const hostWs = new WebSocket(
      `${wsBase}/v1/relay/vps-headless/host?ts=${ts}&sig=${encodeURIComponent(relaySig)}`
    )
    await new Promise<void>((resolvePromise, rejectPromise) => {
      hostWs.onopen = () => resolvePromise()
      hostWs.onerror = () => rejectPromise(new Error('hostWs failed'))
    })

    const wireCaptured: string[] = []
    s.runtime.relayHub.room('vps-headless').onWireTap = (raw) => wireCaptured.push(raw)

    hostWs.onmessage = (ev) => {
      const msg = JSON.parse(String(ev.data)) as {
        type: string
        channelId?: string
        data?: string
        reqId?: string
        path?: string
        method?: string
        headers?: Record<string, string>
      }
      if (msg.type === 'ws_frame' && msg.channelId) {
        hostWs.send(
          JSON.stringify({
            type: 'ws_frame',
            channelId: msg.channelId,
            data: `e2ee_reply:${msg.data}`
          })
        )
      } else if (msg.type === 'http_req' && msg.reqId) {
        if (msg.path === '/no-content') {
          hostWs.send(
            JSON.stringify({
              type: 'http_res',
              reqId: msg.reqId,
              status: 204,
              headers: {},
              bodyB64: ''
            })
          )
          return
        }
        const receivedHeaders = msg.headers ?? {}
        const lowerKeys = Object.keys(receivedHeaders).map((k) => k.toLowerCase())
        const body = JSON.stringify({
          success: true,
          method: msg.method,
          path: msg.path,
          leakedConnectHeader: lowerKeys.includes('x-troupe-connect-authorization'),
          leakedOriginHeader: lowerKeys.includes('origin'),
          leakedAuthHeader: lowerKeys.includes('authorization')
        })
        hostWs.send(
          JSON.stringify({
            type: 'http_res',
            reqId: msg.reqId,
            status: 200,
            headers: { 'Content-Type': 'application/json' },
            bodyB64: toBase64Url(new TextEncoder().encode(body))
          })
        )
      }
    }

    const clientWs = new WebSocket(`${wsBase}/v1/relay/vps-headless/ws`)
    const replyPromise = new Promise<string>((resolvePromise) => {
      clientWs.onmessage = (ev) => resolvePromise(String(ev.data))
    })
    await new Promise<void>((resolvePromise) => {
      clientWs.onopen = () => resolvePromise()
    })
    clientWs.send('e2ee:iv_abc123:ciphertext_opaque_payload')
    expect(await replyPromise).toBe('e2ee_reply:e2ee:iv_abc123:ciphertext_opaque_payload')
    expect(wireCaptured.some((f) => f.includes('ciphertext_opaque_payload'))).toBe(true)

    // Cross-origin relayed POST strips Origin, X-Troupe-Connect-Authorization, and tcs_ Authorization before reaching loopback host
    const postRes = await fetch(`${s.url}/v1/relay/vps-headless/projects/action?active=1`, {
      method: 'POST',
      headers: {
        Origin: 'https://app.usetroupe.dev',
        'X-Troupe-Connect-Authorization': `Bearer ${auth.sessionToken}`,
        Authorization: `Bearer ${auth.sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ ping: true })
    })
    expect(postRes.status).toBe(200)
    expect(postRes.headers.get('Access-Control-Allow-Origin')).toBe('https://app.usetroupe.dev')
    expect(await postRes.json()).toEqual({
      success: true,
      method: 'POST',
      path: '/projects/action?active=1',
      leakedConnectHeader: false,
      leakedOriginHeader: false,
      leakedAuthHeader: false
    })

    // Relayed 204 bodyless HTTP response succeeds cleanly over HTTP
    const noContentRes = await fetch(`${s.url}/v1/relay/vps-headless/no-content`, {
      headers: { 'X-Troupe-Connect-Authorization': `Bearer ${auth.sessionToken}` }
    })
    expect(noContentRes.status).toBe(204)

    // Brute-force lockout after 5 wrong guesses commits failed_attempts inside BEGIN IMMEDIATE transaction
    const bruteHostKey = await generateP256KeyPair()
    const bruteReq = (await (
      await fetch(`${s.url}/v1/host-requests`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          targetGithubLogin: 'gnoviawan',
          hostId: 'brute-target',
          displayName: 'Brute Target',
          publicSpki: bruteHostKey.publicSpki
        })
      })
    ).json()) as { requestId: string; code: string }
    const wrongCode = bruteReq.code === '000000' ? '999999' : '000000'
    for (let i = 1; i <= 4; i++) {
      const attemptRes = await fetch(`${s.url}/v1/host-requests/${bruteReq.requestId}/approve`, {
        method: 'POST',
        headers: {
          Authorization: `Bearer ${auth.sessionToken}`,
          'Content-Type': 'application/json'
        },
        body: JSON.stringify({ code: wrongCode })
      })
      expect(attemptRes.status).toBe(400)
      expect(s.runtime.store.getHostLinkRequest(bruteReq.requestId)?.failedAttempts).toBe(i)
    }
    const fifthAttempt = await fetch(`${s.url}/v1/host-requests/${bruteReq.requestId}/approve`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${auth.sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ code: wrongCode })
    })
    expect(fifthAttempt.status).toBe(429)

    const afterLockout = await fetch(`${s.url}/v1/host-requests/${bruteReq.requestId}/approve`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${auth.sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ code: bruteReq.code })
    })
    expect(afterLockout.status).toBe(404)

    clientWs.close()
    hostWs.close()
  })

  test('HostRelayRoom handles 204/304 null-body responses, detaches H1 before attaching H2, and detaches on sendToHost failure', async () => {
    const room = new HostRelayRoom('room-unit')

    const h1Sent: string[] = []
    const h1Closed: Array<{ code?: number; reason?: string }> = []
    const h1: RelaySocketLike = {
      send: (d) => h1Sent.push(typeof d === 'string' ? d : '<bin>'),
      close: (code, reason) => h1Closed.push({ code, reason })
    }
    room.attachHost(h1)

    // 1. 204 and 304 bodyless responses resolve immediately without throwing
    for (const status of [204, 304]) {
      const p = room.forwardHttp(new Request('http://localhost/ping'), '/ping')
      const reqFrame = JSON.parse(h1Sent.pop()!) as { reqId: string }
      room.onHostMessage(
        JSON.stringify({
          type: 'http_res',
          reqId: reqFrame.reqId,
          status,
          headers: { ETag: '"v1"' },
          bodyB64: toBase64Url(new TextEncoder().encode('ignored-for-null-body'))
        })
      )
      const res = await p
      expect(res.status).toBe(status)
      expect(await res.text()).toBe('')
    }

    // Out-of-range status falls back to 502 RELAY_BAD_RESPONSE rather than hanging
    const badStatusPromise = room.forwardHttp(new Request('http://localhost/bad'), '/bad')
    const badReqFrame = JSON.parse(h1Sent.pop()!) as { reqId: string }
    room.onHostMessage(
      JSON.stringify({
        type: 'http_res',
        reqId: badReqFrame.reqId,
        status: 999,
        headers: {},
        bodyB64: ''
      })
    )
    const badRes = await badStatusPromise
    expect(badRes.status).toBe(502)
    expect(((await badRes.json()) as { code: string }).code).toBe('RELAY_BAD_RESPONSE')

    // 2. attachHost(H2) detaches H1 clients (1012) and pending HTTP (502 HOST_OFFLINE) BEFORE installing H2
    const c1Closed: Array<{ code?: number; reason?: string }> = []
    const c1: RelaySocketLike = {
      send: () => {},
      close: (code, reason) => c1Closed.push({ code, reason })
    }
    const ch1 = room.attachClient(c1, '/ws')
    expect(ch1).toBeTruthy()
    const inFlightHttp = room.forwardHttp(new Request('http://localhost/slow'), '/slow')

    const h2: RelaySocketLike = {
      send: () => {
        throw new Error('broken pipe')
      },
      close: (code, reason) => h2Closed.push({ code, reason })
    }
    const h2Closed: Array<{ code?: number; reason?: string }> = []
    room.attachHost(h2)

    expect(c1Closed).toEqual([{ code: 1012, reason: 'host relay disconnected' }])
    expect(h1Closed).toEqual([{ code: 4000, reason: 'superseded' }])
    const settledFromH1 = await inFlightHttp
    expect(settledFromH1.status).toBe(502)
    expect(((await settledFromH1.json()) as { code: string }).code).toBe('HOST_OFFLINE')
    expect(room.isHostConnected()).toBe(true)

    // 3. sendToHost exception on H2 triggers detachHost(H2), closes H2 with 1011, and attachClient returns null
    const c2: RelaySocketLike = { send: () => {}, close: () => {} }
    const ch2 = room.attachClient(c2, '/ws')
    expect(ch2).toBeNull()
    expect(room.isHostConnected()).toBe(false)
    expect(h2Closed).toEqual([{ code: 1011, reason: 'host send failed' }])
  })

  test('completes end-to-end OAuth browser poll flow with confirmation, Unicode redirect_uri, and CSRF/replay protections', async () => {
    let oauthTokenExchanges = 0
    const mockFetch = (async (input: RequestInfo | URL) => {
      const u = String(input)
      if (u === 'https://github.com/login/oauth/access_token') {
        oauthTokenExchanges++
        return Response.json({ access_token: 'gho_real_oauth_tok_123' })
      }
      if (u === 'https://api.github.com/user') {
        return Response.json({
          id: 777,
          login: 'octodev',
          avatar_url: 'https://avatars.example/o.png'
        })
      }
      return new Response('unexpected url', { status: 500 })
    }) as unknown as typeof fetch

    const s = await boot(
      undefined,
      {
        githubClientId: 'Iv1.test_client',
        githubClientSecret: 'gh_secret_test',
        enableDevAuth: false
      },
      mockFetch
    )

    // 1. Caller-chosen ?browser_poll=... is rejected with 400 INVALID_BROWSER_POLL
    const legacyPollStart = await fetch(
      `${s.url}/v1/auth/github/start?browser_poll=custom_poll_id_123456`
    )
    expect(legacyPollStart.status).toBe(400)
    expect(((await legacyPollStart.json()) as { code: string }).code).toBe('INVALID_BROWSER_POLL')

    // 2. Unicode redirect_uri works without btoa failure and redirects back with session hash after cookie-verified callback
    const unicodeRedirect = 'http://localhost:5173/проекты/troupe-日本語'
    const webStartRes = await fetch(
      `${s.url}/v1/auth/github/start?redirect_uri=${encodeURIComponent(unicodeRedirect)}`,
      { redirect: 'manual' }
    )
    expect(webStartRes.status).toBe(302)
    const webCookies = extractSetCookies(webStartRes.headers)
    expect(webCookies.__troupe_oauth_nonce).toBeTruthy()
    const ghRedirectUrl = new URL(webStartRes.headers.get('Location')!)
    const webState = ghRedirectUrl.searchParams.get('state')!
    expect(webState).toBeTruthy()

    // Callback with wrong cookie nonce is rejected BEFORE exchanging code!
    const mismatchedCb = await fetch(
      `${s.url}/v1/auth/github/callback?code=gh_code_1&state=${encodeURIComponent(webState)}`,
      {
        headers: { Cookie: '__troupe_oauth_nonce=wrong_nonce' },
        redirect: 'manual'
      }
    )
    expect(mismatchedCb.status).toBe(400)
    expect(((await mismatchedCb.json()) as { code: string }).code).toBe('OAUTH_STATE_INVALID')
    expect(oauthTokenExchanges).toBe(0)

    // Reusing consumed state fails even with original cookie
    const reusedStateCb = await fetch(
      `${s.url}/v1/auth/github/callback?code=gh_code_1&state=${encodeURIComponent(webState)}`,
      {
        headers: { Cookie: `__troupe_oauth_nonce=${webCookies.__troupe_oauth_nonce}` },
        redirect: 'manual'
      }
    )
    expect(reusedStateCb.status).toBe(400)
    expect(oauthTokenExchanges).toBe(0)

    // Fresh start + matching cookie succeeds and redirects to Unicode redirect_uri
    const webStart2 = await fetch(
      `${s.url}/v1/auth/github/start?redirect_uri=${encodeURIComponent(unicodeRedirect)}`,
      { redirect: 'manual' }
    )
    const webCookies2 = extractSetCookies(webStart2.headers)
    const webState2 = new URL(webStart2.headers.get('Location')!).searchParams.get('state')!
    const webCb2 = await fetch(
      `${s.url}/v1/auth/github/callback?code=gh_code_ok&state=${encodeURIComponent(webState2)}`,
      {
        headers: { Cookie: `__troupe_oauth_nonce=${webCookies2.__troupe_oauth_nonce}` },
        redirect: 'manual'
      }
    )
    expect(webCb2.status).toBe(302)
    expect(decodeURI(webCb2.headers.get('Location')!)).toContain(
      '/проекты/troupe-日本語#connect_session=tcs_'
    )
    expect(oauthTokenExchanges).toBe(1)

    // 3. Full POST /v1/auth/poll -> start?poll_ticket -> callback -> poll-confirm -> GET /v1/auth/poll/:id
    const pollInitRes = await fetch(`${s.url}/v1/auth/poll`, { method: 'POST' })
    expect(pollInitRes.status).toBe(200)
    const pollInit = (await pollInitRes.json()) as {
      pollId: string
      pollSecret: string
      startTicket: string
      expiresAtMs: number
    }

    // Poll without X-Troupe-Poll-Secret -> 401 POLL_SECRET_INVALID
    const noSecretPoll = await fetch(`${s.url}/v1/auth/poll/${pollInit.pollId}`)
    expect(noSecretPoll.status).toBe(401)
    expect(((await noSecretPoll.json()) as { code: string }).code).toBe('POLL_SECRET_INVALID')

    // Poll with wrong X-Troupe-Poll-Secret -> 401 POLL_SECRET_INVALID
    const badSecretPoll = await fetch(`${s.url}/v1/auth/poll/${pollInit.pollId}`, {
      headers: { 'X-Troupe-Poll-Secret': 'wrong_secret' }
    })
    expect(badSecretPoll.status).toBe(401)

    // Poll with valid secret while pending -> 200 { status: 'pending' }
    const pendingPoll = await fetch(`${s.url}/v1/auth/poll/${pollInit.pollId}`, {
      headers: { 'X-Troupe-Poll-Secret': pollInit.pollSecret }
    })
    expect(pendingPoll.status).toBe(200)
    expect(await pendingPoll.json()).toEqual({ status: 'pending' })

    // Consume startTicket once; second use of same poll_ticket MUST fail with 400 INVALID_BROWSER_POLL
    const pollStart = await fetch(
      `${s.url}/v1/auth/github/start?poll_ticket=${encodeURIComponent(pollInit.startTicket)}`,
      { redirect: 'manual' }
    )
    expect(pollStart.status).toBe(302)
    const replayTicket = await fetch(
      `${s.url}/v1/auth/github/start?poll_ticket=${encodeURIComponent(pollInit.startTicket)}`,
      { redirect: 'manual' }
    )
    expect(replayTicket.status).toBe(400)

    const pollOAuthCookies = extractSetCookies(pollStart.headers)
    const pollState = new URL(pollStart.headers.get('Location')!).searchParams.get('state')!

    const confirmPageRes = await fetch(
      `${s.url}/v1/auth/github/callback?code=gh_code_poll&state=${encodeURIComponent(pollState)}`,
      {
        headers: { Cookie: `__troupe_oauth_nonce=${pollOAuthCookies.__troupe_oauth_nonce}` }
      }
    )
    expect(confirmPageRes.status).toBe(200)
    const confirmHtml = await confirmPageRes.text()
    expect(confirmHtml).toContain('@octodev')
    expect(confirmHtml).toContain('action="/v1/auth/github/poll-confirm"')
    const confirmTokenMatch = confirmHtml.match(/name="confirm_token"\s+value="([^"]+)"/)
    expect(confirmTokenMatch?.[1]).toBeTruthy()
    const confirmToken = confirmTokenMatch![1]!
    const confirmCookies = extractSetCookies(confirmPageRes.headers)
    expect(confirmCookies.__troupe_poll_confirm).toBeTruthy()

    // Before user submits confirmation form, polling still returns { status: 'pending' }!
    const awaitingPoll = await fetch(`${s.url}/v1/auth/poll/${pollInit.pollId}`, {
      headers: { 'X-Troupe-Poll-Secret': pollInit.pollSecret }
    })
    expect(await awaitingPoll.json()).toEqual({ status: 'pending' })

    // User clicks Authorize on confirmation form
    const approveConfirmRes = await fetch(`${s.url}/v1/auth/github/poll-confirm`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/x-www-form-urlencoded',
        Cookie: `__troupe_poll_confirm=${confirmCookies.__troupe_poll_confirm}`
      },
      body: new URLSearchParams({
        poll_id: pollInit.pollId,
        confirm_token: confirmToken,
        decision: 'approve'
      }).toString()
    })
    expect(approveConfirmRes.status).toBe(200)
    expect(await approveConfirmRes.text()).toContain('Signed in to Troupe Connect')

    // Client now claims session once with X-Troupe-Poll-Secret
    const claimedRes = await fetch(`${s.url}/v1/auth/poll/${pollInit.pollId}`, {
      headers: { 'X-Troupe-Poll-Secret': pollInit.pollSecret }
    })
    expect(claimedRes.status).toBe(200)
    const claimedJson = (await claimedRes.json()) as {
      status: string
      sessionToken: string
      user: { githubLogin: string }
    }
    expect(claimedJson.status).toBe('authenticated')
    expect(claimedJson.sessionToken.startsWith('tcs_')).toBe(true)
    expect(claimedJson.user.githubLogin).toBe('octodev')

    // Second claim after consumption returns 410 POLL_EXPIRED
    const secondClaim = await fetch(`${s.url}/v1/auth/poll/${pollInit.pollId}`, {
      headers: { 'X-Troupe-Poll-Secret': pollInit.pollSecret }
    })
    expect(secondClaim.status).toBe(410)
    expect(((await secondClaim.json()) as { code: string }).code).toBe('POLL_EXPIRED')

    // If a completed poll points to an invalidated/deleted session, return 410 POLL_SESSION_UNUSABLE (never pending!)
    const brokenInit = (await (
      await fetch(`${s.url}/v1/auth/poll`, { method: 'POST' })
    ).json()) as { pollId: string; pollSecret: string; startTicket: string }
    const brokenStart = await fetch(
      `${s.url}/v1/auth/github/start?poll_ticket=${encodeURIComponent(brokenInit.startTicket)}`,
      { redirect: 'manual' }
    )
    const brokenCookies = extractSetCookies(brokenStart.headers)
    const brokenState = new URL(brokenStart.headers.get('Location')!).searchParams.get('state')!
    const brokenCb = await fetch(
      `${s.url}/v1/auth/github/callback?code=gh_code_broken&state=${encodeURIComponent(brokenState)}`,
      { headers: { Cookie: `__troupe_oauth_nonce=${brokenCookies.__troupe_oauth_nonce}` } }
    )
    const brokenHtml = await brokenCb.text()
    const brokenConfirmToken = brokenHtml.match(/name="confirm_token"\s+value="([^"]+)"/)![1]!
    const brokenConfirmCookies = extractSetCookies(brokenCb.headers)
    await fetch(`${s.url}/v1/auth/github/poll-confirm`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/x-www-form-urlencoded',
        Cookie: `__troupe_poll_confirm=${brokenConfirmCookies.__troupe_poll_confirm}`
      },
      body: new URLSearchParams({
        poll_id: brokenInit.pollId,
        confirm_token: brokenConfirmToken,
        decision: 'approve'
      }).toString()
    })
    // Wipe sessions table to make the poll's stored session unusable
    ;(s.runtime.store as SqliteConnectStore).db.exec('DELETE FROM sessions')
    const unusableClaim = await fetch(`${s.url}/v1/auth/poll/${brokenInit.pollId}`, {
      headers: { 'X-Troupe-Poll-Secret': brokenInit.pollSecret }
    })
    expect(unusableClaim.status).toBe(410)
    expect(((await unusableClaim.json()) as { code: string }).code).toBe('POLL_SESSION_UNUSABLE')
  })

  test('mints repo-scoped read-only GitHub App installation tokens (PKCS#8 and PKCS#1), paginates /user/repos, and enforces exact owner/repo dev catalog', async () => {
    const rsa = await generateTestRsaKeys()

    // Verify signGithubAppJwt works with BOTH PKCS#8 and PKCS#1 RSA PEM keys and produces a valid RS256 signature
    for (const pem of [rsa.pkcs8Pem, rsa.pkcs1Pem]) {
      const jwt = await signGithubAppJwt('98765', pem, 1_800_000_000_000)
      const [h, p, sig] = jwt.split('.')
      expect(decodeJsonB64Url<{ alg: string }>(h!).alg).toBe('RS256')
      expect(decodeJsonB64Url<{ iss: string }>(p!).iss).toBe('98765')
      const sigOk = await crypto.subtle.verify(
        'RSASSA-PKCS1-v1_5',
        rsa.publicKey,
        fromBase64Url(sig!),
        new TextEncoder().encode(`${h}.${p}`)
      )
      expect(sigOk).toBe(true)
    }

    const realUser: ConnectUser = {
      githubUserId: 42,
      githubLogin: 'gnoviawan',
      avatarUrl: null,
      githubAccessToken: 'gho_sensitive_broad_user_oauth_token',
      githubInstallationId: null,
      createdAtMs: 0,
      updatedAtMs: 0
    }
    const baseCfg: ConnectConfig = {
      connectPublicUrl: 'https://connect.usetroupe.dev',
      appPublicUrl: 'https://app.usetroupe.dev',
      defaultMaxHosts: 3,
      proMaxHosts: 15,
      teamMaxHosts: 50
    }

    // 1. Missing GitHub App credentials NEVER falls back to returning user.githubAccessToken!
    await expect(
      mintEphemeralRepoCloneToken(
        realUser,
        'gnoviawan/troupe',
        baseCfg,
        1_800_000_000_000,
        (async () =>
          Response.json({ id: 1, full_name: 'gnoviawan/troupe' })) as unknown as typeof fetch
      )
    ).rejects.toThrow(/GitHub App installation token minting is not configured/)

    // 2. Configured GitHub App mints single-repo contents:read installation token
    let capturedInstallTokenBody: unknown = null
    let capturedInstallJwt = ''
    const minted = await mintEphemeralRepoCloneToken(
      realUser,
      'gnoviawan/troupe',
      {
        ...baseCfg,
        githubAppId: '98765',
        githubAppPrivateKeyPem: rsa.pkcs1Pem
      },
      1_800_000_000_000,
      (async (input: RequestInfo | URL, init?: RequestInit) => {
        const u = String(input)
        if (u === 'https://api.github.com/repos/gnoviawan/troupe') {
          expect(new Headers(init?.headers).get('Authorization')).toBe(
            `Bearer ${realUser.githubAccessToken}`
          )
          return Response.json({ id: 1, full_name: 'gnoviawan/troupe', size: 120 })
        }
        if (u === 'https://api.github.com/repos/gnoviawan/troupe/contents') {
          expect(new Headers(init?.headers).get('Authorization')).toBe(
            `Bearer ${realUser.githubAccessToken}`
          )
          return Response.json([{ name: 'README.md', type: 'file' }])
        }
        if (u === 'https://api.github.com/repos/gnoviawan/troupe/installation') {
          capturedInstallJwt = new Headers(init?.headers).get('Authorization') ?? ''
          return Response.json({ id: 554433 })
        }
        if (u === 'https://api.github.com/app/installations/554433/access_tokens') {
          capturedInstallTokenBody = JSON.parse(String(init?.body))
          return Response.json({
            token: 'ghs_scoped_readonly_install_token',
            expires_at: '2027-01-15T12:00:00Z'
          })
        }
        return new Response('not found', { status: 404 })
      }) as unknown as typeof fetch
    )
    expect(capturedInstallJwt.startsWith('Bearer ey')).toBe(true)
    expect(capturedInstallTokenBody).toEqual({
      repositories: ['troupe'],
      permissions: { contents: 'read' }
    })
    expect(minted.token).toBe('ghs_scoped_readonly_install_token')
    expect(minted.token).not.toBe(realUser.githubAccessToken)
    expect(minted.expiresAtMs).toBe(Date.parse('2027-01-15T12:00:00Z'))

    // 3. listUserGithubRepos follows Link: <...>; rel="next" pagination and deduplicates by fullName
    const repos = await listUserGithubRepos(realUser, baseCfg, (async (
      input: RequestInfo | URL
    ) => {
      const u = String(input)
      if (u.includes('per_page=100') && !u.includes('page=2')) {
        return new Response(
          JSON.stringify([
            {
              full_name: 'gnoviawan/troupe',
              name: 'troupe',
              owner: { login: 'gnoviawan' },
              default_branch: 'dev',
              private: false,
              description: 'Page 1'
            }
          ]),
          {
            status: 200,
            headers: {
              Link: '<https://api.github.com/user/repos?per_page=100&page=2>; rel="next"'
            }
          }
        )
      }
      return Response.json([
        {
          full_name: 'gnoviawan/troupe',
          name: 'troupe',
          owner: { login: 'gnoviawan' },
          default_branch: 'dev',
          private: false,
          description: 'Duplicate on page 2'
        },
        {
          full_name: 'gnoviawan/second-repo',
          name: 'second-repo',
          owner: { login: 'gnoviawan' },
          default_branch: 'main',
          private: true,
          description: null
        }
      ])
    }) as unknown as typeof fetch)
    expect(repos.map((r) => r.fullName)).toEqual(['gnoviawan/troupe', 'gnoviawan/second-repo'])

    // 4. Dev catalog requires exact full owner/repo match and rejects other-owner/same-repo-name with 403 REPO_TOKEN_DENIED
    const s = await boot()
    const auth = await loginDev(s)
    const wrongOwnerRes = await fetch(`${s.url}/v1/github/repo-token`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${auth.sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ repoFullName: 'different-owner/marketing-site' })
    })
    expect(wrongOwnerRes.status).toBe(403)
    expect(((await wrongOwnerRes.json()) as { code: string }).code).toBe('REPO_TOKEN_DENIED')
  })

  test('calls the platform fetch unbound, as Cloudflare Workers require (Illegal invocation)', async () => {
    const strictFetch = function (this: unknown, input: RequestInfo | URL, init?: RequestInit) {
      if (this !== undefined && this !== globalThis) {
        throw new TypeError('Illegal invocation: function called with incorrect `this` reference.')
      }
      const url = String(input)
      const method = init?.method ?? 'GET'
      if (method === 'POST' && url.endsWith('/cfd_tunnel')) {
        return Promise.resolve(Response.json({ success: true, result: { id: 'tun_ok' } }))
      }
      if (method === 'PUT' && url.endsWith('/configurations')) {
        return Promise.resolve(Response.json({ success: true }))
      }
      if (method === 'POST' && url.endsWith('/dns_records')) {
        return Promise.resolve(Response.json({ success: true, result: { id: 'dns_ok' } }))
      }
      if (method === 'GET' && url.endsWith('/token')) {
        return Promise.resolve(Response.json({ success: true, result: 'cf_tunnel_token' }))
      }
      return Promise.resolve(new Response('unexpected', { status: 500 }))
    } as unknown as typeof fetch
    const provider = new CloudflareApiTunnelProvider({
      apiToken: 'cf_test',
      accountId: 'acc_1',
      zoneId: 'zone_1',
      tunnelDomain: 'usetroupe.dev',
      fetchImpl: strictFetch
    })

    const alloc = await provider.provision({
      githubUserId: 7,
      hostId: 'host-strict',
      originPort: 8080
    })

    expect(alloc?.tunnelId).toBe('tun_ok')
    expect(alloc?.hostname.endsWith('.usetroupe.dev')).toBe(true)
  })

  test('validates CloudflareApiTunnelProvider stages with rollback + orphan tracking, deprovision error handling, parseDevReposJson, redactCliArgs, and worker/schema guards', async () => {
    // 1. Stage failure after tunnel creation triggers rollback deprovision; if rollback also fails, onOrphanedTunnel fires
    const calls: Array<{ method: string; url: string }> = []
    const orphans: Array<{ tunnelId: string; dnsRecordId: string | null }> = []
    let failRollbackTunnelDelete = false

    const provider = new CloudflareApiTunnelProvider({
      apiToken: 'cf_test',
      accountId: 'acc_1',
      zoneId: 'zone_1',
      tunnelDomain: 'host.usetroupe.dev',
      onOrphanedTunnel: (o) => orphans.push(o),
      fetchImpl: (async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        const method = init?.method ?? 'GET'
        calls.push({ method, url })
        if (method === 'POST' && url.endsWith('/cfd_tunnel')) {
          return Response.json({ success: true, result: { id: 'tun_abc' } })
        }
        if (method === 'PUT' && url.endsWith('/configurations')) {
          return Response.json({ success: true })
        }
        if (method === 'POST' && url.endsWith('/dns_records')) {
          return Response.json({ success: true, result: { id: 'dns_xyz' } })
        }
        if (method === 'GET' && url.endsWith('/token')) {
          return Response.json({ success: false, result: '' }, { status: 500 })
        }
        if (method === 'DELETE' && url.includes('/dns_records/')) {
          return Response.json({ success: true })
        }
        if (method === 'DELETE' && url.includes('/cfd_tunnel/tun_abc')) {
          if (failRollbackTunnelDelete) {
            return Response.json(
              { success: false, errors: [{ code: 1000, message: 'boom' }] },
              { status: 500 }
            )
          }
          return Response.json({ success: true })
        }
        return new Response('unexpected', { status: 500 })
      }) as unknown as typeof fetch
    })

    // Token fetch fails -> rollback deletes DNS and Tunnel cleanly without orphan
    await expect(provider.provision({ githubUserId: 1, hostId: 'h1' })).rejects.toThrow(
      /token fetch failed/
    )
    expect(calls.some((c) => c.method === 'DELETE' && c.url.includes('/dns_records/dns_xyz'))).toBe(
      true
    )
    expect(calls.some((c) => c.method === 'DELETE' && c.url.includes('/cfd_tunnel/tun_abc'))).toBe(
      true
    )
    expect(orphans).toHaveLength(0)

    // When rollback DNS delete succeeds but rollback tunnel delete fails -> orphan recorded with dnsRecordId: null
    failRollbackTunnelDelete = true
    await expect(provider.provision({ githubUserId: 1, hostId: 'h1' })).rejects.toThrow(
      /token fetch failed/
    )
    expect(orphans).toEqual([{ tunnelId: 'tun_abc', dnsRecordId: null }])

    // Direct deprovision: 404 / error code 81044 treated as already deleted; partial DNS delete + tunnel failure sets dnsDeleted=true
    await expect(
      provider.deprovision({ tunnelId: 'tun_abc', dnsRecordId: 'dns_xyz' })
    ).rejects.toMatchObject({ dnsDeleted: true } satisfies Partial<TunnelDeprovisionError>)

    const idempotent404Provider = new CloudflareApiTunnelProvider({
      apiToken: 'cf_test',
      accountId: 'acc_1',
      zoneId: 'zone_1',
      tunnelDomain: 'host.usetroupe.dev',
      fetchImpl: (async () =>
        Response.json(
          { success: false, errors: [{ code: 81044, message: 'Record does not exist' }] },
          { status: 404 }
        )) as unknown as typeof fetch
    })
    await idempotent404Provider.deprovision({ tunnelId: 'tun_gone', dnsRecordId: 'dns_gone' })

    // 2. parseDevReposJson strict validation + redactCliArgs
    expect(() => parseDevReposJson('{bad')).toThrow(/malformed JSON/)
    expect(() => parseDevReposJson('{}')).toThrow(/expected a JSON array/)
    expect(() =>
      parseDevReposJson(
        JSON.stringify([{ fullName: 'noslash', defaultBranch: 'main', isPrivate: false }])
      )
    ).toThrow(/owner\/repo/)
    expect(() =>
      parseDevReposJson(
        JSON.stringify([{ fullName: 'org/repo', defaultBranch: '', isPrivate: false }])
      )
    ).toThrow(/defaultBranch/)
    expect(() =>
      parseDevReposJson(
        JSON.stringify([{ fullName: 'org/repo', defaultBranch: 'main', isPrivate: 'yes' }])
      )
    ).toThrow(/isPrivate/)
    expect(
      parseDevReposJson(
        JSON.stringify([{ fullName: 'org/repo', defaultBranch: 'main', isPrivate: true }])
      )
    ).toEqual([{ fullName: 'org/repo', defaultBranch: 'main', isPrivate: true }])

    expect(
      redactCliArgs([
        'link',
        '--token',
        'tcs_super_secret_123',
        '--token=tcs_inline_456',
        '--name',
        'Mac'
      ])
    ).toBe('link --token [REDACTED] --token=[REDACTED] --name Mac')

    // 3. Legacy SQLite schema migration via PRAGMA table_info (legacy 3-col oauth_browser_polls & missing failed_attempts)
    mkdirSync(TEST_SCRATCH_BASE, { recursive: true, mode: 0o700 })
    const migDir = mkdtempSync(join(TEST_SCRATCH_BASE, 'mig-'))
    scratchDirs.push(migDir)
    const migDbPath = join(migDir, 'legacy.sqlite')
    const rawDb = new Database(migDbPath)
    rawDb.exec(`
      CREATE TABLE oauth_browser_polls (
        poll_id TEXT PRIMARY KEY,
        session_id TEXT NOT NULL,
        expires_at_ms INTEGER NOT NULL
      );
      CREATE TABLE host_link_requests (
        request_id TEXT PRIMARY KEY,
        code TEXT NOT NULL,
        target_github_login TEXT NOT NULL,
        host_id TEXT NOT NULL,
        display_name TEXT NOT NULL,
        public_spki TEXT NOT NULL,
        status TEXT NOT NULL,
        approved_github_user_id INTEGER,
        host_link_token TEXT,
        expires_at_ms INTEGER NOT NULL,
        created_at_ms INTEGER NOT NULL
      );
    `)
    rawDb.close()
    const migratedStore = new SqliteConnectStore(migDbPath)
    const pollCols = migratedStore.db
      .query('PRAGMA table_info(oauth_browser_polls)')
      .all() as Array<{ name: string }>
    const reqCols = migratedStore.db.query('PRAGMA table_info(host_link_requests)').all() as Array<{
      name: string
    }>
    expect(pollCols.some((c) => c.name === 'claim_secret_hash')).toBe(true)
    expect(reqCols.some((c) => c.name === 'failed_attempts')).toBe(true)
    migratedStore.close()

    // 4. Worker edge blocks external /__internal/*, ControlPlaneRoom host-key lookup is read-only until signature verified, and RelayHostRoom echoes close frames
    const internalProbe = await workerEntry.fetch(
      new Request('https://connect.usetroupe.dev/__internal/host-key/vps-headless'),
      {} as never
    )
    expect(internalProbe.status).toBe(404)

    const doSqlite = new Database(':memory:')
    const hostKeys = await generateP256KeyPair()
    const cpRoom = new ControlPlaneRoom(
      {
        id: { toString: () => 'global' },
        storage: {
          sql: {
            exec: (q: string, ...bindings: unknown[]) => {
              const stmt = doSqlite.query(q)
              const upper = q.trimStart().toUpperCase()
              if (upper.startsWith('SELECT') || upper.startsWith('PRAGMA')) {
                const rows = stmt.all(...(bindings as never[])) as Record<string, unknown>[]
                return { toArray: () => rows }
              }
              const res = stmt.run(...(bindings as never[]))
              return { rowsWritten: res.changes, toArray: () => [] }
            }
          },
          transactionSync: <T>(fn: () => T) =>
            doSqlite.inTransaction
              ? doSqlite.transaction(fn)()
              : doSqlite.transaction(fn).immediate()
        }
      },
      {
        TOKEN_ENCRYPTION_SECRET: 'worker_secret_key_material',
        CONTROL_PLANE: { idFromName: (n) => n, get: () => ({ fetch: async () => new Response() }) },
        RELAY_ROOMS: { idFromName: (n) => n, get: () => ({ fetch: async () => new Response() }) }
      } satisfies WorkerEnv
    )

    // Seed host in ControlPlaneRoom with lastSeenAtMs = 1000
    doSqlite
      .query(
        `INSERT INTO hosts (host_id, github_user_id, display_name, public_spki, host_link_token_hash, e2ee_only, routes_json, repos_json, last_seen_at_ms, created_at_ms)
         VALUES ('w-host', 1, 'Worker Host', ?, 'hash', 0, '[]', '[]', 1000, 1000)`
      )
      .run(hostKeys.publicSpki)

    const keyLookupRes = await cpRoom.fetch(
      new Request('https://cp.internal/__internal/host-key/w-host')
    )
    expect(keyLookupRes.status).toBe(200)
    // Read-only lookup MUST NOT mutate last_seen_at_ms!
    const rowAfterLookup = doSqlite
      .query('SELECT last_seen_at_ms FROM hosts WHERE host_id = ?')
      .get('w-host') as { last_seen_at_ms: number }
    expect(rowAfterLookup.last_seen_at_ms).toBe(1000)

    await cpRoom.fetch(
      new Request('https://cp.internal/__internal/host-touch/w-host', { method: 'POST' })
    )
    const rowAfterTouch = doSqlite
      .query('SELECT last_seen_at_ms FROM hosts WHERE host_id = ?')
      .get('w-host') as { last_seen_at_ms: number }
    expect(rowAfterTouch.last_seen_at_ms).toBeGreaterThan(1000)
    doSqlite.close()

    // RelayHostRoom echoes normalized WebSocket close frames
    const closeCalls: Array<{ code?: number; reason?: string }> = []
    const listeners = new Map<string, Array<(ev: unknown) => void>>()
    const fakeServerWs = {
      accept: () => {},
      send: () => {},
      close: (code?: number, reason?: string) => closeCalls.push({ code, reason }),
      addEventListener: (type: string, cb: (ev: unknown) => void) => {
        const arr = listeners.get(type) ?? []
        arr.push(cb)
        listeners.set(type, arr)
      }
    }
    const prevWsPair = (globalThis as Record<string, unknown>).WebSocketPair
    ;(globalThis as Record<string, unknown>).WebSocketPair = class {
      0 = {}
      1 = fakeServerWs
    }
    try {
      const relayDo = new RelayHostRoom({
        id: { toString: () => 'w-host' },
        storage: {
          sql: { exec: () => ({ toArray: () => [] }) },
          transactionSync: (fn) => fn()
        }
      })
      // Bun's Response rejects status 101 outside real upgrade, so catch Response(101) after listeners attach
      await relayDo
        .fetch(
          new Request('https://connect.usetroupe.dev/v1/relay/w-host/host', {
            headers: { Upgrade: 'websocket' }
          })
        )
        .catch(() => null)
      for (const cb of listeners.get('close') ?? []) {
        cb({ code: 1006, reason: 'abnormal' })
      }
      expect(closeCalls).toContainEqual({ code: 1000, reason: 'abnormal' })
    } finally {
      ;(globalThis as Record<string, unknown>).WebSocketPair = prevWsPair
    }
  })

  test('dev-server allows ephemeral at-rest encryption key only when dbPath is :memory:', async () => {
    expect(resolveDevDbPath(undefined)).toBe(':memory:')
    expect(resolveDevDbPath('   ')).toBe(':memory:')
    expect(resolveDevDbPath(' ./connect.sqlite ')).toBe('./connect.sqlite')

    expect(shouldAllowEphemeralEncryptionKey(':memory:', undefined)).toBe(true)
    expect(shouldAllowEphemeralEncryptionKey(':memory:', '   ')).toBe(true)
    expect(shouldAllowEphemeralEncryptionKey(':memory:', 'explicit-secret')).toBe(false)
    expect(shouldAllowEphemeralEncryptionKey('./connect.sqlite', undefined)).toBe(false)
    expect(shouldAllowEphemeralEncryptionKey('./connect.sqlite', '   ')).toBe(false)
    expect(shouldAllowEphemeralEncryptionKey('./connect.sqlite', 'explicit-secret')).toBe(false)

    const store = new SqliteConnectStore(':memory:')
    try {
      await expect(
        createConnectRuntime({
          store,
          tunnels: new RelayOnlyTunnelProvider(),
          relayHub: new RelayRoomHub(),
          config: {
            connectPublicUrl: 'http://127.0.0.1:8787',
            appPublicUrl: 'http://127.0.0.1:5173',
            defaultMaxHosts: 3,
            proMaxHosts: 15,
            teamMaxHosts: 50,
            allowEphemeralEncryptionKey: shouldAllowEphemeralEncryptionKey(
              './connect.sqlite',
              undefined
            )
          }
        })
      ).rejects.toThrow(/TOKEN_ENCRYPTION_SECRET/)
    } finally {
      store.close()
    }
  })

  test('cleans up provisioned tunnels and rolls back relink hostLinkToken when saveManagedTunnel throws or returns false (Finding 1)', async () => {
    const fakeTunnels = new FakeTunnelProvider()
    const s = await boot(fakeTunnels)
    const auth = await loginDev(s)

    const origSave = s.runtime.store.saveManagedTunnel.bind(s.runtime.store)

    // 1. New-link: saveManagedTunnel throws -> deprovisions newly created tunnel, removes new host row, returns 502
    s.runtime.store.saveManagedTunnel = () => {
      throw new Error('disk I/O failure')
    }
    const newThrow = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'f1-new-throw',
      'New Throw'
    )
    expect(newThrow.res.status).toBe(502)
    expect(s.runtime.store.getHost('f1-new-throw')).toBeNull()
    expect(fakeTunnels.deprovisioned).toContain('tun_f1-new-throw_1')

    // 2. New-link: saveManagedTunnel returns false & deprovision also throws -> enqueues orphan tunnel and removes new host row
    s.runtime.store.saveManagedTunnel = () => false
    fakeTunnels.onDeprovision = () => {
      throw new Error('deprovision outage')
    }
    const newFalse = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'f1-new-false',
      'New False'
    )
    expect(newFalse.res.status).toBe(502)
    expect(s.runtime.store.getHost('f1-new-false')).toBeNull()
    expect(s.runtime.store.listOrphanTunnels()).toContainEqual({
      tunnelId: 'tun_f1-new-false_2',
      dnsRecordId: 'dns_f1-new-false_2'
    })
    fakeTunnels.onDeprovision = undefined
    s.runtime.store.saveManagedTunnel = origSave

    // 3. Relink (e2eeOnly: true -> false): saveManagedTunnel returns false -> cleans up allocation AND preserves prior hostLinkToken + e2eeOnly: true!
    const linkedE2ee = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'f1-relink',
      'Relink Box',
      { e2eeOnly: true }
    )
    expect(linkedE2ee.res.status).toBe(200)
    const { hostLinkToken: priorToken } = (await linkedE2ee.res.json()) as {
      hostLinkToken: string
    }

    s.runtime.store.saveManagedTunnel = () => false
    const relinkFalse = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'f1-relink',
      'Relink Box Cloud',
      { keys: linkedE2ee.hostKeys, e2eeOnly: false }
    )
    expect(relinkFalse.res.status).toBe(502)
    expect(fakeTunnels.deprovisioned).toContain('tun_f1-relink_3')
    expect(s.runtime.store.getHost('f1-relink')?.e2eeOnly).toBe(true)
    expect(s.runtime.store.getHost('f1-relink')?.displayName).toBe('Relink Box')

    // Prior hostLinkToken MUST still authenticate heartbeat!
    s.runtime.store.saveManagedTunnel = origSave
    const hbWithPrior = await fetch(`${s.url}/v1/hosts/heartbeat`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${priorToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ hostId: 'f1-relink' })
    })
    expect(hbWithPrior.status).toBe(200)

    // 4. Heartbeat (switching e2eeOnly: false): saveManagedTunnel throws -> cleans up allocation and returns 502
    s.runtime.store.saveManagedTunnel = () => {
      throw new Error('hb save failed')
    }
    const hbFailSave = await fetch(`${s.url}/v1/hosts/heartbeat`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${priorToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ hostId: 'f1-relink', e2eeOnly: false })
    })
    expect(hbFailSave.status).toBe(502)
    expect(fakeTunnels.deprovisioned).toContain('tun_f1-relink_4')
    s.runtime.store.saveManagedTunnel = origSave
  })

  test('serializes concurrent /v1/host-requests behind hostLocks during approval tunnel teardown (Finding 2)', async () => {
    const fakeTunnels = new FakeTunnelProvider()
    const s = await boot(fakeTunnels)
    const auth = await loginDev(s)

    const initial = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'f2-host',
      'Initial Cloud Host',
      { e2eeOnly: false }
    )
    expect(initial.res.status).toBe(200)

    const req1 = (await (
      await fetch(`${s.url}/v1/host-requests`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          targetGithubLogin: 'gnoviawan',
          hostId: 'f2-host',
          displayName: 'Headless E2EE Relink',
          publicSpki: initial.hostKeys.publicSpki
        })
      })
    ).json()) as { requestId: string; code: string }

    let notifyEnteredDeprovision!: () => void
    const enteredDeprovision = new Promise<void>((r) => {
      notifyEnteredDeprovision = r
    })
    let releaseDeprovision!: () => void
    const deprovisionGate = new Promise<void>((r) => {
      releaseDeprovision = r
    })
    fakeTunnels.onDeprovision = async () => {
      notifyEnteredDeprovision()
      await deprovisionGate
    }

    const approvePromise = fetch(`${s.url}/v1/host-requests/${req1.requestId}/approve`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${auth.sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ code: req1.code, e2eeOnly: true })
    })

    await enteredDeprovision

    // Concurrent POST /v1/host-requests for same hostId MUST wait on hostLocks and not clobber req1 mid-approval!
    let create2Resolved = false
    const create2Promise = fetch(`${s.url}/v1/host-requests`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        targetGithubLogin: 'gnoviawan',
        hostId: 'f2-host',
        displayName: 'Concurrent Request 2',
        publicSpki: initial.hostKeys.publicSpki
      })
    }).then((res) => {
      create2Resolved = true
      return res
    })

    await new Promise((r) => setTimeout(r, 25))
    expect(create2Resolved).toBe(false)

    releaseDeprovision()
    const [approveRes, create2Res] = await Promise.all([approvePromise, create2Promise])
    expect(approveRes.status).toBe(200)
    expect(create2Res.status).toBe(200)
    expect(s.runtime.store.getHostRequest(req1.requestId)?.status).toBe('approved')
    expect(s.runtime.store.getHost('f2-host')?.e2eeOnly).toBe(true)
    expect(s.runtime.store.getHost('f2-host')?.managedTunnelId).toBeNull()
  })

  test('validates configured and stored issuer P-256 keypairs as a matched pair at startup (Finding 3)', async () => {
    const pairA = await generateP256KeyPair()
    const pairB = await generateP256KeyPair()
    const baseCfg: ConnectConfig = {
      connectPublicUrl: 'https://connect.usetroupe.dev',
      appPublicUrl: 'https://app.usetroupe.dev',
      defaultMaxHosts: 3,
      proMaxHosts: 15,
      teamMaxHosts: 50,
      tokenEncryptionSecret: 'test-secret'
    }

    const makeStore = () => new SqliteConnectStore(':memory:')

    // 1. Half-configured issuer keys (only private or only public) MUST throw
    const s1 = makeStore()
    try {
      await expect(
        createConnectRuntime({
          store: s1,
          tunnels: new RelayOnlyTunnelProvider(),
          relayHub: new RelayRoomHub(),
          config: { ...baseCfg, issuerPrivateKeyPkcs8: pairA.privatePkcs8 }
        })
      ).rejects.toThrow(/must both be configured together/)

      await expect(
        createConnectRuntime({
          store: s1,
          tunnels: new RelayOnlyTunnelProvider(),
          relayHub: new RelayRoomHub(),
          config: { ...baseCfg, issuerPublicKeySpki: pairA.publicSpki }
        })
      ).rejects.toThrow(/must both be configured together/)
    } finally {
      s1.close()
    }

    // 2. Mismatched configured P-256 keypair MUST throw
    const s2 = makeStore()
    try {
      await expect(
        createConnectRuntime({
          store: s2,
          tunnels: new RelayOnlyTunnelProvider(),
          relayHub: new RelayRoomHub(),
          config: {
            ...baseCfg,
            issuerPrivateKeyPkcs8: pairA.privatePkcs8,
            issuerPublicKeySpki: pairB.publicSpki
          }
        })
      ).rejects.toThrow(/matching P-256 keypair/)
    } finally {
      s2.close()
    }

    // 3. Matching configured P-256 keypair succeeds
    const s3 = makeStore()
    try {
      const rt = await createConnectRuntime({
        store: s3,
        tunnels: new RelayOnlyTunnelProvider(),
        relayHub: new RelayRoomHub(),
        config: {
          ...baseCfg,
          issuerPrivateKeyPkcs8: pairA.privatePkcs8,
          issuerPublicKeySpki: pairA.publicSpki
        }
      })
      expect(rt.issuerPrivatePkcs8).toBe(pairA.privatePkcs8)
      expect(rt.issuerPublicSpki).toBe(pairA.publicSpki)
    } finally {
      s3.close()
    }

    // 4. Mismatched kv_meta keys when config keys are omitted triggers fresh matched regeneration
    const s4 = makeStore()
    try {
      s4.setMeta('issuer_private_pkcs8', pairA.privatePkcs8)
      s4.setMeta('issuer_public_spki', pairB.publicSpki)
      const rt = await createConnectRuntime({
        store: s4,
        tunnels: new RelayOnlyTunnelProvider(),
        relayHub: new RelayRoomHub(),
        config: baseCfg
      })
      expect(rt.issuerPublicSpki).not.toBe(pairB.publicSpki)
      expect(s4.getMeta('issuer_private_pkcs8')).toBe(rt.issuerPrivatePkcs8)
      expect(s4.getMeta('issuer_public_spki')).toBe(rt.issuerPublicSpki)
    } finally {
      s4.close()
    }
  })

  test('enforces authentication, ownership, and !e2eeOnly on relayed /health while keeping top-level Connect /health public (Finding 4)', async () => {
    const s = await boot()
    const owner = await loginDev(s, 'owner', 501)
    const stranger = await loginDev(s, 'stranger', 502)

    // Top-level Connect /health and /v1/health remain public
    for (const topHealth of ['/health', '/v1/health']) {
      const res = await fetch(`${s.url}${topHealth}`)
      expect(res.status).toBe(200)
      expect(((await res.json()) as { ok: boolean }).ok).toBe(true)
    }

    await linkHost(s, owner.sessionToken, owner.user.githubUserId, 'h-cloud', 'Cloud', {
      e2eeOnly: false
    })
    await linkHost(s, owner.sessionToken, owner.user.githubUserId, 'h-e2ee', 'E2EE', {
      e2eeOnly: true
    })

    // Unauthenticated relayed /health MUST fail with 401
    const unauthRelayHealth = await fetch(`${s.url}/v1/relay/h-cloud/health`)
    expect(unauthRelayHealth.status).toBe(401)
    expect(((await unauthRelayHealth.json()) as { code: string }).code).toBe('UNAUTHORIZED')

    // Wrong-owner relayed /health MUST fail with 403 FORBIDDEN
    const wrongOwnerHealth = await fetch(`${s.url}/v1/relay/h-cloud/health`, {
      headers: { 'X-Troupe-Connect-Authorization': `Bearer ${stranger.sessionToken}` }
    })
    expect(wrongOwnerHealth.status).toBe(403)
    expect(((await wrongOwnerHealth.json()) as { code: string }).code).toBe('FORBIDDEN')

    // E2EE-only host relayed /health MUST fail with 403 E2EE_ONLY even for owner!
    const e2eeHealth = await fetch(`${s.url}/v1/relay/h-e2ee/health`, {
      headers: { 'X-Troupe-Connect-Authorization': `Bearer ${owner.sessionToken}` }
    })
    expect(e2eeHealth.status).toBe(403)
    expect(((await e2eeHealth.json()) as { code: string }).code).toBe('E2EE_ONLY')
  })

  test('verifies repository Contents read permission (including empty-repo 404 allowance) before minting GitHub App clone tokens (Finding 5)', async () => {
    const rsa = await generateTestRsaKeys()
    const realUser: ConnectUser = {
      githubUserId: 88,
      githubLogin: 'octodev',
      avatarUrl: null,
      githubAccessToken: 'ghu_fine_grained_token',
      githubInstallationId: null,
      createdAtMs: 0,
      updatedAtMs: 0
    }
    const cfg: ConnectConfig = {
      connectPublicUrl: 'https://connect.usetroupe.dev',
      appPublicUrl: 'https://app.usetroupe.dev',
      defaultMaxHosts: 3,
      proMaxHosts: 15,
      teamMaxHosts: 50,
      githubAppId: '98765',
      githubAppPrivateKeyPem: rsa.pkcs8Pem
    }

    // 1. Metadata 200 but /contents returns 403 (or non-empty 404) -> rejects with RepoAccessDeniedError (REPO_ACCESS_DENIED)
    for (const deniedStatus of [401, 403, 404]) {
      let installationCalled = false
      await expect(
        mintEphemeralRepoCloneToken(
          realUser,
          'octodev/secret-repo',
          cfg,
          1_800_000_000_000,
          (async (input: RequestInfo | URL) => {
            const u = String(input)
            if (u === 'https://api.github.com/repos/octodev/secret-repo') {
              return Response.json({ id: 9, full_name: 'octodev/secret-repo', size: 42 })
            }
            if (u === 'https://api.github.com/repos/octodev/secret-repo/contents') {
              return Response.json(
                { message: 'Resource not accessible by personal access token' },
                { status: deniedStatus }
              )
            }
            installationCalled = true
            return Response.json({ id: 1 })
          }) as unknown as typeof fetch
        )
      ).rejects.toBeInstanceOf(RepoAccessDeniedError)
      expect(installationCalled).toBe(false)
    }

    // 2. HTTP endpoint surfaces 403 REPO_ACCESS_DENIED when /contents returns 403
    const s = await boot(
      undefined,
      {
        githubAppId: '98765',
        githubAppPrivateKeyPem: rsa.pkcs8Pem
      },
      (async (input: RequestInfo | URL) => {
        const u = String(input)
        if (u === 'https://api.github.com/user') {
          return Response.json({ id: 88, login: 'octodev' })
        }
        if (u === 'https://api.github.com/repos/octodev/no-contents') {
          return Response.json({ id: 10, full_name: 'octodev/no-contents', size: 12 })
        }
        if (u === 'https://api.github.com/repos/octodev/no-contents/contents') {
          return Response.json({ message: 'Forbidden' }, { status: 403 })
        }
        return new Response('unexpected', { status: 500 })
      }) as unknown as typeof fetch
    )
    const loginRes = await fetch(`${s.url}/v1/auth/token-login`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ githubToken: 'ghu_metadata_only' })
    })
    const { sessionToken } = (await loginRes.json()) as { sessionToken: string }
    const deniedHttp = await fetch(`${s.url}/v1/github/repo-token`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ repoFullName: 'octodev/no-contents' })
    })
    expect(deniedHttp.status).toBe(403)
    expect(((await deniedHttp.json()) as { code: string }).code).toBe('REPO_ACCESS_DENIED')

    // 3. Empty repo (404 on /contents with repoMeta.size === 0 OR message containing 'empty') succeeds!
    for (const emptyCase of [
      { size: 0, msg: 'Not Found' },
      { size: 5, msg: 'This repository is empty.' }
    ]) {
      const mintedEmpty = await mintEphemeralRepoCloneToken(
        realUser,
        'octodev/empty-repo',
        cfg,
        1_800_000_000_000,
        (async (input: RequestInfo | URL) => {
          const u = String(input)
          if (u === 'https://api.github.com/repos/octodev/empty-repo') {
            return Response.json({ id: 11, full_name: 'octodev/empty-repo', size: emptyCase.size })
          }
          if (u === 'https://api.github.com/repos/octodev/empty-repo/contents') {
            return Response.json({ message: emptyCase.msg }, { status: 404 })
          }
          if (u === 'https://api.github.com/repos/octodev/empty-repo/installation') {
            return Response.json({ id: 7788 })
          }
          if (u === 'https://api.github.com/app/installations/7788/access_tokens') {
            return Response.json({
              token: 'ghs_empty_repo_ok',
              expires_at: '2027-02-01T00:00:00Z'
            })
          }
          return new Response('unexpected', { status: 500 })
        }) as unknown as typeof fetch
      )
      expect(mintedEmpty.token).toBe('ghs_empty_repo_ok')
    }
  })

  test('restricts OAuth bearer redirects to configured appPublicUrl in production and allows loopback only when enableDevAuth or loopback appPublicUrl (Finding 6)', async () => {
    const prodApp = 'https://app.usetroupe.dev'

    // Production (enableDevAuth = false): only exact appPublicUrl origin with safe path is allowed
    expect(isAllowedOAuthRedirect('https://app.usetroupe.dev/', prodApp, false)).toBe(true)
    expect(isAllowedOAuthRedirect('https://app.usetroupe.dev/projects/1', prodApp, false)).toBe(
      true
    )
    expect(isAllowedOAuthRedirect('https://app.usetroupe.dev//evil.com', prodApp, false)).toBe(
      false
    )
    expect(isAllowedOAuthRedirect('https://app.usetroupe.dev/\\evil.com', prodApp, false)).toBe(
      false
    )
    expect(
      isAllowedOAuthRedirect('https://attacker@app.usetroupe.dev/projects', prodApp, false)
    ).toBe(false)
    expect(isAllowedOAuthRedirect('https://tunnel.host.usetroupe.dev/', prodApp, false)).toBe(false)
    expect(isAllowedOAuthRedirect('https://other.gnoviawan.workers.dev/', prodApp, false)).toBe(
      false
    )
    expect(isAllowedOAuthRedirect('http://127.0.0.1:9999/steal', prodApp, false)).toBe(false)
    expect(isAllowedOAuthRedirect('http://localhost:5173/', prodApp, false)).toBe(false)
    expect(isAllowedOAuthRedirect('http://[::1]:5173/', prodApp, false)).toBe(false)

    // Dev auth enabled (enableDevAuth = true): loopback HTTP ports are allowed, external origins still blocked
    expect(isAllowedOAuthRedirect('http://127.0.0.1:4123/cb', prodApp, true)).toBe(true)
    expect(isAllowedOAuthRedirect('http://localhost:5173/cb', prodApp, true)).toBe(true)
    expect(isAllowedOAuthRedirect('http://[::1]:8080/cb', prodApp, true)).toBe(true)
    expect(isAllowedOAuthRedirect('https://evil.example.com/cb', prodApp, true)).toBe(false)

    // Loopback appPublicUrl with enableDevAuth = false also permits loopback origins
    expect(isAllowedOAuthRedirect('http://127.0.0.1:4123/cb', 'http://localhost:5173', false)).toBe(
      true
    )
  })

  test('binds relay sockets to host publicSpki, disconnects host socket on unlink, handles dropped Bun sends, and enforces single-use host relay upgrade proofs (Findings 7, 8, 9, 10)', async () => {
    // 1. wrapBunRelaySocket throws on res === 0 for non-empty frames, allows -1 backpressure and empty frames, and preserves identity
    let nextSendResult = 10
    const rawBunWs = {
      send: (_data: string | Uint8Array) => nextSendResult,
      close: () => {}
    }
    const wrapped1 = wrapBunRelaySocket(rawBunWs)
    const wrapped2 = wrapBunRelaySocket(rawBunWs)
    expect(wrapped1).toBe(wrapped2)

    nextSendResult = -1
    expect(() => wrapped1.send('backpressure-queued')).not.toThrow()
    nextSendResult = 0
    expect(() => wrapped1.send('')).not.toThrow()
    expect(() => wrapped1.send(new Uint8Array(0))).not.toThrow()
    expect(() => wrapped1.send('dropped-payload')).toThrow(/WebSocket send dropped by transport/)
    expect(() => wrapped1.send(new Uint8Array([1, 2, 3]))).toThrow(
      /WebSocket send dropped by transport/
    )

    // 2. HostRelayRoom rejects forwardHttp (503 HOST_OFFLINE) and attachClient (1013) when connected socket's publicSpki mismatches expectedPublicSpki
    const spkiRoom = new HostRelayRoom('spki-host')
    const staleHostClosed: Array<{ code?: number; reason?: string }> = []
    const staleSock: RelaySocketLike = {
      send: () => {},
      close: (code, reason) => staleHostClosed.push({ code, reason })
    }
    spkiRoom.attachHost(staleSock, 'spki_old_registration')

    const mismatchHttp = await spkiRoom.forwardHttp(
      new Request('http://localhost/projects'),
      '/projects',
      'spki_new_registration'
    )
    expect(mismatchHttp.status).toBe(503)
    expect(((await mismatchHttp.json()) as { code: string }).code).toBe('HOST_OFFLINE')

    const clientClosed: Array<{ code?: number; reason?: string }> = []
    const rejectedChannel = spkiRoom.attachClient(
      { send: () => {}, close: (code, reason) => clientClosed.push({ code, reason }) },
      '/ws',
      'spki_new_registration'
    )
    expect(rejectedChannel).toBeNull()
    expect(clientClosed).toEqual([{ code: 1013, reason: 'host offline' }])

    // Matching expectedPublicSpki succeeds, and disconnectHost closes host socket with 1000 'host_unlinked'
    const acceptedChannel = spkiRoom.attachClient(
      { send: () => {}, close: () => {} },
      '/ws',
      'spki_old_registration'
    )
    expect(acceptedChannel).toBeTruthy()
    spkiRoom.disconnectHost()
    expect(staleHostClosed).toEqual([{ code: 1000, reason: 'host_unlinked' }])
    expect(spkiRoom.isHostConnected()).toBe(false)

    // 3. Live Bun server: single-use host relay upgrade proof rejects replay with 401, and DELETE /v1/hosts/:id closes live host WS with 1000 'host_unlinked'
    const s = await boot()
    const auth = await loginDev(s, 'relay-owner', 601)
    const linked = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'live-relay-host',
      'Live Relay Host',
      { e2eeOnly: true }
    )
    expect(linked.res.status).toBe(200)

    const wsBase = s.url.replace('http://', 'ws://')
    const ts = currentNow
    const sig = await signP256Transcript(
      linked.hostKeys.privatePkcs8,
      hostRelayAuthTranscript('live-relay-host', ts)
    )
    const signedUpgradePath = `/v1/relay/live-relay-host/host?ts=${ts}&sig=${encodeURIComponent(sig)}`

    const hostWs = new WebSocket(`${wsBase}${signedUpgradePath}`)
    const hostClosedPromise = new Promise<{ code: number; reason: string }>((resolveClose) => {
      hostWs.onclose = (ev) => resolveClose({ code: ev.code, reason: ev.reason })
    })
    await new Promise<void>((resolveOpen, rejectOpen) => {
      hostWs.onopen = () => resolveOpen()
      hostWs.onerror = () => rejectOpen(new Error('hostWs open failed'))
    })
    expect(s.runtime.relayHub.isHostConnected('live-relay-host', linked.hostKeys.publicSpki)).toBe(
      true
    )

    // Replaying the exact same signed upgrade URL MUST be rejected with 401!
    const replayUpgradeRes = await fetch(`${s.url}${signedUpgradePath}`, {
      headers: {
        Upgrade: 'websocket',
        Connection: 'Upgrade',
        'Sec-WebSocket-Key': btoa('0123456789abcdef'),
        'Sec-WebSocket-Version': '13'
      }
    })
    expect(replayUpgradeRes.status).toBe(401)

    // Unlinking host via DELETE /v1/hosts/live-relay-host immediately disconnects live host socket with 1000 'host_unlinked'
    const delRes = await fetch(`${s.url}/v1/hosts/live-relay-host`, {
      method: 'DELETE',
      headers: { Authorization: `Bearer ${auth.sessionToken}` }
    })
    expect(delRes.status).toBe(200)
    const closedEvent = await hostClosedPromise
    expect(closedEvent.code).toBe(1000)
    expect(closedEvent.reason).toBe('host_unlinked')
    expect(s.runtime.relayHub.isHostConnected('live-relay-host')).toBe(false)

    // 4. Worker edge: single-use relay proof consumption, x-troupe-expected-host-spki mismatch -> 503 HOST_OFFLINE, and DELETE /v1/hosts/:id -> /__internal/disconnect
    const doSqlite = new Database(':memory:')
    const workerHostKeysA = await generateP256KeyPair()
    const workerHostKeysB = await generateP256KeyPair()
    let disconnectCalls = 0
    const relayDo = new RelayHostRoom({
      id: { toString: () => 'w-relay' },
      storage: {
        sql: { exec: () => ({ toArray: () => [] }) },
        transactionSync: (fn) => fn()
      }
    })
    let cpRoom!: ControlPlaneRoom
    const workerEnv: WorkerEnv = {
      TOKEN_ENCRYPTION_SECRET: 'worker_secret_key_material',
      ENABLE_DEV_AUTH: 'true',
      CONTROL_PLANE: {
        idFromName: (n) => n,
        get: () => ({ fetch: (req) => cpRoom.fetch(req) })
      },
      RELAY_ROOMS: {
        idFromName: (n) => n,
        get: () => ({
          fetch: async (req) => {
            if (new URL(req.url).pathname === '/__internal/disconnect') {
              disconnectCalls++
            }
            return relayDo.fetch(req)
          }
        })
      }
    }
    cpRoom = new ControlPlaneRoom(
      {
        id: { toString: () => 'global' },
        storage: {
          sql: {
            exec: (q: string, ...bindings: unknown[]) => {
              const stmt = doSqlite.query(q)
              const upper = q.trimStart().toUpperCase()
              if (upper.startsWith('SELECT') || upper.startsWith('PRAGMA')) {
                const rows = stmt.all(...(bindings as never[])) as Record<string, unknown>[]
                return { toArray: () => rows }
              }
              const res = stmt.run(...(bindings as never[]))
              return { rowsWritten: res.changes, toArray: () => [] }
            }
          },
          transactionSync: <T>(fn: () => T) =>
            doSqlite.inTransaction
              ? doSqlite.transaction(fn)()
              : doSqlite.transaction(fn).immediate()
        }
      },
      workerEnv
    )

    try {
      const wLogin = await workerEntry.fetch(
        new Request('https://connect.usetroupe.dev/v1/auth/token-login', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ devLogin: 'wuser', devUserId: 707 })
        }),
        workerEnv
      )
      const { sessionToken: wSession } = (await wLogin.json()) as { sessionToken: string }

      const wNow = Date.now()
      const wLinkSigA = await signP256Transcript(
        workerHostKeysA.privatePkcs8,
        hostAttestationTranscript('w-relay', 707, wNow)
      )
      const wLinkRes = await workerEntry.fetch(
        new Request('https://connect.usetroupe.dev/v1/hosts/link', {
          method: 'POST',
          headers: {
            Authorization: `Bearer ${wSession}`,
            'Content-Type': 'application/json'
          },
          body: JSON.stringify({
            hostId: 'w-relay',
            displayName: 'Worker Relay Box',
            publicSpki: workerHostKeysA.publicSpki,
            timestampMs: wNow,
            signature: wLinkSigA
          })
        }),
        workerEnv
      )
      expect(wLinkRes.status).toBe(200)

      // Attach host socket under workerHostKeysA via workerEntry, then verify second replay fails with 401
      const prevWsPair = (globalThis as Record<string, unknown>).WebSocketPair
      const workerHostCloses: Array<{ code?: number; reason?: string }> = []
      ;(globalThis as Record<string, unknown>).WebSocketPair = class {
        0 = {}
        1 = {
          accept: () => {},
          send: () => {},
          close: (code?: number, reason?: string) => workerHostCloses.push({ code, reason }),
          addEventListener: () => {}
        }
      }
      try {
        const wRelaySig = await signP256Transcript(
          workerHostKeysA.privatePkcs8,
          hostRelayAuthTranscript('w-relay', wNow)
        )
        const upgradeUrl = `https://connect.usetroupe.dev/v1/relay/w-relay/host?ts=${wNow}&sig=${encodeURIComponent(wRelaySig)}`
        // First upgrade consumes proof (Bun throws on status 101 construction AFTER proof consumption + attachHost)
        await workerEntry
          .fetch(new Request(upgradeUrl, { headers: { Upgrade: 'websocket' } }), workerEnv)
          .catch(() => null)

        // Second upgrade with identical proof MUST return 401 before touching WebSocketPair!
        const workerReplay = await workerEntry.fetch(
          new Request(upgradeUrl, { headers: { Upgrade: 'websocket' } }),
          workerEnv
        )
        expect(workerReplay.status).toBe(401)

        // Simulate DB host row re-registered with workerHostKeysB while stale socket A is still in RelayHostRoom:
        // relayed HTTP MUST return 503 HOST_OFFLINE rather than forwarding to socket A!
        doSqlite
          .query('UPDATE hosts SET public_spki = ? WHERE host_id = ?')
          .run(workerHostKeysB.publicSpki, 'w-relay')
        const staleRelayHttp = await workerEntry.fetch(
          new Request('https://connect.usetroupe.dev/v1/relay/w-relay/projects', {
            headers: { 'X-Troupe-Connect-Authorization': `Bearer ${wSession}` }
          }),
          workerEnv
        )
        expect(staleRelayHttp.status).toBe(503)
        expect(((await staleRelayHttp.json()) as { code: string }).code).toBe('HOST_OFFLINE')

        // DELETE /v1/hosts/w-relay through workerEntry sends /__internal/disconnect and closes live socket with 1000 'host_unlinked'
        const wDel = await workerEntry.fetch(
          new Request('https://connect.usetroupe.dev/v1/hosts/w-relay', {
            method: 'DELETE',
            headers: { Authorization: `Bearer ${wSession}` }
          }),
          workerEnv
        )
        expect(wDel.status).toBe(200)
        expect(disconnectCalls).toBe(1)
        expect(workerHostCloses).toEqual([{ code: 1000, reason: 'host_unlinked' }])
      } finally {
        ;(globalThis as Record<string, unknown>).WebSocketPair = prevWsPair
      }
    } finally {
      doSqlite.close()
    }
  })

  test('preserves cleanup IDs in RelayOnlyTunnelProvider, reconciles lost Cloudflare POST creates, bounds Cloudflare API timeouts, and recovers partially reaped idle tunnels on heartbeat (Findings 11, 12, 13, 14)', async () => {
    // 1. Finding 11: RelayOnlyTunnelProvider.deprovision throws instead of silently wiping tunnel/DNS IDs
    const relayOnly = new RelayOnlyTunnelProvider()
    await expect(
      relayOnly.deprovision({ tunnelId: 'tun_keep', dnsRecordId: 'dns_keep' })
    ).rejects.toThrow(/requires Cloudflare credentials/)

    // 2. Finding 12: Lost POST responses during tunnel creation or DNS creation are reconciled via GET lookup and deprovisioned/orphaned
    const reconciledDeletes: string[] = []
    let createdTunnelName = ''
    const lostTunnelPostProvider = new CloudflareApiTunnelProvider({
      apiToken: 'cf_tok',
      accountId: 'acc_1',
      zoneId: 'zone_1',
      tunnelDomain: 'host.usetroupe.dev',
      fetchImpl: (async (input: RequestInfo | URL, init?: RequestInit) => {
        const u = String(input)
        const method = init?.method ?? 'GET'
        if (method === 'POST' && u.endsWith('/cfd_tunnel')) {
          createdTunnelName = (JSON.parse(String(init?.body)) as { name: string }).name
          throw new Error('socket reset after Cloudflare created tunnel')
        }
        if (method === 'GET' && u.includes('/cfd_tunnel?name=')) {
          expect(u).toContain(`name=${encodeURIComponent(createdTunnelName)}&is_deleted=false`)
          return Response.json({
            success: true,
            result: [{ id: 'tun_recovered_1', name: createdTunnelName }]
          })
        }
        if (method === 'DELETE') {
          reconciledDeletes.push(u)
          return Response.json({ success: true })
        }
        return new Response('unexpected', { status: 500 })
      }) as unknown as typeof fetch
    })
    await expect(
      lostTunnelPostProvider.provision({ githubUserId: 1, hostId: 'lost-tun' })
    ).rejects.toThrow(/socket reset/)
    expect(reconciledDeletes.some((u) => u.includes('/cfd_tunnel/tun_recovered_1'))).toBe(true)

    const reconciledDnsDeletes: string[] = []
    let createdDnsHostname = ''
    const lostDnsPostProvider = new CloudflareApiTunnelProvider({
      apiToken: 'cf_tok',
      accountId: 'acc_1',
      zoneId: 'zone_1',
      tunnelDomain: 'host.usetroupe.dev',
      fetchImpl: (async (input: RequestInfo | URL, init?: RequestInit) => {
        const u = String(input)
        const method = init?.method ?? 'GET'
        if (method === 'POST' && u.endsWith('/cfd_tunnel')) {
          return Response.json({ success: true, result: { id: 'tun_recovered_2', token: 'tok' } })
        }
        if (method === 'PUT' && u.endsWith('/configurations')) {
          return Response.json({ success: true })
        }
        if (method === 'POST' && u.endsWith('/dns_records')) {
          createdDnsHostname = (JSON.parse(String(init?.body)) as { name: string }).name
          throw new Error('socket reset after Cloudflare created DNS CNAME')
        }
        if (method === 'GET' && u.includes('/dns_records?type=CNAME&name=')) {
          expect(u).toContain(`name=${encodeURIComponent(createdDnsHostname)}`)
          return Response.json({
            success: true,
            result: [{ id: 'dns_recovered_2', name: createdDnsHostname }]
          })
        }
        if (method === 'DELETE') {
          reconciledDnsDeletes.push(u)
          return Response.json({ success: true })
        }
        return new Response('unexpected', { status: 500 })
      }) as unknown as typeof fetch
    })
    await expect(
      lostDnsPostProvider.provision({ githubUserId: 1, hostId: 'lost-dns' })
    ).rejects.toThrow(/socket reset/)
    expect(reconciledDnsDeletes.some((u) => u.includes('/dns_records/dns_recovered_2'))).toBe(true)
    expect(reconciledDnsDeletes.some((u) => u.includes('/cfd_tunnel/tun_recovered_2'))).toBe(true)

    // 3. Finding 13: Hung Cloudflare API fetch / response body stream times out and preserves remaining IDs
    let abortedBySignal = false
    const timeoutProvider = new CloudflareApiTunnelProvider({
      apiToken: 'cf_tok',
      accountId: 'acc_1',
      zoneId: 'zone_1',
      tunnelDomain: 'host.usetroupe.dev',
      requestTimeoutMs: 30,
      fetchImpl: (async (input: RequestInfo | URL, init?: RequestInit) => {
        const u = String(input)
        if (u.includes('/dns_records/')) {
          return Response.json({ success: true })
        }
        init?.signal?.addEventListener('abort', () => {
          abortedBySignal = true
        })
        return new Promise<Response>(() => {})
      }) as unknown as typeof fetch
    })
    await expect(
      timeoutProvider.deprovision({ tunnelId: 'tun_hung', dnsRecordId: 'dns_ok' })
    ).rejects.toMatchObject({ dnsDeleted: true } satisfies Partial<TunnelDeprovisionError>)
    expect(abortedBySignal).toBe(true)

    // 4. Finding 14 (and Finding 11 reaper interaction):
    //    - If RelayOnlyTunnelProvider fails BEFORE deleting DNS, host's managed tunnel row stays intact!
    //    - If DNS WAS deleted and tunnel delete failed, reaper enqueues remaining tunnelId into orphan_tunnels AND clears host's managed tunnel so heartbeat provisions a fresh tunnel + DNS!
    const fakeTunnels = new FakeTunnelProvider()
    const s = await boot(fakeTunnels)
    const auth = await loginDev(s, 'reap-owner', 808)
    const linked = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'idle-recover-host',
      'Idle Recover Host',
      { e2eeOnly: false }
    )
    expect(linked.res.status).toBe(200)
    const { hostLinkToken } = (await linked.res.json()) as { hostLinkToken: string }
    const origHostRow = s.runtime.store.getHost('idle-recover-host')!
    expect(origHostRow.managedTunnelId).toBe('tun_idle-recover-host_1')
    expect(origHostRow.managedDnsRecordId).toBe('dns_idle-recover-host_1')

    currentNow += IDLE_TUNNEL_REAP_MS + 5_000

    // Missing Cloudflare credentials (RelayOnlyTunnelProvider) during reap MUST keep host's tunnel & DNS IDs intact!
    await reapIdleTunnels(
      s.runtime.store,
      relayOnly,
      currentNow,
      IDLE_TUNNEL_REAP_MS,
      s.runtime.hostLocks
    )
    const afterRelayOnlyReap = s.runtime.store.getHost('idle-recover-host')!
    expect(afterRelayOnlyReap.managedTunnelId).toBe('tun_idle-recover-host_1')
    expect(afterRelayOnlyReap.managedDnsRecordId).toBe('dns_idle-recover-host_1')
    expect(s.runtime.store.listOrphanTunnels()).toHaveLength(0)

    // Partial deletion (DNS deleted, tunnel delete fails): moves remaining tunnelId to orphan_tunnels and clears host's managed tunnel!
    fakeTunnels.onDeprovision = () => {
      throw new TunnelDeprovisionError('Cloudflare tunnel deletion 502 after DNS deleted', true)
    }
    await reapIdleTunnels(
      s.runtime.store,
      fakeTunnels,
      currentNow,
      IDLE_TUNNEL_REAP_MS,
      s.runtime.hostLocks
    )
    const afterPartialReap = s.runtime.store.getHost('idle-recover-host')!
    expect(afterPartialReap.managedTunnelId).toBeNull()
    expect(afterPartialReap.managedDnsRecordId).toBeNull()
    expect(afterPartialReap.managedTunnelToken).toBeNull()
    expect(s.runtime.store.listOrphanTunnels()).toEqual([
      { tunnelId: 'tun_idle-recover-host_1', dnsRecordId: null }
    ])

    // When the host returns with a heartbeat, it gets a brand-new tunnel + DNS allocation instead of a dead DNS-less hostname!
    const hbRes = await fetch(`${s.url}/v1/hosts/heartbeat`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${hostLinkToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ hostId: 'idle-recover-host' })
    })
    expect(hbRes.status).toBe(200)
    const hbJson = (await hbRes.json()) as {
      managedHostname: string | null
      managedTunnelToken: string | null
    }
    expect(hbJson.managedHostname).toBe('idle-recover-host.host.usetroupe.dev')
    expect(hbJson.managedTunnelToken).toBe('cf_tok_idle-recover-host_2')
    expect(s.runtime.store.getHost('idle-recover-host')?.managedTunnelId).toBe(
      'tun_idle-recover-host_2'
    )
    expect(s.runtime.store.getHost('idle-recover-host')?.managedDnsRecordId).toBe(
      'dns_idle-recover-host_2'
    )

    // Next reaper pass finishes deleting the orphaned old tunnel without touching the host's fresh active tunnel!
    fakeTunnels.onDeprovision = undefined
    const reapedOrphans = await reapIdleTunnels(
      s.runtime.store,
      fakeTunnels,
      currentNow,
      IDLE_TUNNEL_REAP_MS,
      s.runtime.hostLocks
    )
    expect(reapedOrphans).toBe(1)
    expect(fakeTunnels.deprovisioned).toContain('tun_idle-recover-host_1')
    expect(fakeTunnels.deprovisioned).not.toContain('tun_idle-recover-host_2')
    expect(s.runtime.store.listOrphanTunnels()).toHaveLength(0)
  })
})
