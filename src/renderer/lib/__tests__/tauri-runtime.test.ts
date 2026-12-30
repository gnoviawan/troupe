/**
 * Unit tests for the server write-admission capability cache
 * (`primeServerCapability` / `serverAdmitsRemoteWrites` /
 * `subscribeServerCapability` / `getServerCapabilitySnapshot` /
 * `__resetServerCapabilityCache`) in `tauri-runtime.ts`.
 *
 * These pin the REAL fetch/parse/cache path the worktree-picker gate depends
 * on (the AgentLauncher test mocks the whole module, so it never exercises
 * this). Covers: fetch success→admitted, false-body→denied, rejected fetch→
 * fail-closed, non-`res.ok`/bad-`status`→denied, idempotency (fetch once while
 * in-flight), and the desktop short-circuit (no fetch, admitted).
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { mockFetch } = vi.hoisted(() => ({
  mockFetch: vi.fn()
}))

// jsdom provides `window.location` (defaults to http://localhost/) so
// `primeServerCapability`'s `window.location.origin` + `!isTauriContext()`
// web branch executes. Desktop is exercised by setting __TAURI_INTERNALS__.
vi.stubGlobal('fetch', mockFetch)

vi.mock('@/lib/log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

import { __resetActiveRemoteRouteForTesting, setActiveRemoteRoute } from '../active-remote-route'
import {
  __resetServerCapabilityCache,
  getServerCapabilitySnapshot,
  isStandaloneServer,
  primeServerCapability,
  retryServerRemotePolicy,
  serverAdmitsRemoteWrites,
  serverPathsCaseInsensitive,
  serverRemotePolicy,
  subscribeServerCapability
} from '../tauri-runtime'

/** Build a fetch Response resolving to the given JSON body. */
function jsonResponse(body: unknown, ok = true, status = 200): Response {
  return {
    ok,
    status,
    json: async () => body
  } as Response
}
/** Flush the microtask queue enough ticks for `primeServerCapability`'s
 * `.then(res => res.json()).then(body => …)` two-step chain to fully resolve
 * (each `.then` is a separate microtask). Drains a few extra ticks to be safe. */
async function flushMicrotasks(): Promise<void> {
  // eslint-disable-next-line no-await-promise
  for (let i = 0; i < 5; i++) {
    await Promise.resolve()
  }
}

