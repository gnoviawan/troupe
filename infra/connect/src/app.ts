import {
  generateP256KeyPair,
  hostAttestationTranscript,
  isValidP256Spki,
  parseAndVerifyDpopHeader,
  randomSixDigitCode,
  randomToken,
  sha256B64Url,
  signEnrollmentGrant,
  verifyHmacSha256Hex,
  verifyP256Transcript
} from './crypto'
import { listUserGithubRepos, mintEphemeralRepoCloneToken } from './github'
import type { RelayRoomHub } from './relay-room'
import { HostLimitExceededError, type SqliteConnectStore } from './store'
import type { TunnelProvider } from './tunnels'
import {
  type AdvertisedRouteRecord,
  type ConnectConfig,
  type ConnectUser,
  DPOP_SKEW_MS,
  ENROLLMENT_GRANT_TTL_MS,
  HOST_ONLINE_WINDOW_MS,
  HOST_REQUEST_TTL_MS,
  type PlanTier,
  SESSION_TTL_MS
} from './types'

export interface ConnectRuntime {
  config: ConnectConfig
  store: SqliteConnectStore
  tunnels: TunnelProvider
  relayHub: RelayRoomHub
  issuerPrivatePkcs8: string
  issuerPublicSpki: string
  now?: () => number
  fetchImpl?: typeof fetch
}

export async function createConnectRuntime(input: {
  config: ConnectConfig
  store: SqliteConnectStore
  tunnels: TunnelProvider
  relayHub: RelayRoomHub
  now?: () => number
  fetchImpl?: typeof fetch
}): Promise<ConnectRuntime> {
  let issuerPrivatePkcs8 = input.config.issuerPrivateKeyPkcs8
  let issuerPublicSpki = input.config.issuerPublicKeySpki
  if (!issuerPrivatePkcs8 || !issuerPublicSpki) {
    const generated = await generateP256KeyPair()
    issuerPrivatePkcs8 = generated.privatePkcs8
    issuerPublicSpki = generated.publicSpki
  }
  return {
    ...input,
    issuerPrivatePkcs8,
    issuerPublicSpki
  }
}

function corsHeaders(request: Request): Record<string, string> {
  const origin = request.headers.get('Origin') || '*'
  return {
    'Access-Control-Allow-Origin': origin,
    'Access-Control-Allow-Methods': 'GET, POST, PUT, DELETE, OPTIONS',
    'Access-Control-Allow-Headers':
      'Content-Type, Authorization, X-Troupe-Dpop, X-Billing-Signature, X-Device-Id, X-Device-Timestamp, X-Device-Nonce, X-Device-Signature',
    'Access-Control-Allow-Credentials': 'true'
  }
}

function jsonResponse(request: Request, status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      'Content-Type': 'application/json',
      ...corsHeaders(request)
    }
  })
}

function bearerToken(request: Request): string | null {
  const auth = request.headers.get('Authorization')
  if (!auth?.startsWith('Bearer ')) return null
  const tok = auth.slice('Bearer '.length).trim()
  return tok.length > 0 ? tok : null
}

function requireSessionUser(
  rt: ConnectRuntime,
  request: Request,
  nowMs: number
): ConnectUser | null {
  const token = bearerToken(request)
  if (!token) return null
  return rt.store.getUserBySession(token, nowMs)
}

