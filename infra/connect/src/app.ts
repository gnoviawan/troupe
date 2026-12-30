import {
  handleApproveHostRequest,
  handleCreateHostRequest,
  handleGetHostRequest,
  handleHostDelete,
  handleHostHeartbeat,
  handleHostLink
} from './app-hosts'
import {
  decryptSecretAtRest,
  encryptSecretAtRest,
  generateP256KeyPair,
  KeyedMutex,
  parseAndVerifyDpopHeader,
  randomToken,
  sha256B64Url,
  signEnrollmentGrant,
  signP256Transcript,
  verifyHmacSha256Hex,
  verifyP256Transcript
} from './crypto'
import { listUserGithubRepos, mintEphemeralRepoCloneToken } from './github'
import {
  handleLookupHostLinkCode,
  handleRedeemHostLinkCode,
  LinkCodeFailureLimiter
} from './host-link-codes'
import {
  handleBrowserPollClaim,
  handleCreateBrowserPoll,
  handleGithubOAuthCallback,
  handleGithubOAuthStart,
  handleGithubPollConfirm
} from './oauth'
import { ownerHashFor } from './owner-hash'
import { NULL_BODY_STATUSES, type RelayRoomHub } from './relay-room'
import type { ConnectStore } from './store-core'
import { upsertSignedInUser } from './telemetry'
import type { TunnelProvider } from './tunnels'
import {
  type AdvertisedRouteRecord,
  type ConnectConfig,
  type ConnectUser,
  DPOP_SKEW_MS,
  ENROLLMENT_GRANT_TTL_MS,
  HOST_ONLINE_WINDOW_MS,
  type PlanTier,
  RELAY_CONNECT_AUTH_HEADER,
  SESSION_TTL_MS
} from './types'

export interface ConnectRuntime {
  config: ConnectConfig
  store: ConnectStore
  tunnels: TunnelProvider
  relayHub: RelayRoomHub
  issuerPrivatePkcs8: string
  issuerPublicSpki: string
  atRestSecret: string
  hostLocks: KeyedMutex
  linkCodeFailures: LinkCodeFailureLimiter
  isHostRelayOnline?: (hostId: string, expectedPublicSpki?: string) => Promise<boolean> | boolean
  now?: () => number
  fetchImpl?: typeof fetch
  /** Keeps background work such as telemetry alive past the response. */
  waitUntil?: (work: Promise<unknown>) => void
}

async function isMatchingIssuerKeyPair(privatePkcs8: string, publicSpki: string): Promise<boolean> {
  try {
    const transcript = 'troupe-connect-issuer-selftest-v1'
    const sig = await signP256Transcript(privatePkcs8, transcript)
    return await verifyP256Transcript(publicSpki, transcript, sig)
  } catch {
    return false
  }
}