/** Set / clear the desktop Tauri-webview flag on `window`. */
function setTauriContext(on: boolean): void {
  if (on) {
    ;(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {}
  } else {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__
  }
}

describe('server write-admission capability cache (web branch)', () => {
  beforeEach(() => {
    __resetServerCapabilityCache()
    mockFetch.mockReset()
    setTauriContext(false)
  })

  afterEach(() => {
    __resetServerCapabilityCache()
    setTauriContext(false)
    vi.useRealTimers()
  })

  it('admits writes when /health reports allowRemoteWrites:true', async () => {
    mockFetch.mockResolvedValue(jsonResponse({ status: 'ok', allowRemoteWrites: true }))
    primeServerCapability()
    await flushMicrotasks()
    expect(serverAdmitsRemoteWrites()).toBe(true)
  })

  it('denies writes when /health reports allowRemoteWrites:false', async () => {
    mockFetch.mockResolvedValue(jsonResponse({ status: 'ok', allowRemoteWrites: false }))
    primeServerCapability()
    await flushMicrotasks()
    expect(serverAdmitsRemoteWrites()).toBe(false)
  })

  it('fails closed (denies) when the fetch rejects (network error)', async () => {
    mockFetch.mockRejectedValue(new Error('network blip'))
    primeServerCapability()
    await flushMicrotasks()
    expect(serverAdmitsRemoteWrites()).toBe(false)
  })

  it('fails closed when res.ok is false (e.g. a gateway 502)', async () => {
    mockFetch.mockResolvedValue(jsonResponse({ status: 'ok', allowRemoteWrites: true }, false, 502))
    primeServerCapability()
    await flushMicrotasks()
    // The body says true, but a non-2xx must not be trusted.
    expect(serverAdmitsRemoteWrites()).toBe(false)
  })

  it('fails closed when status !== "ok" (degraded server)', async () => {
    mockFetch.mockResolvedValue(jsonResponse({ status: 'degraded', allowRemoteWrites: true }))
    primeServerCapability()
    await flushMicrotasks()
    expect(serverAdmitsRemoteWrites()).toBe(false)
  })

  it('fails closed when the body is non-JSON / throws on .json()', async () => {
    mockFetch.mockResolvedValue({
      ok: true,
      status: 200,
      json: async () => {
        throw new Error('invalid JSON')
      }
    } as Response)
    primeServerCapability()
    await flushMicrotasks()
    expect(serverAdmitsRemoteWrites()).toBe(false)
  })

  it('fires fetch only once while in-flight (idempotency)', async () => {
    mockFetch.mockResolvedValue(jsonResponse({ status: 'ok', allowRemoteWrites: true }))
    primeServerCapability()
    primeServerCapability() // second call while in-flight → no-op
    primeServerCapability() // third call → still no-op
    await flushMicrotasks()
    expect(mockFetch).toHaveBeenCalledTimes(1)
  })

  it('does not re-fetch after resolving admitted (static per boot)', async () => {
    mockFetch.mockResolvedValue(jsonResponse({ status: 'ok', allowRemoteWrites: true }))
    primeServerCapability()
    await flushMicrotasks()
    primeServerCapability() // resolved-true → no re-fetch
    expect(mockFetch).toHaveBeenCalledTimes(1)
  })

  it('schedules a bounded backoff retry after a failed fetch', async () => {
    vi.useFakeTimers()
    // First attempt fails.
    mockFetch.mockRejectedValueOnce(new Error('tunnel not up'))
    primeServerCapability()
    await flushMicrotasks()
    expect(serverAdmitsRemoteWrites()).toBe(false)
    // A retry timer is scheduled (not resolved-true, not in-flight).
    const snapshotAfterFail = getServerCapabilitySnapshot()()
    expect(snapshotAfterFail.retryTimer).not.toBeNull()
    expect(snapshotAfterFail.resolved).toBe(false)
    // Second attempt succeeds (tunnel came up) — the auto-retry fires.
    mockFetch.mockResolvedValue(jsonResponse({ status: 'ok', allowRemoteWrites: true }))
    vi.advanceTimersByTime(2000) // first backoff delay
    await flushMicrotasks()
    expect(serverAdmitsRemoteWrites()).toBe(true)
    expect(mockFetch.mock.calls.length).toBeGreaterThanOrEqual(2)
    vi.useRealTimers()
  })

  it('retries a 503 /health response and resolves unrestricted without a reload', async () => {
    vi.useFakeTimers()
    mockFetch.mockResolvedValueOnce(
      jsonResponse({ status: 'degraded', allowRemoteWrites: true }, false, 503)
    )
    primeServerCapability()
    await flushMicrotasks()
    expect(serverRemotePolicy()).toBe('unresolved')
    expect(getServerCapabilitySnapshot()().retryTimer).not.toBeNull()

    mockFetch.mockResolvedValueOnce(
      jsonResponse({ status: 'ok', allowRemoteWrites: true, remotePolicy: 'unrestricted' })
    )
    vi.advanceTimersByTime(2000)
    await flushMicrotasks()

    expect(serverRemotePolicy()).toBe('unrestricted')
    expect(serverAdmitsRemoteWrites()).toBe(true)
    expect(mockFetch).toHaveBeenCalledTimes(2)
  })

  it('retries an invalid /health body with the same backoff', async () => {
    vi.useFakeTimers()
    mockFetch.mockResolvedValueOnce(jsonResponse({ status: 'degraded', allowRemoteWrites: true }))
    primeServerCapability()
    await flushMicrotasks()
    expect(serverRemotePolicy()).toBe('unresolved')
    expect(getServerCapabilitySnapshot()().retryTimer).not.toBeNull()

    mockFetch.mockResolvedValueOnce(
      jsonResponse({ status: 'ok', allowRemoteWrites: true, remotePolicy: 'unrestricted' })
    )
    vi.advanceTimersByTime(2000)
    await flushMicrotasks()

    expect(serverRemotePolicy()).toBe('unrestricted')
    expect(mockFetch).toHaveBeenCalledTimes(2)
  })

  async function rejectThroughBoundedRetries(): Promise<void> {
    mockFetch.mockRejectedValue(new Error('offline'))
    primeServerCapability()
    await flushMicrotasks()
    for (const delayMs of [2000, 4000, 8000, 16000, 32000]) {
      vi.advanceTimersByTime(delayMs)
      await flushMicrotasks()
    }
    expect(mockFetch).toHaveBeenCalledTimes(6)
    expect(serverRemotePolicy()).toBe('unresolved')
  }

  it('keeps probing every 30s after the bounded retries are exhausted', async () => {
    vi.useFakeTimers()
    await rejectThroughBoundedRetries()
    expect(getServerCapabilitySnapshot()().retryTimer).not.toBeNull()

    mockFetch.mockResolvedValue(
      jsonResponse({ status: 'ok', allowRemoteWrites: true, remotePolicy: 'unrestricted' })
    )
    vi.advanceTimersByTime(29999)
    await flushMicrotasks()
    expect(mockFetch).toHaveBeenCalledTimes(6)
    vi.advanceTimersByTime(1)
    await flushMicrotasks()

    expect(serverRemotePolicy()).toBe('unrestricted')
    expect(mockFetch).toHaveBeenCalledTimes(7)
    expect(getServerCapabilitySnapshot()().retryTimer).toBeNull()
  })

  it('retryServerRemotePolicy resolves immediately after the bounded retries are exhausted', async () => {
    vi.useFakeTimers()
    await rejectThroughBoundedRetries()

    mockFetch.mockResolvedValue(
      jsonResponse({ status: 'ok', allowRemoteWrites: true, remotePolicy: 'unrestricted' })
    )
    retryServerRemotePolicy()
    await flushMicrotasks()

    expect(serverRemotePolicy()).toBe('unrestricted')
    expect(serverAdmitsRemoteWrites()).toBe(true)
    expect(mockFetch).toHaveBeenCalledTimes(7)
    expect(getServerCapabilitySnapshot()().retryTimer).toBeNull()
  })

  it('retries after a failed fetch (manual re-prime)', async () => {
    vi.useFakeTimers()
    mockFetch.mockRejectedValueOnce(new Error('tunnel not up'))
    primeServerCapability()
    await flushMicrotasks()
    expect(serverAdmitsRemoteWrites()).toBe(false)
    // Clear the auto-retry timer so it doesn't interfere with the manual
    // re-prime below.
    __resetServerCapabilityCache()
    mockFetch.mockResolvedValue(jsonResponse({ status: 'ok', allowRemoteWrites: true }))
    primeServerCapability()
    await flushMicrotasks()
    expect(serverAdmitsRemoteWrites()).toBe(true)
    vi.useRealTimers()
    vi.useRealTimers()
  })

  it('is fail-closed (denies) before the fetch resolves', () => {
    // Never-resolving fetch: the cache stays in-flight, admitted stays false.
    mockFetch.mockReturnValue(new Promise(() => {}))
    primeServerCapability()
    expect(serverAdmitsRemoteWrites()).toBe(false)
  })

  it('notifies subscribers when the cache flips false→true', async () => {
    const listener = vi.fn()
    const unsubscribe = subscribeServerCapability(listener)
    expect(listener).not.toHaveBeenCalled() // no change on subscribe
    mockFetch.mockResolvedValue(jsonResponse({ status: 'ok', allowRemoteWrites: true }))
    primeServerCapability()
    // notified on the in-flight flip + the resolved flip.
    await flushMicrotasks()
    expect(listener).toHaveBeenCalled()
    unsubscribe()
  })

  it('keeps the administrator policy fail-closed while /health is unresolved', () => {
    mockFetch.mockReturnValue(new Promise(() => {}))
    primeServerCapability()
    expect(serverRemotePolicy()).toBe('unresolved')
  })

  it('keeps the administrator policy fail-closed when /health cannot be trusted', async () => {
    mockFetch.mockRejectedValue(new Error('network blip'))
    primeServerCapability()
    await flushMicrotasks()
    expect(serverRemotePolicy()).toBe('unresolved')
  })

  it('reads the administrator remote policy from /health', async () => {
    mockFetch.mockResolvedValue(
      jsonResponse({ status: 'ok', allowRemoteWrites: false, remotePolicy: 'view-only' })
    )
    primeServerCapability()
    await flushMicrotasks()
    expect(serverRemotePolicy()).toBe('view-only')
  })

  it('returns the live snapshot from getServerCapabilitySnapshot', async () => {
    mockFetch.mockResolvedValue(jsonResponse({ status: 'ok', allowRemoteWrites: true }))
    primeServerCapability()
    await flushMicrotasks()
    const snapshot = getServerCapabilitySnapshot()()
    expect(snapshot).toEqual({
      admitted: true,
      caseInsensitivePaths: true,
      standaloneServer: false,
      remotePolicy: 'unrestricted',
      inFlight: false,
      resolved: true,
      retryTimer: null,
      retryCount: 0
    })
  })
})

describe('relay /health probe authentication (web branch)', () => {
  beforeEach(() => {
    __resetServerCapabilityCache()
    __resetActiveRemoteRouteForTesting()
    mockFetch.mockReset()
    mockFetch.mockReturnValue(new Promise(() => {}))
    setTauriContext(false)
    localStorage.setItem(
      'troupe.connect.session.v1',
      JSON.stringify({ connectUrl: 'https://connect.example', sessionToken: 'tcs_abc' })
    )
  })

  afterEach(() => {
    __resetActiveRemoteRouteForTesting()
    __resetServerCapabilityCache()
    localStorage.clear()
  })

  it('sends the Connect session header when the active route is a Connect relay', () => {
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'spki',
      route: { url: 'https://connect.example', kind: 'relay' }
    })
    __resetServerCapabilityCache()
    mockFetch.mockClear()
    primeServerCapability()
    expect(mockFetch).toHaveBeenCalledWith('https://connect.example/v1/relay/host-1/health', {
      method: 'GET',
      headers: { 'X-Troupe-Connect-Authorization': 'Bearer tcs_abc' }
    })
  })

  it('drops every capability of the previous host when the route changes', async () => {
    mockFetch.mockResolvedValueOnce(
      jsonResponse({
        status: 'ok',
        allowRemoteWrites: false,
        caseInsensitivePaths: false,
        standaloneServer: true,
        remotePolicy: 'view-only'
      })
    )
    primeServerCapability()
    await flushMicrotasks()
    expect(serverRemotePolicy()).toBe('view-only')
    expect(serverPathsCaseInsensitive()).toBe(false)
    expect(isStandaloneServer()).toBe(true)

    mockFetch.mockReturnValue(new Promise(() => {}))
    setActiveRemoteRoute({
      hostId: 'host-2',
      hostPublicSpki: 'spki',
      route: { url: 'https://other.example', kind: 'direct' }
    })
    expect(serverRemotePolicy()).toBe('unresolved')
    expect(serverPathsCaseInsensitive()).toBe(true)
    expect(isStandaloneServer()).toBe(false)
    expect(serverAdmitsRemoteWrites()).toBe(false)
  })

  it('keeps the same-origin /health probe unauthenticated', () => {
    primeServerCapability()
    expect(mockFetch).toHaveBeenCalledWith(`${window.location.origin}/health`, { method: 'GET' })
  })
})

