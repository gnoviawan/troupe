import { afterEach, describe, expect, test } from 'bun:test'
import {
  createDpopHeader,
  generateP256KeyPair,
  hostAttestationTranscript,
  hostRelayAuthTranscript,
  randomToken,
  signHmacSha256Hex,
  signP256Transcript,
  toBase64Url,
  verifyEnrollmentGrant
} from './crypto'
import { type RunningConnectServer, startConnectServer } from './server'
import { reapIdleTunnels, type TunnelProvider } from './tunnels'
import { IDLE_TUNNEL_REAP_MS, type ManagedTunnelAllocation } from './types'

class FakeTunnelProvider implements TunnelProvider {
  public provisioned: string[] = []
  public deprovisioned: string[] = []

  async provision(input: {
    githubUserId: number
    hostId: string
  }): Promise<ManagedTunnelAllocation> {
    this.provisioned.push(input.hostId)
    return {
      tunnelId: `tun_${input.hostId}`,
      hostname: `${input.hostId}.host.usetroupe.dev`,
      dnsRecordId: `dns_${input.hostId}`,
      tunnelToken: `cf_tok_${input.hostId}`
    }
  }

  async deprovision(input: { tunnelId: string }): Promise<void> {
    this.deprovisioned.push(input.tunnelId)
  }
}