export async function handleConnectHttp(rt: ConnectRuntime, request: Request): Promise<Response> {
  if (request.method === 'OPTIONS') {
    return new Response(null, { status: 204, headers: corsHeaders(request) })
  }

  const nowMs = rt.now ? rt.now() : Date.now()
  const url = new URL(request.url)
  const path = url.pathname

  if (request.method === 'GET' && path === '/v1/health') {
    return jsonResponse(request, 200, { ok: true, issuerPublicSpki: rt.issuerPublicSpki })
  }

  if (request.method === 'GET' && path === '/v1/meta') {
    return jsonResponse(request, 200, {
      connectPublicUrl: rt.config.connectPublicUrl,
      appPublicUrl: rt.config.appPublicUrl,
      issuerPublicSpki: rt.issuerPublicSpki,
      defaultMaxHosts: rt.config.defaultMaxHosts,
      proMaxHosts: rt.config.proMaxHosts,
      devAuthEnabled: Boolean(rt.config.enableDevAuth)
    })
  }

  // Relay HTTP pass-through: /v1/relay/:hostId/*
  if (path.startsWith('/v1/relay/')) {
    const rest = path.slice('/v1/relay/'.length)
    const slash = rest.indexOf('/')
    const hostId = decodeURIComponent(slash === -1 ? rest : rest.slice(0, slash))
    const subpath = (slash === -1 ? '/' : rest.slice(slash)) + url.search
    const res = await rt.relayHub.room(hostId).forwardHttp(request, subpath)
    const mergedHeaders = new Headers(res.headers)
    for (const [k, v] of Object.entries(corsHeaders(request))) mergedHeaders.set(k, v)
    return new Response(res.body, { status: res.status, headers: mergedHeaders })
  }

  // GitHub OAuth browser redirect start
  if (request.method === 'GET' && path === '/v1/auth/github/start') {
    if (!rt.config.githubClientId) {
      return jsonResponse(request, 400, {
        error: 'GitHub OAuth client ID not configured on this Connect server',
        code: 'GITHUB_OAUTH_NOT_CONFIGURED'
      })
    }
    const redirectBack = url.searchParams.get('redirect_uri') || rt.config.appPublicUrl
    const state = btoa(JSON.stringify({ redirectBack, nonce: randomToken(12) }))
    const ghUrl = new URL('https://github.com/login/oauth/authorize')
    ghUrl.searchParams.set('client_id', rt.config.githubClientId)
    ghUrl.searchParams.set('scope', 'read:user repo')
    ghUrl.searchParams.set('state', state)
    ghUrl.searchParams.set('redirect_uri', `${rt.config.connectPublicUrl}/v1/auth/github/callback`)
    return Response.redirect(ghUrl.toString(), 302)
  }

  // GitHub OAuth callback
  if (request.method === 'GET' && path === '/v1/auth/github/callback') {
    const code = url.searchParams.get('code')
    const stateRaw = url.searchParams.get('state')
    if (!code || !rt.config.githubClientId || !rt.config.githubClientSecret) {
      return jsonResponse(request, 400, { error: 'Missing OAuth code', code: 'OAUTH_FAILED' })
    }
    const fetcher = rt.fetchImpl ?? fetch
    const tokRes = await fetcher('https://github.com/login/oauth/access_token', {
      method: 'POST',
      headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
      body: JSON.stringify({
        client_id: rt.config.githubClientId,
        client_secret: rt.config.githubClientSecret,
        code
      })
    })
    const tokData = (await tokRes.json()) as { access_token?: string }
    if (!tokData.access_token) {
      return jsonResponse(request, 401, {
        error: 'GitHub token exchange failed',
        code: 'OAUTH_FAILED'
      })
    }
    const userRes = await fetcher('https://api.github.com/user', {
      headers: {
        Authorization: `Bearer ${tokData.access_token}`,
        Accept: 'application/vnd.github+json',
        'User-Agent': 'Troupe-Connect/0.1'
      }
    })
    const ghUser = (await userRes.json()) as { id: number; login: string; avatar_url?: string }
    rt.store.upsertUser({
      githubUserId: ghUser.id,
      githubLogin: ghUser.login,
      avatarUrl: ghUser.avatar_url ?? null,
      githubAccessToken: tokData.access_token,
      nowMs,
      defaultMaxHosts: rt.config.defaultMaxHosts
    })
    const sessionToken = `tcs_${randomToken(32)}`
    rt.store.createSession(sessionToken, ghUser.id, nowMs, SESSION_TTL_MS)

    let redirectBack = rt.config.appPublicUrl
    if (stateRaw) {
      try {
        const parsed = JSON.parse(atob(stateRaw)) as { redirectBack?: string }
        if (parsed.redirectBack) redirectBack = parsed.redirectBack
      } catch {
        // ignore
      }
    }
    const dest = new URL(redirectBack)
    dest.hash = `connect_session=${encodeURIComponent(sessionToken)}`
    return Response.redirect(dest.toString(), 302)
  }

  // Exchange an existing GitHub token (or 1-click dev sign-in when enableDevAuth=true)
  if (request.method === 'POST' && path === '/v1/auth/token-login') {
    const body = (await request.json().catch(() => ({}))) as {
      githubToken?: string
      devLogin?: string
      devUserId?: number
    }
    if (body.githubToken) {
      const fetcher = rt.fetchImpl ?? fetch
      const userRes = await fetcher('https://api.github.com/user', {
        headers: {
          Authorization: `Bearer ${body.githubToken}`,
          Accept: 'application/vnd.github+json',
          'User-Agent': 'Troupe-Connect/0.1'
        }
      })
      if (!userRes.ok) {
        return jsonResponse(request, 401, { error: 'Invalid GitHub token', code: 'AUTH_INVALID' })
      }
      const ghUser = (await userRes.json()) as { id: number; login: string; avatar_url?: string }
      const user = rt.store.upsertUser({
        githubUserId: ghUser.id,
        githubLogin: ghUser.login,
        avatarUrl: ghUser.avatar_url ?? null,
        githubAccessToken: body.githubToken,
        nowMs,
        defaultMaxHosts: rt.config.defaultMaxHosts
      })
      const sessionToken = `tcs_${randomToken(32)}`
      rt.store.createSession(sessionToken, user.githubUserId, nowMs, SESSION_TTL_MS)
      const entitlement = rt.store.getEntitlement(user.githubUserId, rt.config.defaultMaxHosts)
      return jsonResponse(request, 200, {
        sessionToken,
        issuerPublicSpki: rt.issuerPublicSpki,
        user: {
          githubUserId: user.githubUserId,
          githubLogin: user.githubLogin,
          avatarUrl: user.avatarUrl
        },
        entitlement
      })
    }

    if (rt.config.enableDevAuth && body.devLogin) {
      const login = body.devLogin.trim()
      const userId = body.devUserId ?? 72639723
      const user = rt.store.upsertUser({
        githubUserId: userId,
        githubLogin: login,
        avatarUrl: null,
        githubAccessToken: `dev_tok_${login}`,
        nowMs,
        defaultMaxHosts: rt.config.defaultMaxHosts
      })
      const sessionToken = `tcs_${randomToken(32)}`
      rt.store.createSession(sessionToken, user.githubUserId, nowMs, SESSION_TTL_MS)
      const entitlement = rt.store.getEntitlement(user.githubUserId, rt.config.defaultMaxHosts)
      return jsonResponse(request, 200, {
        sessionToken,
        issuerPublicSpki: rt.issuerPublicSpki,
        user: {
          githubUserId: user.githubUserId,
          githubLogin: user.githubLogin,
          avatarUrl: user.avatarUrl
        },
        entitlement
      })
    }

    return jsonResponse(request, 400, { error: 'Missing credentials', code: 'AUTH_REQUIRED' })
  }

  if (request.method === 'POST' && path === '/v1/auth/logout') {
    const token = bearerToken(request)
    if (token) rt.store.deleteSession(token)
    return jsonResponse(request, 200, { ok: true })
  }

  if (request.method === 'GET' && path === '/v1/me') {
    const user = requireSessionUser(rt, request, nowMs)
    if (!user) return jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })
    const entitlement = rt.store.getEntitlement(user.githubUserId, rt.config.defaultMaxHosts)
    const hosts = rt.store.listHostsForUser(user.githubUserId)
    return jsonResponse(request, 200, {
      user: {
        githubUserId: user.githubUserId,
        githubLogin: user.githubLogin,
        avatarUrl: user.avatarUrl
      },
      entitlement,
      activeHosts: hosts.length,
      issuerPublicSpki: rt.issuerPublicSpki
    })
  }

  // Fleet list + pending headless requests
  if (request.method === 'GET' && path === '/v1/fleet') {
    const user = requireSessionUser(rt, request, nowMs)
    if (!user) return jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })
    const entitlement = rt.store.getEntitlement(user.githubUserId, rt.config.defaultMaxHosts)
    const hosts = rt.store.listHostsForUser(user.githubUserId).map((h) => {
      const relayOnline = rt.relayHub.isHostConnected(h.hostId)
      const online = relayOnline || nowMs - h.lastSeenAtMs <= HOST_ONLINE_WINDOW_MS
      const routes: AdvertisedRouteRecord[] = []
      if (!h.e2eeOnly) {
        for (const r of h.routes) routes.push(r)
        if (h.managedHostname) {
          routes.push({
            url: `https://${h.managedHostname}`,
            kind: 'tunnel',
            source: 'advertised'
          })
        }
      } else {
        for (const r of h.routes) {
          if (r.kind === 'lan' || r.kind === 'tailnet') routes.push(r)
        }
      }
      routes.push({
        url: rt.config.connectPublicUrl,
        kind: 'relay',
        source: 'advertised'
      })
      return {
        hostId: h.hostId,
        displayName: h.displayName,
        publicSpki: h.publicSpki,
        e2eeOnly: h.e2eeOnly,
        online,
        relayConnected: relayOnline,
        lastSeenAtMs: h.lastSeenAtMs,
        managedHostname: h.e2eeOnly ? null : h.managedHostname,
        routes,
        repos: h.repos
      }
    })
    const pendingRequests = rt.store
      .listPendingRequestsForLogin(user.githubLogin, nowMs)
      .map((req) => ({
        requestId: req.requestId,
        code: req.code,
        hostId: req.hostId,
        displayName: req.displayName,
        createdAtMs: req.createdAtMs,
        expiresAtMs: req.expiresAtMs
      }))

    return jsonResponse(request, 200, {
      user: {
        githubUserId: user.githubUserId,
        githubLogin: user.githubLogin,
        avatarUrl: user.avatarUrl
      },
      entitlement: {
        plan: entitlement.plan,
        maxHosts: entitlement.maxHosts,
        activeHosts: hosts.length
      },
      issuerPublicSpki: rt.issuerPublicSpki,
      hosts,
      pendingRequests
    })
  }

  // Mint short-lived DPoP-bound AccountEnrollmentGrant for a client device key
  if (request.method === 'POST' && path === '/v1/grants') {
    const user = requireSessionUser(rt, request, nowMs)
    if (!user) return jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })
    const dpopRaw = request.headers.get('X-Troupe-Dpop')
    if (!dpopRaw) {
      return jsonResponse(request, 400, {
        error: 'Missing X-Troupe-Dpop proof',
        code: 'DPOP_REQUIRED'
      })
    }
    const dpop = await parseAndVerifyDpopHeader(dpopRaw, 'POST', '/v1/grants', nowMs, DPOP_SKEW_MS)
    if (!dpop) {
      return jsonResponse(request, 401, { error: 'Invalid DPoP proof', code: 'DPOP_INVALID' })
    }
    if (!rt.store.consumeDpopJti(dpop.jti, nowMs, DPOP_SKEW_MS * 2)) {
      return jsonResponse(request, 401, { error: 'Replayed DPoP jti', code: 'DPOP_REPLAY' })
    }
    const body = (await request.json().catch(() => ({}))) as { hostId?: string }
    if (!body.hostId) {
      return jsonResponse(request, 400, { error: 'Missing hostId', code: 'INVALID_REQUEST' })
    }
    const host = rt.store.getHost(body.hostId)
    if (!host || host.githubUserId !== user.githubUserId) {
      return jsonResponse(request, 404, {
        error: 'Host not found on account',
        code: 'HOST_NOT_FOUND'
      })
    }
    const expiresAtMs = nowMs + ENROLLMENT_GRANT_TTL_MS
    const connectGrant = await signEnrollmentGrant(rt.issuerPrivatePkcs8, {
      version: 1,
      issuerUrl: rt.config.connectPublicUrl,
      githubUserId: user.githubUserId,
      githubLogin: user.githubLogin,
      hostId: host.hostId,
      devicePublicSpki: dpop.publicSpki,
      issuedAtMs: nowMs,
      expiresAtMs
    })
    return jsonResponse(request, 200, {
      connectGrant,
      expiresAtMs,
      hostId: host.hostId,
      hostPublicSpki: host.publicSpki
    })
  }

  // Link a host directly with user session + HostLinkAttestation P-256 signature
  if (request.method === 'POST' && path === '/v1/hosts/link') {
    const user = requireSessionUser(rt, request, nowMs)
    if (!user) return jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })
    const body = (await request.json().catch(() => ({}))) as {
      hostId?: string
      displayName?: string
      publicSpki?: string
      timestampMs?: number
      signature?: string
      e2eeOnly?: boolean
      originPort?: number
      routes?: AdvertisedRouteRecord[]
      repos?: string[]
    }
    if (
      !body.hostId ||
      !body.displayName ||
      !body.publicSpki ||
      typeof body.timestampMs !== 'number' ||
      !body.signature
    ) {
      return jsonResponse(request, 400, {
        error: 'Missing host link fields',
        code: 'INVALID_REQUEST'
      })
    }
    if (Math.abs(nowMs - body.timestampMs) > DPOP_SKEW_MS || !isValidP256Spki(body.publicSpki)) {
      return jsonResponse(request, 401, {
        error: 'Expired or invalid host key proof',
        code: 'HOST_PROOF_INVALID'
      })
    }
    const valid = await verifyP256Transcript(
      body.publicSpki,
      hostAttestationTranscript(body.hostId, user.githubUserId, body.timestampMs),
      body.signature
    )
    if (!valid) {
      return jsonResponse(request, 401, {
        error: 'Host attestation signature invalid',
        code: 'HOST_SIGNATURE_INVALID'
      })
    }

    const hostLinkToken = `thl_${randomToken(32)}`
    const hostLinkTokenHash = await sha256B64Url(hostLinkToken)

    try {
      const host = rt.store.linkHostWithCapacity({
        hostId: body.hostId,
        githubUserId: user.githubUserId,
        displayName: body.displayName,
        publicSpki: body.publicSpki,
        hostLinkTokenHash,
        e2eeOnly: Boolean(body.e2eeOnly),
        routes: body.routes ?? [],
        repos: body.repos ?? [],
        nowMs,
        defaultMaxHosts: rt.config.defaultMaxHosts
      })

      let managedHostname = host.managedHostname
      let managedTunnelToken = host.managedTunnelToken
      if (!host.e2eeOnly && !managedTunnelToken) {
        const alloc = await rt.tunnels.provision({
          githubUserId: user.githubUserId,
          hostId: host.hostId,
          originPort: body.originPort
        })
        if (alloc) {
          rt.store.saveManagedTunnel(host.hostId, alloc)
          managedHostname = alloc.hostname
          managedTunnelToken = alloc.tunnelToken
        }
      }

      const entitlement = rt.store.getEntitlement(user.githubUserId, rt.config.defaultMaxHosts)
      const allHosts = rt.store.listHostsForUser(user.githubUserId)
      return jsonResponse(request, 200, {
        hostId: host.hostId,
        hostLinkToken,
        issuerPublicSpki: rt.issuerPublicSpki,
        githubUserId: user.githubUserId,
        githubLogin: user.githubLogin,
        managedHostname,
        managedTunnelToken,
        entitlement: {
          plan: entitlement.plan,
          maxHosts: entitlement.maxHosts,
          activeHosts: allHosts.length
        }
      })
    } catch (err) {
      if (err instanceof HostLimitExceededError) {
        return jsonResponse(request, 403, {
          error: err.message,
          code: err.code,
          details: {
            plan: err.plan,
            maxHosts: err.maxHosts,
            activeHosts: err.activeHosts
          }
        })
      }
      throw err
    }
  }

  // Host heartbeat (authenticated by hostLinkToken)
  if (request.method === 'POST' && path === '/v1/hosts/heartbeat') {
    const token = bearerToken(request)
    if (!token)
      return jsonResponse(request, 401, { error: 'Missing host token', code: 'UNAUTHORIZED' })
    const body = (await request.json().catch(() => ({}))) as {
      hostId?: string
      displayName?: string
      e2eeOnly?: boolean
      originPort?: number
      routes?: AdvertisedRouteRecord[]
      repos?: string[]
    }
    if (!body.hostId) {
      return jsonResponse(request, 400, { error: 'Missing hostId', code: 'INVALID_REQUEST' })
    }
    const existing = rt.store.getHost(body.hostId)
    if (!existing) {
      return jsonResponse(request, 404, { error: 'Host not linked', code: 'HOST_NOT_LINKED' })
    }
    const tokenHash = await sha256B64Url(token)
    if (tokenHash !== existing.hostLinkTokenHash) {
      return jsonResponse(request, 401, { error: 'Invalid host token', code: 'HOST_TOKEN_INVALID' })
    }

    const updated = rt.store.updateHostHeartbeat({
      hostId: body.hostId,
      displayName: body.displayName,
      e2eeOnly: body.e2eeOnly,
      routes: body.routes,
      repos: body.repos,
      nowMs
    })!

    // Recreate managed tunnel automatically if it was reaped while sleeping
    let managedHostname = updated.managedHostname
    let managedTunnelToken = updated.managedTunnelToken
    if (!updated.e2eeOnly && !managedTunnelToken) {
      const alloc = await rt.tunnels.provision({
        githubUserId: updated.githubUserId,
        hostId: updated.hostId,
        originPort: body.originPort
      })
      if (alloc) {
        rt.store.saveManagedTunnel(updated.hostId, alloc)
        managedHostname = alloc.hostname
        managedTunnelToken = alloc.tunnelToken
      }
    }

    return jsonResponse(request, 200, {
      ok: true,
      managedHostname: updated.e2eeOnly ? null : managedHostname,
      managedTunnelToken: updated.e2eeOnly ? null : managedTunnelToken
    })
  }

  // Unlink / remove a host (callable by either the user session or the host's own hostLinkToken)
  if (request.method === 'DELETE' && path.startsWith('/v1/hosts/')) {
    const hostId = decodeURIComponent(path.slice('/v1/hosts/'.length))
    const existing = rt.store.getHost(hostId)
    if (!existing) return jsonResponse(request, 200, { ok: true })

    const sessionUser = requireSessionUser(rt, request, nowMs)
    const token = bearerToken(request)
    const tokenHash = token ? await sha256B64Url(token) : null
    const authorizedByUser = sessionUser?.githubUserId === existing.githubUserId
    const authorizedByHost = tokenHash !== null && tokenHash === existing.hostLinkTokenHash
    if (!authorizedByUser && !authorizedByHost) {
      return jsonResponse(request, 403, { error: 'Forbidden', code: 'FORBIDDEN' })
    }

    if (existing.managedTunnelId) {
      await rt.tunnels.deprovision({
        tunnelId: existing.managedTunnelId,
        dnsRecordId: existing.managedDnsRecordId
      })
    }
    rt.store.removeHost(hostId)
    return jsonResponse(request, 200, { ok: true, removedHostId: hostId })
  }

  // Headless `troupe-server connect --for <github-login>` request creation
  if (request.method === 'POST' && path === '/v1/host-requests') {
    const body = (await request.json().catch(() => ({}))) as {
      targetGithubLogin?: string
      hostId?: string
      displayName?: string
      publicSpki?: string
    }
    if (
      !body.targetGithubLogin ||
      !body.hostId ||
      !body.displayName ||
      !body.publicSpki ||
      !isValidP256Spki(body.publicSpki)
    ) {
      return jsonResponse(request, 400, { error: 'Invalid host request', code: 'INVALID_REQUEST' })
    }
    const reqRecord = rt.store.createHostLinkRequest({
      requestId: `hlr_${randomToken(16)}`,
      code: randomSixDigitCode(),
      targetGithubLogin: body.targetGithubLogin.replace(/^@/, '').trim(),
      hostId: body.hostId,
      displayName: body.displayName,
      publicSpki: body.publicSpki,
      status: 'pending',
      approvedGithubUserId: null,
      hostLinkToken: null,
      expiresAtMs: nowMs + HOST_REQUEST_TTL_MS,
      createdAtMs: nowMs
    })
    return jsonResponse(request, 200, {
      requestId: reqRecord.requestId,
      code: reqRecord.code,
      expiresAtMs: reqRecord.expiresAtMs
    })
  }

  // Approve a pending headless host request from a signed-in device
  if (
    request.method === 'POST' &&
    path.endsWith('/approve') &&
    path.startsWith('/v1/host-requests/')
  ) {
    const user = requireSessionUser(rt, request, nowMs)
    if (!user) return jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })
    const requestId = decodeURIComponent(
      path.slice('/v1/host-requests/'.length, path.length - '/approve'.length)
    )
    const body = (await request.json().catch(() => ({}))) as { code?: string }
    if (!body.code) {
      return jsonResponse(request, 400, { error: 'Missing 6-digit code', code: 'CODE_REQUIRED' })
    }
    const reqRecord = rt.store.getHostLinkRequest(requestId)
    if (!reqRecord || reqRecord.targetGithubLogin !== user.githubLogin.toLowerCase()) {
      return jsonResponse(request, 404, { error: 'Request not found', code: 'NOT_FOUND' })
    }
    const hostLinkToken = `thl_${randomToken(32)}`
    const hostLinkTokenHash = await sha256B64Url(hostLinkToken)
    try {
      rt.store.linkHostWithCapacity({
        hostId: reqRecord.hostId,
        githubUserId: user.githubUserId,
        displayName: reqRecord.displayName,
        publicSpki: reqRecord.publicSpki,
        hostLinkTokenHash,
        e2eeOnly: false,
        routes: [],
        repos: [],
        nowMs,
        defaultMaxHosts: rt.config.defaultMaxHosts
      })
      const approved = rt.store.approveHostLinkRequest(
        requestId,
        body.code,
        user.githubUserId,
        hostLinkToken,
        nowMs
      )
      if (!approved) {
        rt.store.removeHost(reqRecord.hostId, user.githubUserId)
        return jsonResponse(request, 400, { error: 'Code does not match', code: 'CODE_INVALID' })
      }
      return jsonResponse(request, 200, { ok: true, hostId: reqRecord.hostId })
    } catch (err) {
      if (err instanceof HostLimitExceededError) {
        return jsonResponse(request, 403, {
          error: err.message,
          code: err.code,
          details: { plan: err.plan, maxHosts: err.maxHosts, activeHosts: err.activeHosts }
        })
      }
      throw err
    }
  }

  // Headless host polls its request status and claims its one-time hostLinkToken
  if (request.method === 'GET' && path.startsWith('/v1/host-requests/')) {
    const requestId = decodeURIComponent(path.slice('/v1/host-requests/'.length))
    const reqRecord = rt.store.getHostLinkRequest(requestId)
    if (!reqRecord) return jsonResponse(request, 404, { error: 'Not found', code: 'NOT_FOUND' })
    if (
      reqRecord.status === 'approved' &&
      reqRecord.hostLinkToken &&
      reqRecord.approvedGithubUserId
    ) {
      const user = rt.store.getUser(reqRecord.approvedGithubUserId)
      const token = reqRecord.hostLinkToken
      rt.store.markHostLinkRequestClaimed(requestId)
      return jsonResponse(request, 200, {
        status: 'approved',
        hostId: reqRecord.hostId,
        hostLinkToken: token,
        issuerPublicSpki: rt.issuerPublicSpki,
        githubUserId: reqRecord.approvedGithubUserId,
        githubLogin: user?.githubLogin ?? reqRecord.targetGithubLogin
      })
    }
    return jsonResponse(request, 200, { status: reqRecord.status })
  }

  // List accessible GitHub repositories for the signed-in user
  if (request.method === 'GET' && path === '/v1/github/repos') {
    const user = requireSessionUser(rt, request, nowMs)
    if (!user) return jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })
    const repos = await listUserGithubRepos(user, rt.config, rt.fetchImpl)
    return jsonResponse(request, 200, { login: user.githubLogin, repos })
  }

  // Mint a 1-hour single-repository clone token for automatic repo setup
  if (request.method === 'POST' && path === '/v1/github/repo-token') {
    const user = requireSessionUser(rt, request, nowMs)
    if (!user) return jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })
    const body = (await request.json().catch(() => ({}))) as { repoFullName?: string }
    if (!body.repoFullName) {
      return jsonResponse(request, 400, { error: 'Missing repoFullName', code: 'INVALID_REQUEST' })
    }
    try {
      const minted = await mintEphemeralRepoCloneToken(
        user,
        body.repoFullName,
        rt.config,
        nowMs,
        rt.fetchImpl
      )
      return jsonResponse(request, 200, minted)
    } catch (err) {
      return jsonResponse(request, 403, {
        error: err instanceof Error ? err.message : 'Repository inaccessible',
        code: 'REPO_TOKEN_DENIED'
      })
    }
  }

  // Polar.sh / Stripe Billing Webhook for Free -> Pro / Team plan upgrades
  if (request.method === 'POST' && path === '/v1/webhooks/billing') {
    if (!rt.config.billingWebhookSecret) {
      return jsonResponse(request, 501, {
        error: 'Billing webhook secret not configured',
        code: 'BILLING_NOT_CONFIGURED'
      })
    }
    const rawBody = await request.text()
    const sig = request.headers.get('X-Billing-Signature') ?? ''
    const valid = await verifyHmacSha256Hex(rt.config.billingWebhookSecret, rawBody, sig)
    if (!valid) {
      return jsonResponse(request, 401, {
        error: 'Invalid billing webhook signature',
        code: 'WEBHOOK_SIGNATURE_INVALID'
      })
    }
    const payload = JSON.parse(rawBody) as {
      githubUserId: number
      plan: PlanTier
      overrideMaxHosts?: number | null
      billingCustomerId?: string | null
    }
    const maxHosts =
      payload.plan === 'team'
        ? rt.config.teamMaxHosts
        : payload.plan === 'pro'
          ? rt.config.proMaxHosts
          : rt.config.defaultMaxHosts
    const entitlement = rt.store.setEntitlement({
      githubUserId: payload.githubUserId,
      plan: payload.plan,
      maxHosts,
      overrideMaxHosts: payload.overrideMaxHosts ?? null,
      billingCustomerId: payload.billingCustomerId ?? null,
      nowMs
    })
    return jsonResponse(request, 200, { ok: true, entitlement })
  }

  return jsonResponse(request, 404, { error: 'Not found', code: 'NOT_FOUND' })
}