describe('server write-admission capability cache (desktop branch)', () => {
  beforeEach(() => {
    __resetServerCapabilityCache()
    mockFetch.mockReset()
    setTauriContext(true) // desktop webview
  })

  afterEach(() => {
    __resetServerCapabilityCache()
    setTauriContext(false)
  })

  it('admits writes without fetching (desktop short-circuit)', () => {
    primeServerCapability()
    expect(mockFetch).not.toHaveBeenCalled()
    expect(serverAdmitsRemoteWrites()).toBe(true)
  })

  it('seeds the snapshot admitted=true while keeping remotePolicy unresolved until remote_server_status resolves', () => {
    primeServerCapability()
    const snapshot = getServerCapabilitySnapshot()()
    expect(snapshot).toEqual({
      admitted: true,
      caseInsensitivePaths: true,
      standaloneServer: false,
      remotePolicy: 'unresolved',
      inFlight: false,
      resolved: true,
      retryTimer: null,
      retryCount: 0
    })
    expect(serverRemotePolicy()).toBe('unresolved')
  })
})

describe('host path case sensitivity from /health (web branch)', () => {
  beforeEach(() => {
    __resetServerCapabilityCache()
    mockFetch.mockReset()
    setTauriContext(false)
  })

  afterEach(() => {
    __resetServerCapabilityCache()
    setTauriContext(false)
  })

  it('folds case until /health resolves (the #638 behavior)', () => {
    expect(serverPathsCaseInsensitive()).toBe(true)
  })

  it('compares exactly when /health reports caseInsensitivePaths:false', async () => {
    mockFetch.mockResolvedValue(
      jsonResponse({ status: 'ok', allowRemoteWrites: true, caseInsensitivePaths: false })
    )
    primeServerCapability()
    await flushMicrotasks()
    expect(serverPathsCaseInsensitive()).toBe(false)
    expect(getServerCapabilitySnapshot()().caseInsensitivePaths).toBe(false)
  })

  it('folds case when /health reports caseInsensitivePaths:true', async () => {
    mockFetch.mockResolvedValue(
      jsonResponse({ status: 'ok', allowRemoteWrites: false, caseInsensitivePaths: true })
    )
    primeServerCapability()
    await flushMicrotasks()
    expect(serverPathsCaseInsensitive()).toBe(true)
  })

  it('keeps folding case when the field is missing or the fetch fails', async () => {
    mockFetch.mockResolvedValue(jsonResponse({ status: 'ok', allowRemoteWrites: true }))
    primeServerCapability()
    await flushMicrotasks()
    expect(serverPathsCaseInsensitive()).toBe(true)

    __resetServerCapabilityCache()
    mockFetch.mockRejectedValue(new Error('offline'))
    primeServerCapability()
    await flushMicrotasks()
    expect(serverPathsCaseInsensitive()).toBe(true)
  })

  it('notifies subscribers when the flag flips to false', async () => {
    const listener = vi.fn()
    subscribeServerCapability(listener)
    mockFetch.mockResolvedValue(
      jsonResponse({ status: 'ok', allowRemoteWrites: true, caseInsensitivePaths: false })
    )
    primeServerCapability()
    await flushMicrotasks()
    expect(listener).toHaveBeenCalled()
    expect(serverPathsCaseInsensitive()).toBe(false)
  })
})