export async function createConnectRuntime(input: {
  config: ConnectConfig
  store: ConnectStore
  tunnels: TunnelProvider
  relayHub: RelayRoomHub
  isHostRelayOnline?: (hostId: string, expectedPublicSpki?: string) => Promise<boolean> | boolean
  now?: () => number
  fetchImpl?: typeof fetch
  waitUntil?: (work: Promise<unknown>) => void
}): Promise<ConnectRuntime> {
  const configuredSecret = input.config.tokenEncryptionSecret?.trim()
  let atRestSecret: string
  if (configuredSecret) {
    atRestSecret = configuredSecret
  } else if (input.config.allowEphemeralEncryptionKey) {
    atRestSecret = randomToken(32)
  } else {
    throw new Error(
      'TOKEN_ENCRYPTION_SECRET must be configured outside the credential database for persistent deployments'
    )
  }

  const cfgPriv = input.config.issuerPrivateKeyPkcs8?.trim() || ''
  const cfgPub = input.config.issuerPublicKeySpki?.trim() || ''
  let issuerPrivatePkcs8: string
  let issuerPublicSpki: string

  if (cfgPriv || cfgPub) {
    if (!cfgPriv || !cfgPub) {
      throw new Error(
        'ISSUER_PRIVATE_KEY_PKCS8 and ISSUER_PUBLIC_KEY_SPKI must both be configured together'
      )
    }
    if (!(await isMatchingIssuerKeyPair(cfgPriv, cfgPub))) {
      throw new Error(
        'Configured ISSUER_PRIVATE_KEY_PKCS8 and ISSUER_PUBLIC_KEY_SPKI do not form a valid matching P-256 keypair'
      )
    }
    issuerPrivatePkcs8 = cfgPriv
    issuerPublicSpki = cfgPub
  } else {
    const storedPriv = input.store.getMeta('issuer_private_pkcs8')?.trim() || ''
    const storedPub = input.store.getMeta('issuer_public_spki')?.trim() || ''
    if (storedPriv && storedPub && (await isMatchingIssuerKeyPair(storedPriv, storedPub))) {
      issuerPrivatePkcs8 = storedPriv
      issuerPublicSpki = storedPub
    } else {
      const generated = await generateP256KeyPair()
      if (!(await isMatchingIssuerKeyPair(generated.privatePkcs8, generated.publicSpki))) {
        throw new Error('Generated issuer P-256 keypair failed startup self-test')
      }
      issuerPrivatePkcs8 = generated.privatePkcs8
      issuerPublicSpki = generated.publicSpki
      input.store.transaction(() => {
        input.store.setMeta('issuer_private_pkcs8', issuerPrivatePkcs8)
        input.store.setMeta('issuer_public_spki', issuerPublicSpki)
      })
    }
  }
  return {
    ...input,
    issuerPrivatePkcs8,
    issuerPublicSpki,
    atRestSecret,
    hostLocks: new KeyedMutex(),
    linkCodeFailures: new LinkCodeFailureLimiter()
  }
}

export function atRestSecretMaterial(rt: ConnectRuntime): string {
  return rt.atRestSecret
}

export async function sessionTokenStorageId(rawToken: string): Promise<string> {
  return `sha256:${await sha256B64Url(rawToken)}`
}

export async function resolveSessionUserByToken(
  rt: Pick<ConnectRuntime, 'store'>,
  rawToken: string,
  nowMs: number
): Promise<ConnectUser | null> {
  if (!rawToken || rawToken.startsWith('sha256:')) {
    return null
  }
  const hashedId = await sessionTokenStorageId(rawToken)
  return rt.store.getUserBySession(hashedId, nowMs)
}

export function connectCorsHeaders(request: Request): Record<string, string> {
  const origin = request.headers.get('Origin')
  return {
    'Access-Control-Allow-Origin': origin || '*',
    ...(origin ? { Vary: 'Origin' } : {}),
    'Access-Control-Allow-Methods': 'GET, POST, PUT, PATCH, DELETE, OPTIONS',
    'Access-Control-Allow-Headers': `Content-Type, Authorization, ${RELAY_CONNECT_AUTH_HEADER}, X-Troupe-Poll-Secret, X-Command-Id, X-Troupe-Dpop, X-Billing-Signature, X-Device-Id, X-Device-Timestamp, X-Device-Nonce, X-Device-Signature`
  }
}

export function jsonResponse(request: Request, status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      'Content-Type': 'application/json',
      ...connectCorsHeaders(request)
    }
  })
}

export function extractBearerValue(headerVal: string | null): string | null {
  if (!headerVal) return null
  const match = headerVal.match(/^Bearer\s+(.+)$/i)
  const tok = match?.[1]?.trim()
  return tok && tok.length > 0 ? tok : null
}

export function bearerToken(request: Request): string | null {
  return extractBearerValue(request.headers.get('Authorization'))
}

export async function requireSessionUser(
  rt: ConnectRuntime,
  request: Request,
  nowMs: number
): Promise<ConnectUser | null> {
  const token = bearerToken(request)
  if (!token) return null
  return resolveSessionUserByToken(rt, token, nowMs)
}

