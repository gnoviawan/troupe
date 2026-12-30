import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { logFrontendError } = vi.hoisted(() => ({ logFrontendError: vi.fn(async () => {}) }))
vi.mock('@/lib/log-api', () => ({ logFrontendError }))

import {
  buildGithubOAuthStartUrl,
  ConnectApiError,
  consumeConnectSessionFragment,
  DEFAULT_CONNECT_URL,
  loadPersistedConnectSession,
  normalizeConnectServerUrl,
  pollDesktopGithubSignIn,
  savePersistedConnectSession,
  signOutFromConnect,
  startDesktopGithubSignInPoll
} from './client'

const SELF_HOSTED = 'https://connect.example.test'

/** Session storage holding a stale issuer whose writes fail; `removable` lets it be dropped. */
function staleIssuerStorage(staleIssuer: string, removable: boolean): Storage {
  const items = new Map<string, string>([['troupe.connect.oauthOrigin.v1', staleIssuer]])
  return {
    get length() {
      return items.size
    },
    clear: () => items.clear(),
    key: () => null,
    getItem: (key) => items.get(key) ?? null,
    removeItem: (key) => {
      if (!removable) throw new DOMException('blocked', 'SecurityError')
      items.delete(key)
    },
    setItem: () => {
      throw new DOMException('quota', 'QuotaExceededError')
    }
  }
}

function blockedStorage(): Storage {
  return {
    length: 0,
    clear: () => {},
    key: () => null,
    getItem: () => null,
    removeItem: () => {},
    setItem: () => {
      throw new DOMException('blocked', 'SecurityError')
    }
  }
}

beforeEach(() => {
  vi.clearAllMocks()
})

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  savePersistedConnectSession(null)
})

describe('buildGithubOAuthStartUrl', () => {
  it('stops before the redirect when a self-hosted issuer cannot be kept across it', () => {
    vi.stubGlobal('sessionStorage', blockedStorage())
    let thrown: unknown
    try {
      buildGithubOAuthStartUrl(SELF_HOSTED, 'https://app.example.test/')
    } catch (err) {
      thrown = err
    }
    expect(thrown).toBeInstanceOf(ConnectApiError)
    expect((thrown as ConnectApiError).code).toBe('OAUTH_ORIGIN_UNAVAILABLE')
  })

  it('still redirects when the callback falls back to the same issuer', () => {
    vi.stubGlobal('sessionStorage', blockedStorage())
    const base = normalizeConnectServerUrl(DEFAULT_CONNECT_URL)
    expect(buildGithubOAuthStartUrl(base, 'https://app.example.test/')).toContain(
      '/v1/auth/github/start'
    )
  })

  it('drops a stale pending issuer so the default-issuer callback is kept', () => {
    vi.stubGlobal('sessionStorage', staleIssuerStorage(SELF_HOSTED, true))
    const base = normalizeConnectServerUrl(DEFAULT_CONNECT_URL)
    expect(buildGithubOAuthStartUrl(base, 'https://app.example.test/')).toContain(
      '/v1/auth/github/start'
    )
    history.replaceState(
      null,
      '',
      `/#connect_session=tcs_new&connect_url=${encodeURIComponent(base)}`
    )
    expect(consumeConnectSessionFragment()?.sessionToken).toBe('tcs_new')
  })

  it('stops before the redirect when a stale pending issuer cannot be removed', () => {
    vi.stubGlobal('sessionStorage', staleIssuerStorage(SELF_HOSTED, false))
    const base = normalizeConnectServerUrl(DEFAULT_CONNECT_URL)
    expect(() => buildGithubOAuthStartUrl(base, 'https://app.example.test/')).toThrow(
      ConnectApiError
    )
  })

  it('does not need the stored issuer for a desktop poll sign-in', () => {
    vi.stubGlobal('sessionStorage', blockedStorage())
    expect(buildGithubOAuthStartUrl(SELF_HOSTED, undefined, 'ticket-1')).toContain('poll_ticket')
  })
})

