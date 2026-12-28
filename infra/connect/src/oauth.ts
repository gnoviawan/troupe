import type { ConnectRuntime } from './app'
import {
  atRestSecretMaterial,
  connectCorsHeaders,
  resolveSessionUserByToken,
  sessionTokenStorageId
} from './app'
import { decryptSecretAtRest, encryptSecretAtRest, randomToken, sha256B64Url } from './crypto'
import { upsertSignedInUser } from './telemetry'
import { SESSION_TTL_MS } from './types'

const BROWSER_POLL_TTL_MS = 10 * 60 * 1000
const OAUTH_TX_TTL_MS = 10 * 60 * 1000
const OAUTH_NONCE_COOKIE = '__troupe_oauth_nonce'
const POLL_CONFIRM_COOKIE = '__troupe_poll_confirm'

function isLoopbackHostname(hostname: string): boolean {
  const h = hostname.toLowerCase()
  return h === 'localhost' || h === '127.0.0.1' || h === '[::1]'
}

function hasSafeRedirectPath(rawCandidate: string, parsed: URL): boolean {
  if (rawCandidate.includes('\\')) return false
  if (parsed.username || parsed.password) return false
  if (!parsed.pathname.startsWith('/') || parsed.pathname.startsWith('//')) return false
  return true
}

export function isAllowedOAuthRedirect(
  candidate: string,
  appPublicUrl: string,
  enableDevAuth = false
): boolean {
  try {
    const parsed = new URL(candidate)
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return false
    if (parsed.origin === 'null') return false
    if (!hasSafeRedirectPath(candidate, parsed)) return false

    let appIsLoopback = false
    if (appPublicUrl) {
      try {
        const expected = new URL(appPublicUrl)
        if (
          (expected.protocol === 'http:' || expected.protocol === 'https:') &&
          expected.origin !== 'null'
        ) {
          appIsLoopback = isLoopbackHostname(expected.hostname)
          if (parsed.origin === expected.origin) {
            const basePath = expected.pathname.replace(/\/+$/, '')
            if (
              !basePath ||
              parsed.pathname === basePath ||
              parsed.pathname.startsWith(`${basePath}/`)
            ) {
              return true
            }
          }
        }
      } catch {
        // ignore invalid appPublicUrl
      }
    }

    if (
      (enableDevAuth || appIsLoopback) &&
      parsed.protocol === 'http:' &&
      isLoopbackHostname(parsed.hostname)
    ) {
      return true
    }

    return false
  } catch {
    return false
  }
}

function escapeHtml(text: string): string {
  return text
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;')
}

function isHttpsContext(url: URL, connectPublicUrl: string): boolean {
  return url.protocol === 'https:' || connectPublicUrl.startsWith('https://')
}

function parseCookie(cookieHeader: string | null, name: string): string | null {
  if (!cookieHeader) return null
  for (const part of cookieHeader.split(';')) {
    const trimmed = part.trim()
    const eq = trimmed.indexOf('=')
    if (eq === -1) continue
    const k = trimmed.slice(0, eq).trim()
    if (k === name) {
      const val = trimmed.slice(eq + 1).trim()
      return val.length > 0 ? val : null
    }
  }
  return null
}

function formatOAuthNonceCookie(nonce: string, isHttps: boolean, maxAgeSec: number): string {
  return `${OAUTH_NONCE_COOKIE}=${nonce}; HttpOnly; SameSite=Lax; Path=/v1/auth/github${isHttps ? '; Secure' : ''}; Max-Age=${maxAgeSec}`
}

function formatPollConfirmCookie(nonce: string, isHttps: boolean, maxAgeSec: number): string {
  return `${POLL_CONFIRM_COOKIE}=${nonce}; HttpOnly; SameSite=Strict; Path=/v1/auth/github/poll-confirm${isHttps ? '; Secure' : ''}; Max-Age=${maxAgeSec}`
}