export async function authorizeRelayHttpAccess(input: {
  store: ConnectStore
  hostId: string
  subpath: string
  connectAuthHeader: string | null
  authorizationHeader: string | null
  nowMs: number
}): Promise<
  { ok: true; hostPublicSpki: string } | { ok: false; status: number; code: string; error: string }
> {
  const host = input.store.getHost(input.hostId)
  if (!host) {
    return { ok: false, status: 404, code: 'HOST_NOT_FOUND', error: 'Host not found' }
  }
  const explicitToken = extractBearerValue(input.connectAuthHeader)
  const fallbackAuth = extractBearerValue(input.authorizationHeader)
  const token = explicitToken ?? (fallbackAuth?.startsWith('tcs_') ? fallbackAuth : null)
  if (!token) {
    return {
      ok: false,
      status: 401,
      code: 'UNAUTHORIZED',
      error: 'Troupe Connect session required for relayed HTTP access'
    }
  }
  const user = await resolveSessionUserByToken({ store: input.store }, token, input.nowMs)
  if (!user) {
    return {
      ok: false,
      status: 401,
      code: 'UNAUTHORIZED',
      error: 'Invalid or expired Troupe Connect session'
    }
  }
  if (host.githubUserId !== user.githubUserId) {
    return {
      ok: false,
      status: 403,
      code: 'FORBIDDEN',
      error: 'Host does not belong to this Troupe Connect account'
    }
  }
  if (host.e2eeOnly) {
    return {
      ok: false,
      status: 403,
      code: 'E2EE_ONLY',
      error: 'Host enforces E2EE-only mode; plaintext HTTP relay is disabled'
    }
  }
  return { ok: true, hostPublicSpki: host.publicSpki }
}

export function stripConnectRelayHeaders(request: Request): Request {
  const headers = new Headers(request.headers)
  headers.delete(RELAY_CONNECT_AUTH_HEADER)
  headers.delete('Origin')
  headers.delete('x-troupe-host-spki')
  headers.delete('x-troupe-expected-host-spki')
  const auth = extractBearerValue(headers.get('Authorization'))
  if (auth?.startsWith('tcs_')) {
    headers.delete('Authorization')
  }
  return new Request(request, { headers })
}