describe('startDesktopGithubSignInPoll', () => {
  it('fails with a retryable error when the setup request stalls', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(
        (_url: string, init?: RequestInit) =>
          new Promise((_resolve, reject) => {
            init?.signal?.addEventListener('abort', () => reject(init.signal?.reason))
          })
      )
    )
    await expect(startDesktopGithubSignInPoll(SELF_HOSTED, 20)).rejects.toMatchObject({
      code: 'OAUTH_SETUP_TIMEOUT'
    })
  })
})

describe('pollDesktopGithubSignIn', () => {
  const json = (status: number, body: unknown) =>
    new Response(JSON.stringify(body), {
      status,
      headers: { 'content-type': 'application/json' }
    })
  const authenticated = {
    status: 'authenticated',
    sessionToken: 'tcs_new',
    issuerPublicSpki: 'spki',
    user: { githubUserId: 1, githubLogin: 'me', avatarUrl: null },
    entitlement: { plan: 'free', maxHosts: 3, activeHosts: 0 }
  }

  it('keeps polling through a dropped connection and a server error (app switch)', async () => {
    const fetchMock = vi
      .fn()
      .mockRejectedValueOnce(new TypeError('Load failed'))
      .mockResolvedValueOnce(json(503, { error: 'busy', code: 'UNAVAILABLE' }))
      .mockResolvedValueOnce(json(200, { status: 'pending' }))
      .mockResolvedValueOnce(json(200, authenticated))
    vi.stubGlobal('fetch', fetchMock)

    const result = await pollDesktopGithubSignIn(SELF_HOSTED, 'p1', 'ps', 10_000, 1)

    expect(result.session.sessionToken).toBe('tcs_new')
    expect(fetchMock).toHaveBeenCalledTimes(4)
  })

  it('still stops on a refused poll', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(json(410, { error: 'Sign-in request expired.', code: 'GONE' }))
    )
    await expect(pollDesktopGithubSignIn(SELF_HOSTED, 'p1', 'ps', 10_000, 1)).rejects.toMatchObject(
      { code: 'GONE', status: 410 }
    )
  })

  it('checks at once when the page becomes visible again', async () => {
    const fetchMock = vi.fn().mockResolvedValue(json(200, authenticated))
    vi.stubGlobal('fetch', fetchMock)
    const started = Date.now()
    // A long interval: only the visibility change can wake the poll in time.
    const pending = pollDesktopGithubSignIn(SELF_HOSTED, 'p1', 'ps', 60_000, 30_000)
    await new Promise((resolve) => setTimeout(resolve, 10))
    document.dispatchEvent(new Event('visibilitychange'))
    const result = await pending
    expect(result.session.sessionToken).toBe('tcs_new')
    expect(Date.now() - started).toBeLessThan(5_000)
  })
})

describe('signOutFromConnect', () => {
  it('logs a failed logout request without the session token', async () => {
    savePersistedConnectSession({
      connectUrl: SELF_HOSTED,
      sessionToken: 'tcs_secret_token',
      issuerPublicSpki: '',
      user: null
    })
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => new Response('{"error":"tcs_secret_token rejected"}', { status: 500 }))
    )

    await signOutFromConnect()

    expect(logFrontendError).toHaveBeenCalledTimes(1)
    const payload = JSON.stringify(logFrontendError.mock.calls[0])
    expect(payload).toContain('logout')
    expect(payload).not.toContain('tcs_secret_token')
  })

  it('gives up on a logout request that never answers', async () => {
    savePersistedConnectSession({
      connectUrl: SELF_HOSTED,
      sessionToken: 'tcs_1',
      issuerPublicSpki: '',
      user: null
    })
    vi.stubGlobal(
      'fetch',
      vi.fn(
        (_url: string, init?: RequestInit) =>
          new Promise((_resolve, reject) => {
            init?.signal?.addEventListener('abort', () => reject(init.signal?.reason))
          })
      )
    )

    await expect(signOutFromConnect(20)).resolves.toBeUndefined()
    expect(loadPersistedConnectSession()).toBeNull()
    expect(JSON.stringify(logFrontendError.mock.calls[0])).toContain('logout')
  })
})