describe('Troupe Connect control plane, 3-host Free limit, billing upgrade, reaper, and blind relay', () => {
  let srv: RunningConnectServer | null = null
  let currentNow = 1_800_000_000_000

  afterEach(() => {
    srv?.stop()
    srv = null
  })

  async function boot(tunnels?: TunnelProvider): Promise<RunningConnectServer> {
    currentNow = 1_800_000_000_000
    srv = await startConnectServer({
      tunnels,
      now: () => currentNow,
      config: {
        connectPublicUrl: '',
        appPublicUrl: 'http://localhost:5173',
        defaultMaxHosts: 3,
        proMaxHosts: 15,
        teamMaxHosts: 50,
        billingWebhookSecret: 'whsec_test_polar_stripe',
        enableDevAuth: true
      }
    })
    srv.runtime.config.connectPublicUrl = srv.url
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
    displayName: string
  ) {
    const hostKeys = await generateP256KeyPair()
    const sig = await signP256Transcript(
      hostKeys.privatePkcs8,
      hostAttestationTranscript(hostId, githubUserId, currentNow)
    )
    const res = await fetch(`${s.url}/v1/hosts/link`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({
        hostId,
        displayName,
        publicSpki: hostKeys.publicSpki,
        timestampMs: currentNow,
        signature: sig,
        routes: [{ url: 'http://192.168.1.20:4123', kind: 'lan', source: 'advertised' }],
        repos: ['gnoviawan/troupe']
      })
    })
    return { res, hostKeys }
  }

  test('enforces 3-host Free plan limit, allows existing host relink, and unlocks 15 hosts via signed billing webhook', async () => {
    const fakeTunnels = new FakeTunnelProvider()
    const s = await boot(fakeTunnels)
    const auth = await loginDev(s)

    for (let i = 1; i <= 3; i++) {
      const { res } = await linkHost(
        s,
        auth.sessionToken,
        auth.user.githubUserId,
        `host-${i}`,
        `Mac ${i}`
      )
      expect(res.status).toBe(200)
    }

    // Relinking an existing host-2 still succeeds at the cap
    const relink = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'host-2',
      'Mac 2 Renamed'
    )
    expect(relink.res.status).toBe(200)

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

    // Now the 4th host links cleanly
    const fourthAfterPro = await linkHost(
      s,
      auth.sessionToken,
      auth.user.githubUserId,
      'host-4',
      'Cloud Box 4'
    )
    expect(fourthAfterPro.res.status).toBe(200)
  })

  test('verifies DPoP proof, rejects replayed jti, issues signed AccountEnrollmentGrant, and reaps 10-min idle tunnels', async () => {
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

    // Mint client DPoP-bound grant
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

    // Replaying the same DPoP header must fail with DPOP_REPLAY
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

    // Advance clock 11 minutes: heartbeat mac-studio at +8m, leave sleeping-laptop silent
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
    const reaped = await reapIdleTunnels(
      s.runtime.store,
      fakeTunnels,
      currentNow,
      IDLE_TUNNEL_REAP_MS
    )
    expect(reaped).toBe(1)
    expect(fakeTunnels.deprovisioned).toEqual(['tun_sleeping-laptop'])

    const fleetRes = await fetch(`${s.url}/v1/fleet`, {
      headers: { Authorization: `Bearer ${auth.sessionToken}` }
    })
    const fleet = (await fleetRes.json()) as {
      hosts: Array<{ hostId: string; online: boolean; managedHostname: string | null }>
    }
    const laptop = fleet.hosts.find((h) => h.hostId === 'sleeping-laptop')!
    expect(laptop.online).toBe(false)
    expect(laptop.managedHostname).toBeNull()
  })

  test('supports headless --for host approval and blind WebSocket + HTTP relay multiplex', async () => {
    const s = await boot()
    const auth = await loginDev(s, 'gnoviawan', 202)
    const headlessKeys = await generateP256KeyPair()

    // 1. Headless server creates `--for gnoviawan` link request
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

    // 2. Signed-in user approves the 6-digit code
    const appRes = await fetch(`${s.url}/v1/host-requests/${requestId}/approve`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${auth.sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ code })
    })
    expect(appRes.status).toBe(200)

    // 3. Headless server polls and claims its one-time hostLinkToken
    const pollRes = await fetch(`${s.url}/v1/host-requests/${requestId}`)
    const pollBody = (await pollRes.json()) as { status: string; hostLinkToken: string }
    expect(pollBody.status).toBe('approved')
    expect(pollBody.hostLinkToken.startsWith('thl_')).toBe(true)

    // 4. Host connects outbound to WS /v1/relay/vps-headless/host
    const wsBase = s.url.replace('http://', 'ws://')
    const ts = currentNow
    const relaySig = await signP256Transcript(
      headlessKeys.privatePkcs8,
      hostRelayAuthTranscript('vps-headless', ts)
    )
    const hostWs = new WebSocket(
      `${wsBase}/v1/relay/vps-headless/host?ts=${ts}&sig=${encodeURIComponent(relaySig)}`
    )
    await new Promise<void>((resolve, reject) => {
      hostWs.onopen = () => resolve()
      hostWs.onerror = () => reject(new Error('hostWs failed'))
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
      }
      if (msg.type === 'ws_frame' && msg.channelId) {
        // Echo back opaque ciphertext
        hostWs.send(
          JSON.stringify({
            type: 'ws_frame',
            channelId: msg.channelId,
            data: `e2ee_reply:${msg.data}`
          })
        )
      } else if (msg.type === 'http_req' && msg.reqId) {
        const receivedHeaders = (msg as { headers?: Record<string, string> }).headers ?? {}
        const body = JSON.stringify({
          success: true,
          path: msg.path,
          leakedConnectHeader:
            'x-troupe-connect-authorization' in receivedHeaders ||
            'X-Troupe-Connect-Authorization' in receivedHeaders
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

    // 5. Client connects over WS /v1/relay/vps-headless/ws and exchanges opaque E2EE ciphertext
    const clientWs = new WebSocket(`${wsBase}/v1/relay/vps-headless/ws`)
    const replyPromise = new Promise<string>((resolve) => {
      clientWs.onmessage = (ev) => resolve(String(ev.data))
    })
    await new Promise<void>((resolve) => {
      clientWs.onopen = () => resolve()
    })
    clientWs.send('e2ee:iv_abc123:ciphertext_opaque_payload')
    const echoed = await replyPromise
    expect(echoed).toBe('e2ee_reply:e2ee:iv_abc123:ciphertext_opaque_payload')
    expect(wireCaptured.some((f) => f.includes('ciphertext_opaque_payload'))).toBe(true)

    // 6. Unauthenticated & cross-account relayed HTTP requests are rejected at edge; owner succeeds with Connect header stripped
    const unauthHttpRes = await fetch(`${s.url}/v1/relay/vps-headless/projects?active=1`)
    expect(unauthHttpRes.status).toBe(401)
    expect(unauthHttpRes.headers.get('access-control-allow-credentials')).toBeNull()

    const otherUserRes = await fetch(`${s.url}/v1/auth/token-login`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ devLogin: 'intruder', devUserId: 999999 })
    })
    const otherAuth = (await otherUserRes.json()) as { sessionToken: string }
    const forbiddenHttpRes = await fetch(`${s.url}/v1/relay/vps-headless/projects?active=1`, {
      headers: { 'X-Troupe-Connect-Authorization': `Bearer ${otherAuth.sessionToken}` }
    })
    expect(forbiddenHttpRes.status).toBe(403)

    const httpRes = await fetch(`${s.url}/v1/relay/vps-headless/projects?active=1`, {
      headers: { 'X-Troupe-Connect-Authorization': `Bearer ${auth.sessionToken}` }
    })
    expect(httpRes.status).toBe(200)
    expect(await httpRes.json()).toEqual({
      success: true,
      path: '/projects?active=1',
      leakedConnectHeader: false
    })

    // 7. Mint 1-hour single-repo clone token
    const repoTokRes = await fetch(`${s.url}/v1/github/repo-token`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${auth.sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ repoFullName: 'gnoviawan/marketing-site' })
    })
    expect(repoTokRes.status).toBe(200)
    const repoTok = (await repoTokRes.json()) as { token: string; expiresAtMs: number }
    expect(repoTok.token.startsWith('ghs_dev_marketing-site_')).toBe(true)

    // 8. At-rest storage audit: raw session token is SHA-256 hashed and GitHub token is AES-256-GCM encrypted
    const storedUser = s.runtime.store.getUser(202)
    expect(storedUser?.githubAccessToken?.startsWith('enc:v1:')).toBe(true)
    expect(s.runtime.store.getUserBySession(auth.sessionToken, Date.now())).toBeNull()

    // 9. 6-digit headless approval code brute-force lockout after 5 wrong guesses
    const bruteHostKey = await generateP256KeyPair()
    const bruteReqRes = await fetch(`${s.url}/v1/host-requests`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        targetGithubLogin: 'gnoviawan',
        hostId: 'brute-target',
        displayName: 'Brute Target',
        publicSpki: bruteHostKey.publicSpki
      })
    })
    const bruteReq = (await bruteReqRes.json()) as { requestId: string; code: string }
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

    // Even the real code now fails with 404 because the request was invalidated
    const afterLockout = await fetch(`${s.url}/v1/host-requests/${bruteReq.requestId}/approve`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${auth.sessionToken}`,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ code: bruteReq.code })
    })
    expect(afterLockout.status).toBe(404)

    // 10. Worker edge blocks external /__internal/* paths with 404
    const workerMod = await import('./worker')
    const internalProbe = await workerMod.default.fetch(
      new Request('https://connect.usetroupe.dev/__internal/host-key/vps-headless'),
      {} as never
    )
    expect(internalProbe.status).toBe(404)

    clientWs.close()
    hostWs.close()
  })
})