export async function handleConnectHttp(rt: ConnectRuntime, request: Request): Promise<Response> {
  if (request.method === 'OPTIONS') {
    return new Response(null, { status: 204, headers: connectCorsHeaders(request) })
  }

  const nowMs = rt.now ? rt.now() : Date.now()
  const url = new URL(request.url)
  const path = url.pathname

  if (request.method === 'GET' && (path === '/v1/health' || path === '/health')) {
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

  // Relay HTTP pass-through: /v1/relay/:hostId/* (owner-authenticated & sanitized)
  if (path.startsWith('/v1/relay/')) {
    const rest = path.slice('/v1/relay/'.length)
    const slash = rest.indexOf('/')
    const hostId = decodeURIComponent(slash === -1 ? rest : rest.slice(0, slash))
    const subpath = (slash === -1 ? '/' : rest.slice(slash)) + url.search
    const verdict = await authorizeRelayHttpAccess({
      store: rt.store,
      hostId,
      subpath,
      connectAuthHeader: request.headers.get(RELAY_CONNECT_AUTH_HEADER),
      authorizationHeader: request.headers.get('Authorization'),
      nowMs
    })
    if (!verdict.ok) {
      return jsonResponse(request, verdict.status, {
        success: false,
        error: verdict.error,
        code: verdict.code
      })
    }
    const sanitized = stripConnectRelayHeaders(request)
    const res = await rt.relayHub
      .room(hostId)
      .forwardHttp(sanitized, subpath, verdict.hostPublicSpki)
    const mergedHeaders = new Headers(res.headers)
    for (const [k, v] of Object.entries(connectCorsHeaders(request))) mergedHeaders.set(k, v)
    const body = NULL_BODY_STATUSES.has(res.status) ? null : res.body
    return new Response(body, { status: res.status, headers: mergedHeaders })
  }

  // Create server-minted system-browser OAuth poll session
  if (request.method === 'POST' && path === '/v1/auth/poll') {
    return handleCreateBrowserPoll(rt, nowMs, (status, body) => jsonResponse(request, status, body))
  }

  // GitHub OAuth browser redirect start
  if (request.method === 'GET' && path === '/v1/auth/github/start') {
    return handleGithubOAuthStart(rt, request, url, nowMs, (status, body) =>
      jsonResponse(request, status, body)
    )
  }

  // GitHub OAuth callback
  if (request.method === 'GET' && path === '/v1/auth/github/callback') {
    return handleGithubOAuthCallback(rt, request, url, nowMs, (status, body) =>
      jsonResponse(request, status, body)
    )
  }

  // GitHub OAuth browser poll explicit confirmation
  if (request.method === 'POST' && path === '/v1/auth/github/poll-confirm') {
    return handleGithubPollConfirm(rt, request, url, nowMs, (status, body) =>
      jsonResponse(request, status, body)
    )
  }

  // Desktop system-browser OAuth poll claim
  if (request.method === 'GET' && path.startsWith('/v1/auth/poll/')) {
    const pollId = decodeURIComponent(path.slice('/v1/auth/poll/'.length))
    return handleBrowserPollClaim(rt, request, pollId, nowMs, (status, body) =>
      jsonResponse(request, status, body)
    )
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
      const encryptedAccessToken = await encryptSecretAtRest(
        body.githubToken,
        atRestSecretMaterial(rt)
      )
      const user = upsertSignedInUser(rt, {
        githubUserId: ghUser.id,
        githubLogin: ghUser.login,
        avatarUrl: ghUser.avatar_url ?? null,
        githubAccessToken: encryptedAccessToken,
        nowMs,
        defaultMaxHosts: rt.config.defaultMaxHosts
      })
      const sessionToken = `tcs_${randomToken(32)}`
      rt.store.createSession(
        await sessionTokenStorageId(sessionToken),
        user.githubUserId,
        nowMs,
        SESSION_TTL_MS
      )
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
      const encryptedDevToken = await encryptSecretAtRest(
        `dev_tok_${login}`,
        atRestSecretMaterial(rt)
      )
      const user = upsertSignedInUser(rt, {
        githubUserId: userId,
        githubLogin: login,
        avatarUrl: null,
        githubAccessToken: encryptedDevToken,
        nowMs,
        defaultMaxHosts: rt.config.defaultMaxHosts
      })
      const sessionToken = `tcs_${randomToken(32)}`
      rt.store.createSession(
        await sessionTokenStorageId(sessionToken),
        user.githubUserId,
        nowMs,
        SESSION_TTL_MS
      )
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
    if (token && !token.startsWith('sha256:')) {
      rt.store.deleteSession(await sessionTokenStorageId(token))
    }
    return jsonResponse(request, 200, { ok: true })
  }

  if (request.method === 'GET' && path === '/v1/me') {
    const user = await requireSessionUser(rt, request, nowMs)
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
      issuerPublicSpki: rt.issuerPublicSpki,
      ownerHash: await ownerHashFor(rt.config, user.githubUserId)
    })
  }

  // Fleet list + pending headless requests
  if (request.method === 'GET' && path === '/v1/fleet') {
    const user = await requireSessionUser(rt, request, nowMs)
    if (!user) return jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })
    const entitlement = rt.store.getEntitlement(user.githubUserId, rt.config.defaultMaxHosts)
    const rawHosts = rt.store.listHostsForUser(user.githubUserId)
    const hosts = await Promise.all(
      rawHosts.map(async (h) => {
        const relayOnline = rt.isHostRelayOnline
          ? await rt.isHostRelayOnline(h.hostId, h.publicSpki)
          : rt.relayHub.isHostConnected(h.hostId, h.publicSpki)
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
    )
    const pendingRequests = rt.store
      .listPendingRequestsForLogin(user.githubLogin, nowMs, user.githubUserId)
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
    const user = await requireSessionUser(rt, request, nowMs)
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

  // Host registration, heartbeat, unlink, and headless verification flows
  if (request.method === 'POST' && path === '/v1/hosts/link') {
    return handleHostLink(rt, request, nowMs)
  }
  if (request.method === 'POST' && path === '/v1/hosts/heartbeat') {
    return handleHostHeartbeat(rt, request, nowMs)
  }
  if (request.method === 'DELETE' && path.startsWith('/v1/hosts/')) {
    const hostId = decodeURIComponent(path.slice('/v1/hosts/'.length))
    return handleHostDelete(rt, request, hostId, nowMs)
  }
  if (request.method === 'POST' && path === '/v1/host-requests') {
    return handleCreateHostRequest(rt, request, nowMs)
  }
  // One-click link codes travel in the body so they never land in a request URL.
  if (request.method === 'POST' && path === '/v1/host-link-codes/lookup') {
    return handleLookupHostLinkCode(rt, request, nowMs)
  }
  if (request.method === 'POST' && path === '/v1/host-link-codes/redeem') {
    return handleRedeemHostLinkCode(rt, request, nowMs)
  }
  if (
    request.method === 'POST' &&
    path.endsWith('/approve') &&
    path.startsWith('/v1/host-requests/')
  ) {
    const requestId = decodeURIComponent(
      path.slice('/v1/host-requests/'.length, path.length - '/approve'.length)
    )
    return handleApproveHostRequest(rt, request, requestId, nowMs)
  }
  if (request.method === 'GET' && path.startsWith('/v1/host-requests/')) {
    const requestId = decodeURIComponent(path.slice('/v1/host-requests/'.length))
    return handleGetHostRequest(rt, request, requestId)
  }

  // List accessible GitHub repositories for the signed-in user
  if (request.method === 'GET' && path === '/v1/github/repos') {
    const user = await requireSessionUser(rt, request, nowMs)
    if (!user) return jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })
    const decryptedUser: ConnectUser = {
      ...user,
      githubAccessToken: await decryptSecretAtRest(user.githubAccessToken, atRestSecretMaterial(rt))
    }
    const repos = await listUserGithubRepos(decryptedUser, rt.config, rt.fetchImpl)
    return jsonResponse(request, 200, { login: user.githubLogin, repos })
  }

  // Mint a 1-hour single-repository clone token for automatic repo setup
  if (request.method === 'POST' && path === '/v1/github/repo-token') {
    const user = await requireSessionUser(rt, request, nowMs)
    if (!user) return jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })
    const body = (await request.json().catch(() => ({}))) as { repoFullName?: string }
    if (!body.repoFullName) {
      return jsonResponse(request, 400, { error: 'Missing repoFullName', code: 'INVALID_REQUEST' })
    }
    try {
      const decryptedUser: ConnectUser = {
        ...user,
        githubAccessToken: await decryptSecretAtRest(
          user.githubAccessToken,
          atRestSecretMaterial(rt)
        )
      }
      const minted = await mintEphemeralRepoCloneToken(
        decryptedUser,
        body.repoFullName,
        rt.config,
        nowMs,
        rt.fetchImpl
      )
      return jsonResponse(request, 200, minted)
    } catch (err) {
      const code =
        typeof (err as { code?: unknown })?.code === 'string'
          ? (err as { code: string }).code
          : 'REPO_TOKEN_DENIED'
      return jsonResponse(request, 403, {
        error: err instanceof Error ? err.message : 'Repository inaccessible',
        code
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
