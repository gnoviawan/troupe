import type { ConnectRuntime } from './app'
import { atRestSecretMaterial, resolveSessionUserByToken, sessionTokenStorageId } from './app'
import { decryptSecretAtRest, encryptSecretAtRest, randomToken } from './crypto'
import { SESSION_TTL_MS } from './types'

const BROWSER_POLL_TTL_MS = 5 * 60 * 1000

export function isAllowedOAuthRedirect(candidate: string, appPublicUrl: string): boolean {
  try {
    const parsed = new URL(candidate)
    if (appPublicUrl) {
      try {
        const expected = new URL(appPublicUrl)
        if (parsed.origin === expected.origin) return true
      } catch {
        // ignore invalid appPublicUrl
      }
    }
    const host = parsed.hostname.toLowerCase()
    if (
      (parsed.protocol === 'https:' &&
        (host === 'usetroupe.dev' ||
          host.endsWith('.usetroupe.dev') ||
          host.endsWith('.gnoviawan.workers.dev'))) ||
      host === 'localhost' ||
      host === '127.0.0.1' ||
      host === 'tauri.localhost'
    ) {
      return true
    }
    if (parsed.protocol === 'tauri:' && host === 'localhost') {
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
}

function browserPollCompleteHtml(githubLogin: string, appPublicUrl: string): string {
  const safeLogin = escapeHtml(githubLogin)
  const safeApp = escapeHtml(appPublicUrl)
  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1" />
  <title>Signed in to Troupe Connect</title>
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
      max-width: 400px;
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
    a {
      display: inline-block;
      font-size: 13px;
      color: #f4f4f6;
      background: #27272f;
      text-decoration: none;
      padding: 8px 14px;
      border-radius: 6px;
    }
  </style>
</head>
<body>
  <div class="card">
    <h1><span class="dot"></span>Signed in as @${safeLogin}</h1>
    <p>Your Troupe app is now connected. You can close this browser tab and return to Troupe.</p>
    <a href="${safeApp}">Open Troupe Web</a>
  </div>
</body>
</html>`
}

export function handleGithubOAuthStart(
  rt: ConnectRuntime,
  url: URL,
  jsonError: (status: number, body: unknown) => Response
): Response {
  if (!rt.config.githubClientId) {
    return jsonError(400, {
      error: 'GitHub OAuth client ID not configured on this Connect server',
      code: 'GITHUB_OAUTH_NOT_CONFIGURED'
    })
  }
  const rawRedirect = url.searchParams.get('redirect_uri') || rt.config.appPublicUrl
  const redirectBack = isAllowedOAuthRedirect(rawRedirect, rt.config.appPublicUrl)
    ? rawRedirect
    : rt.config.appPublicUrl
  const browserPoll = url.searchParams.get('browser_poll')?.trim() || undefined
  const state = btoa(
    JSON.stringify({
      redirectBack,
      ...(browserPoll ? { browserPoll } : {}),
      nonce: randomToken(12)
    })
  )
  const ghUrl = new URL('https://github.com/login/oauth/authorize')
  ghUrl.searchParams.set('client_id', rt.config.githubClientId)
  ghUrl.searchParams.set('scope', 'read:user repo')
  ghUrl.searchParams.set('state', state)
  ghUrl.searchParams.set('redirect_uri', `${rt.config.connectPublicUrl}/v1/auth/github/callback`)
  return Response.redirect(ghUrl.toString(), 302)
}

export async function handleGithubOAuthCallback(
  rt: ConnectRuntime,
  url: URL,
  nowMs: number,
  jsonError: (status: number, body: unknown) => Response
): Promise<Response> {
  const code = url.searchParams.get('code')
  const stateRaw = url.searchParams.get('state')
  if (!code || !rt.config.githubClientId || !rt.config.githubClientSecret) {
    return jsonError(400, { error: 'Missing OAuth code', code: 'OAUTH_FAILED' })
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
    return jsonError(401, {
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
    return jsonError(401, { error: 'GitHub user profile fetch failed', code: 'OAUTH_FAILED' })
  }
  const ghUser = (await userRes.json()) as { id: number; login: string; avatar_url?: string }
  const encryptedAccessToken = await encryptSecretAtRest(
    tokData.access_token,
    atRestSecretMaterial(rt)
  )
  rt.store.upsertUser({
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

  let redirectBack = rt.config.appPublicUrl
  let browserPoll: string | undefined
  if (stateRaw) {
    try {
      const parsed = JSON.parse(atob(stateRaw)) as {
        redirectBack?: string
        browserPoll?: string
      }
      if (
        parsed.redirectBack &&
        isAllowedOAuthRedirect(parsed.redirectBack, rt.config.appPublicUrl)
      ) {
        redirectBack = parsed.redirectBack
      }
      if (
        typeof parsed.browserPoll === 'string' &&
        parsed.browserPoll.length >= 16 &&
        parsed.browserPoll.length <= 128
      ) {
        browserPoll = parsed.browserPoll
      }
    } catch {
      // ignore malformed state
    }
  }

  if (browserPoll) {
    const encryptedPollToken =
      (await encryptSecretAtRest(sessionToken, atRestSecretMaterial(rt))) ?? sessionToken
    rt.store.saveBrowserPollSession(browserPoll, encryptedPollToken, nowMs + BROWSER_POLL_TTL_MS)
    return new Response(browserPollCompleteHtml(ghUser.login, rt.config.appPublicUrl), {
      status: 200,
      headers: { 'Content-Type': 'text/html; charset=utf-8' }
    })
  }

  const dest = new URL(redirectBack)
  dest.hash = `connect_session=${encodeURIComponent(sessionToken)}&connect_url=${encodeURIComponent(rt.config.connectPublicUrl)}`
  return Response.redirect(dest.toString(), 302)
}

export async function handleBrowserPollClaim(
  rt: ConnectRuntime,
  pollId: string,
  nowMs: number,
  jsonReply: (status: number, body: unknown) => Response
): Promise<Response> {
  const claimedStored = rt.store.claimBrowserPollSession(pollId, nowMs)
  if (!claimedStored) {
    return jsonReply(200, { status: 'pending' })
  }
  const sessionToken = await decryptSecretAtRest(claimedStored, atRestSecretMaterial(rt)).catch(
    () => null
  )
  if (!sessionToken) {
    return jsonReply(200, { status: 'pending' })
  }
  const user = await resolveSessionUserByToken(rt, sessionToken, nowMs)
  if (!user) {
    return jsonReply(200, { status: 'pending' })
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