describe('standaloneServer capability from /health', () => {
  beforeEach(() => {
    __resetServerCapabilityCache()
    mockFetch.mockReset()
    setTauriContext(false)
  })

  afterEach(() => {
    __resetServerCapabilityCache()
    setTauriContext(false)
  })

  it('defaults false until /health reports standaloneServer:true', async () => {
    expect(getServerCapabilitySnapshot()().standaloneServer).toBe(false)
    mockFetch.mockResolvedValue(
      jsonResponse({ status: 'ok', allowRemoteWrites: true, standaloneServer: true })
    )
    primeServerCapability()
    await flushMicrotasks()
    expect(getServerCapabilitySnapshot()().standaloneServer).toBe(true)
  })

  it('stays false on desktop shared-live remote (standaloneServer:false) and on Tauri desktop', async () => {
    mockFetch.mockResolvedValue(
      jsonResponse({ status: 'ok', allowRemoteWrites: false, standaloneServer: false })
    )
    primeServerCapability()
    await flushMicrotasks()
    expect(getServerCapabilitySnapshot()().standaloneServer).toBe(false)

    __resetServerCapabilityCache()
    setTauriContext(true)
    primeServerCapability()
    expect(getServerCapabilitySnapshot()().standaloneServer).toBe(false)
  })
})
