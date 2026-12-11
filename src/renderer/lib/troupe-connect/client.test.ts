import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { logFrontendError } = vi.hoisted(() => ({ logFrontendError: vi.fn(async () => {}) }))
vi.mock('@/lib/log-api', () => ({ logFrontendError }))

import {
  buildGithubOAuthStartUrl,
  ConnectApiError,
  DEFAULT_CONNECT_URL,
  loadPersistedConnectSession,
  normalizeConnectServerUrl,
  savePersistedConnectSession,
  signOutFromConnect,
  startDesktopGithubSignInPoll
} from './client'

const SELF_HOSTED = 'https://connect.example.test'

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