function renderHtmlCard(title: string, headingHtml: string, bodyHtml: string): string {
  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1" />
  <title>${escapeHtml(title)}</title>
  <style>
    body {
      margin: 0;
      min-height: 100vh;
      display: flex;
      align-items: center;
      justify-content: center;
      background: #0b0b0d;
      color: #f4f4f6;
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
      padding: 24px;
    }
    .card {
      max-width: 420px;
      width: 100%;
      background: #141418;
      border: 1px solid #27272f;
      border-radius: 12px;
      padding: 24px;
    }
    .dot {
      display: inline-block;
      width: 8px;
      height: 8px;
      border-radius: 50%;
      background: #22c55e;
      margin-right: 8px;
    }
    h1 { font-size: 16px; margin: 0 0 8px; font-weight: 600; }
    p { font-size: 13px; line-height: 1.5; color: #a1a1aa; margin: 0 0 16px; }
    .actions { display: flex; gap: 10px; }
    button, a.btn {
      display: inline-block;
      font-size: 13px;
      font-weight: 500;
      color: #f4f4f6;
      background: #27272f;
      border: 1px solid #3f3f46;
      text-decoration: none;
      padding: 8px 14px;
      border-radius: 6px;
      cursor: pointer;
    }
    button.primary {
      background: #2563eb;
      border-color: #3b82f6;
    }
  </style>
</head>
<body>
  <div class="card">
    <h1>${headingHtml}</h1>
    ${bodyHtml}
  </div>
</body>
</html>`
}

function browserPollConfirmHtml(githubLogin: string, pollId: string, confirmToken: string): string {
  const safeLogin = escapeHtml(githubLogin)
  const safePollId = escapeHtml(pollId)
  const safeToken = escapeHtml(confirmToken)
  return renderHtmlCard(
    'Authorize Troupe Connect',
    `Authorize Troupe as @${safeLogin}?`,
    `<p>Confirm only if you just started signing in from the Troupe app on your device.</p>
    <form method="POST" action="/v1/auth/github/poll-confirm">
      <input type="hidden" name="poll_id" value="${safePollId}" />
      <input type="hidden" name="confirm_token" value="${safeToken}" />
      <div class="actions">
        <button type="submit" name="decision" value="approve" class="primary">Authorize</button>
        <button type="submit" name="decision" value="cancel">Cancel</button>
      </div>
    </form>`
  )
}

function browserPollCompleteHtml(appPublicUrl: string): string {
  const safeApp = escapeHtml(appPublicUrl)
  return renderHtmlCard(
    'Signed in to Troupe Connect',
    '<span class="dot"></span>Signed in to Troupe Connect',
    `<p>Signed in to Troupe Connect — you may close this tab and return to Troupe.</p>
    <a class="btn" href="${safeApp}">Open Troupe Web</a>`
  )
}

function browserPollCancelledHtml(): string {
  return renderHtmlCard(
    'Sign-in cancelled',
    'Sign-in cancelled',
    '<p>This Troupe Connect sign-in request was cancelled. You may close this browser tab.</p>'
  )
}

export async function handleCreateBrowserPoll(
  rt: ConnectRuntime,
  nowMs: number,
  jsonReply: (status: number, body: unknown) => Response
): Promise<Response> {
  const pollId = randomToken(24)
  const pollSecret = randomToken(32)
  const startTicket = randomToken(32)
  const expiresAtMs = nowMs + BROWSER_POLL_TTL_MS

  const [claimSecretHash, startTicketHash] = await Promise.all([
    sha256B64Url(pollSecret),
    sha256B64Url(startTicket)
  ])

  rt.store.createBrowserPoll({
    pollId,
    claimSecretHash,
    startTicketHash,
    expiresAtMs,
    nowMs
  })

  return jsonReply(200, {
    pollId,
    pollSecret,
    startTicket,
    expiresAtMs
  })
}

export async function handleGithubOAuthStart(
  rt: ConnectRuntime,
  request: Request,
  url: URL,
  nowMs: number,
  jsonError: (status: number, body: unknown) => Response
): Promise<Response> {
  if (url.searchParams.has('browser_poll')) {
    return jsonError(400, {
      error: 'Caller-chosen browser_poll is not supported; use POST /v1/auth/poll and poll_ticket',
      code: 'INVALID_BROWSER_POLL'
    })
  }

  if (!rt.config.githubClientId && !rt.config.enableDevAuth) {
    return jsonError(400, {
      error: 'GitHub OAuth client ID not configured on this Connect server',
      code: 'GITHUB_OAUTH_NOT_CONFIGURED'
    })
  }

  let pollId: string | null = null
  if (url.searchParams.has('poll_ticket')) {
    const rawTicket = url.searchParams.get('poll_ticket')?.trim() ?? ''
    if (!rawTicket) {
      return jsonError(400, {
        error: 'Invalid or expired poll_ticket',
        code: 'INVALID_BROWSER_POLL'
      })
    }
    const ticketHash = await sha256B64Url(rawTicket)
    const consumedPollId = rt.store.consumeBrowserPollStartTicket(ticketHash, nowMs)
    if (!consumedPollId) {
      return jsonError(400, {
        error: 'Invalid or expired poll_ticket',
        code: 'INVALID_BROWSER_POLL'
      })
    }
    pollId = consumedPollId
  }

  const rawRedirect = url.searchParams.get('redirect_uri') || rt.config.appPublicUrl
  const redirectBack = isAllowedOAuthRedirect(
    rawRedirect,
    rt.config.appPublicUrl,
    Boolean(rt.config.enableDevAuth)
  )
    ? rawRedirect
    : rt.config.appPublicUrl

  const stateId = randomToken(24)
  const browserNonce = randomToken(24)
  const browserNonceHash = await sha256B64Url(browserNonce)

  rt.store.createOAuthTransaction({
    stateId,
    browserNonceHash,
    redirectBack,
    pollId,
    expiresAtMs: nowMs + OAUTH_TX_TTL_MS,
    nowMs
  })

  const isHttps = isHttpsContext(url, rt.config.connectPublicUrl)
  const setCookie = formatOAuthNonceCookie(browserNonce, isHttps, 600)

  let targetLocation: string
  if (rt.config.githubClientId) {
    const ghUrl = new URL('https://github.com/login/oauth/authorize')
    ghUrl.searchParams.set('client_id', rt.config.githubClientId)
    ghUrl.searchParams.set('scope', 'read:user repo')
    ghUrl.searchParams.set('state', stateId)
    ghUrl.searchParams.set('redirect_uri', `${rt.config.connectPublicUrl}/v1/auth/github/callback`)
    targetLocation = ghUrl.toString()
  } else {
    const devLogin = url.searchParams.get('dev_login')?.trim() || 'gnoviawan'
    const devCallback = new URL(`${rt.config.connectPublicUrl}/v1/auth/github/callback`)
    devCallback.searchParams.set('code', `dev:${devLogin}`)
    devCallback.searchParams.set('state', stateId)
    targetLocation = devCallback.toString()
  }

  const headers = new Headers(connectCorsHeaders(request))
  headers.set('Location', targetLocation)
  headers.append('Set-Cookie', setCookie)
  return new Response(null, { status: 302, headers })
}

export async function handleGithubOAuthCallback(
  rt: ConnectRuntime,
  request: Request,
  url: URL,
  nowMs: number,
  jsonError: (status: number, body: unknown) => Response
): Promise<Response> {
  const stateId = url.searchParams.get('state')?.trim() ?? ''
  const cookieNonce = parseCookie(request.headers.get('Cookie'), OAUTH_NONCE_COOKIE)
  if (!stateId || !cookieNonce) {
    return jsonError(400, {
      error: 'Invalid or expired OAuth state',
      code: 'OAUTH_STATE_INVALID'
    })
  }

  const tx = rt.store.consumeOAuthTransaction(stateId, nowMs)
  const cookieNonceHash = await sha256B64Url(cookieNonce)
  if (!tx || tx.expiresAtMs < nowMs || cookieNonceHash !== tx.browserNonceHash) {
    return jsonError(400, {
      error: 'Invalid or expired OAuth state',
      code: 'OAUTH_STATE_INVALID'
    })
  }

  const isHttps = isHttpsContext(url, rt.config.connectPublicUrl)
  const clearNonceCookie = formatOAuthNonceCookie('', isHttps, 0)
  const jsonErrorClearingCookie = (status: number, body: unknown): Response => {
    const base = jsonError(status, body)
    const headers = new Headers(base.headers)
    headers.append('Set-Cookie', clearNonceCookie)
    return new Response(base.body, { status: base.status, headers })
  }

  const code = url.searchParams.get('code')?.trim() ?? ''
  if (!code) {
    return jsonErrorClearingCookie(400, { error: 'Missing OAuth code', code: 'OAUTH_FAILED' })
  }

  let ghUser: { id: number; login: string; avatar_url?: string }
  let accessToken: string

  if (rt.config.githubClientId) {
    if (!rt.config.githubClientSecret) {
      return jsonErrorClearingCookie(400, {
        error: 'GitHub OAuth secret not configured',
        code: 'OAUTH_FAILED'
      })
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
    const tokData = (await tokRes.json().catch(() => ({}))) as { access_token?: string }
    if (!tokRes.ok || !tokData.access_token) {
      return jsonErrorClearingCookie(401, {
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
    if (!userRes.ok) {
      return jsonErrorClearingCookie(401, {
        error: 'GitHub user profile fetch failed',
        code: 'OAUTH_FAILED'
      })
    }
    ghUser = (await userRes.json()) as { id: number; login: string; avatar_url?: string }
    accessToken = tokData.access_token
  } else if (rt.config.enableDevAuth && code.startsWith('dev:')) {
    const devLogin = code.slice('dev:'.length).trim() || 'gnoviawan'
    ghUser = { id: 72639723, login: devLogin }
    accessToken = `dev_tok_${devLogin}`
  } else {
    return jsonErrorClearingCookie(400, {
      error: 'GitHub OAuth is not configured',
      code: 'OAUTH_FAILED'
    })
  }

  const encryptedAccessToken = await encryptSecretAtRest(accessToken, atRestSecretMaterial(rt))
  upsertSignedInUser(rt, {
    githubUserId: ghUser.id,
    githubLogin: ghUser.login,
    avatarUrl: ghUser.avatar_url ?? null,
    githubAccessToken: encryptedAccessToken,
    nowMs,
    defaultMaxHosts: rt.config.defaultMaxHosts
  })
  const sessionToken = `tcs_${randomToken(32)}`
  const sessionId = await sessionTokenStorageId(sessionToken)
  rt.store.createSession(sessionId, ghUser.id, nowMs, SESSION_TTL_MS)

  if (tx.pollId) {
    const encryptedSession = await encryptSecretAtRest(sessionToken, atRestSecretMaterial(rt))
    if (!encryptedSession) {
      rt.store.deleteSession(sessionId)
      return jsonErrorClearingCookie(500, {
        error: 'Failed to encrypt browser poll session',
        code: 'OAUTH_FAILED'
      })
    }
    const confirmToken = randomToken(24)
    const confirmCookieNonce = randomToken(24)
    const [confirmTokenHash, confirmNonceHash] = await Promise.all([
      sha256B64Url(confirmToken),
      sha256B64Url(confirmCookieNonce)
    ])
    const staged = rt.store.stageBrowserPollConfirmation({
      pollId: tx.pollId,
      encryptedSession,
      confirmTokenHash,
      confirmNonceHash,
      nowMs
    })
    if (!staged) {
      rt.store.deleteSession(sessionId)
      return jsonErrorClearingCookie(410, {
        error: 'Sign-in session expired or was cancelled. Please try again.',
        code: 'POLL_EXPIRED'
      })
    }

    const headers = new Headers({
      'Content-Type': 'text/html; charset=utf-8'
    })
    headers.append('Set-Cookie', clearNonceCookie)
    headers.append('Set-Cookie', formatPollConfirmCookie(confirmCookieNonce, isHttps, 300))
    return new Response(browserPollConfirmHtml(ghUser.login, tx.pollId, confirmToken), {
      status: 200,
      headers
    })
  }

  const safeRedirect = isAllowedOAuthRedirect(
    tx.redirectBack,
    rt.config.appPublicUrl,
    Boolean(rt.config.enableDevAuth)
  )
    ? tx.redirectBack
    : rt.config.appPublicUrl
  const dest = new URL(safeRedirect)
  dest.hash = `connect_session=${encodeURIComponent(sessionToken)}&connect_url=${encodeURIComponent(rt.config.connectPublicUrl)}`

  const headers = new Headers()
  headers.set('Location', dest.toString())
  headers.append('Set-Cookie', clearNonceCookie)
  return new Response(null, { status: 302, headers })
}

export async function handleGithubPollConfirm(
  rt: ConnectRuntime,
  request: Request,
  url: URL,
  nowMs: number,
  jsonError: (status: number, body: unknown) => Response
): Promise<Response> {
  const isHttps = isHttpsContext(url, rt.config.connectPublicUrl)
  const clearConfirmCookie = formatPollConfirmCookie('', isHttps, 0)

  let pollId = ''
  let confirmToken = ''
  let decision = ''

  const contentType = request.headers.get('Content-Type')?.toLowerCase() ?? ''
  if (contentType.includes('application/json')) {
    const body = (await request.json().catch(() => ({}))) as {
      pollId?: string
      poll_id?: string
      confirmToken?: string
      confirm_token?: string
      decision?: string
    }
    pollId = (body.pollId ?? body.poll_id ?? '').trim()
    confirmToken = (body.confirmToken ?? body.confirm_token ?? '').trim()
    decision = (body.decision ?? '').trim()
  } else {
    const params = new URLSearchParams(await request.text())
    pollId = (params.get('poll_id') ?? params.get('pollId') ?? '').trim()
    confirmToken = (params.get('confirm_token') ?? params.get('confirmToken') ?? '').trim()
    decision = (params.get('decision') ?? '').trim()
  }

  const cookieNonce = parseCookie(request.headers.get('Cookie'), POLL_CONFIRM_COOKIE)
  if (
    !pollId ||
    !confirmToken ||
    !cookieNonce ||
    (decision !== '' && decision !== 'approve' && decision !== 'cancel')
  ) {
    const base = jsonError(400, {
      error: 'Invalid or expired confirmation request',
      code: 'POLL_CONFIRM_INVALID'
    })
    const headers = new Headers(base.headers)
    headers.append('Set-Cookie', clearConfirmCookie)
    return new Response(base.body, { status: base.status, headers })
  }

  const [confirmTokenHash, confirmNonceHash] = await Promise.all([
    sha256B64Url(confirmToken),
    sha256B64Url(cookieNonce)
  ])
  const approve = decision !== 'cancel'
  const result = rt.store.completeBrowserPollConfirmation({
    pollId,
    confirmTokenHash,
    confirmNonceHash,
    approve,
    nowMs
  })

  if (!result.ok) {
    const base = jsonError(400, {
      error: 'Invalid or expired confirmation request',
      code: 'POLL_CONFIRM_INVALID'
    })
    const headers = new Headers(base.headers)
    headers.append('Set-Cookie', clearConfirmCookie)
    return new Response(base.body, { status: base.status, headers })
  }

  if (result.status === 'cancelled' && result.cancelledEncryptedSession) {
    const cancelledRaw = await decryptSecretAtRest(
      result.cancelledEncryptedSession,
      atRestSecretMaterial(rt)
    ).catch(() => null)
    if (cancelledRaw) {
      rt.store.deleteSession(await sessionTokenStorageId(cancelledRaw))
    }
  }

  const headers = new Headers({
    'Content-Type': 'text/html; charset=utf-8'
  })
  headers.append('Set-Cookie', clearConfirmCookie)

  if (result.status === 'cancelled') {
    return new Response(browserPollCancelledHtml(), { status: 200, headers })
  }

  return new Response(browserPollCompleteHtml(rt.config.appPublicUrl), {
    status: 200,
    headers
  })
}

export async function handleBrowserPollClaim(
  rt: ConnectRuntime,
  request: Request,
  pollId: string,
  nowMs: number,
  jsonReply: (status: number, body: unknown) => Response
): Promise<Response> {
  const secret = request.headers.get('X-Troupe-Poll-Secret')?.trim() ?? ''
  if (!secret) {
    return jsonReply(401, {
      error: 'Missing or invalid poll secret',
      code: 'POLL_SECRET_INVALID'
    })
  }

  const row = rt.store.getBrowserPoll(pollId)
  if (!row) {
    return jsonReply(410, {
      status: 'failed',
      code: 'POLL_EXPIRED',
      error: 'Sign-in session expired or was cancelled. Please try again.'
    })
  }

  const secretHash = await sha256B64Url(secret)
  if (secretHash !== row.claimSecretHash) {
    return jsonReply(401, {
      error: 'Missing or invalid poll secret',
      code: 'POLL_SECRET_INVALID'
    })
  }

  if (row.expiresAtMs < nowMs || row.status === 'cancelled') {
    rt.store.deleteBrowserPoll(pollId)
    return jsonReply(410, {
      status: 'failed',
      code: 'POLL_EXPIRED',
      error: 'Sign-in session expired or was cancelled. Please try again.'
    })
  }

  if (row.status === 'pending' || row.status === 'awaiting_confirm') {
    return jsonReply(200, { status: 'pending' })
  }

  const claimedStored = rt.store.consumeCompletedBrowserPoll(pollId, secretHash, nowMs)
  if (!claimedStored) {
    return jsonReply(410, {
      status: 'failed',
      code: 'POLL_EXPIRED',
      error: 'Sign-in session expired or was cancelled. Please try again.'
    })
  }

  const sessionToken = await decryptSecretAtRest(claimedStored, atRestSecretMaterial(rt)).catch(
    () => null
  )
  const user = sessionToken ? await resolveSessionUserByToken(rt, sessionToken, nowMs) : null
  if (!sessionToken || !user) {
    return jsonReply(410, {
      status: 'failed',
      code: 'POLL_SESSION_UNUSABLE',
      error: 'Sign-in session could not be completed. Please try again.'
    })
  }

  const entitlement = rt.store.getEntitlement(user.githubUserId, rt.config.defaultMaxHosts)
  return jsonReply(200, {
    status: 'authenticated',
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
