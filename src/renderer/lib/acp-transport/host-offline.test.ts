import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { __resetActiveHostRouteForTesting, setActiveHostBaseUrl } from '../active-host-base'
import { __resetHostAuthenticationForTesting, setActiveHostId } from '../host-context'
import { clearWebAuthToken, setWebAuthToken } from '../web-auth-token'
import { HOST_OFFLINE_PROBE_INTERVAL_MS, HostOfflineMonitor, probeHostHealth } from './host-offline'

function stubHealth(answers: Array<boolean | 'throw'>): ReturnType<typeof vi.fn> {
  const fetchMock = vi.fn(async () => {
    const next = answers.length > 1 ? answers.shift() : answers[0]
    if (next === 'throw') throw new TypeError('network down')
    return { ok: next === true } as Response
  })
  vi.stubGlobal('fetch', fetchMock)
  return fetchMock
}

beforeEach(() => {
  vi.useFakeTimers()
})

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('probeHostHealth', () => {
  it('sends the bearer token so a gated host answers the probe', async () => {
    const fetchMock = stubHealth([true])
    setWebAuthToken('secret-token')
    try {
      expect(await probeHostHealth()).toBe(true)
      const init = fetchMock.mock.calls[0][1] as RequestInit
      expect(init.headers).toEqual({ Authorization: 'Bearer secret-token' })
    } finally {
      clearWebAuthToken()
    }
  })

  it('never sends the page-origin bearer token when probing a different saved host origin', async () => {
    const fetchMock = stubHealth([true])
    setWebAuthToken('host-a-secret')
    try {
      expect(await probeHostHealth('https://host-b.example.com')).toBe(true)
      const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit]
      expect(url).toBe('https://host-b.example.com/health')
      expect(init.headers).toBeUndefined()
    } finally {
      clearWebAuthToken()
    }
  })

  it('probes the active saved host route instead of window.location.origin when baseUrl is omitted', async () => {
    const fetchMock = stubHealth([true])
    setActiveHostId('host-b')
    setActiveHostBaseUrl('host-b', 'https://host-b.example.com')
    try {
      expect(await probeHostHealth()).toBe(true)
      const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit]
      expect(url).toBe('https://host-b.example.com/health')
      expect(init.headers).toBeUndefined()
    } finally {
      __resetActiveHostRouteForTesting()
      __resetHostAuthenticationForTesting()
    }
  })

  it('is true for a 2xx answer and false for an error status or a network failure', async () => {
    stubHealth([true])
    expect(await probeHostHealth()).toBe(true)
    stubHealth([false])
    expect(await probeHostHealth()).toBe(false)
    stubHealth(['throw'])
    expect(await probeHostHealth()).toBe(false)
  })
})

describe('HostOfflineMonitor', () => {
  it('probes at a slow cadence and calls onOnline once when the host answers', async () => {
    const fetchMock = stubHealth([false, false, true])
    const onOnline = vi.fn()
    const monitor = new HostOfflineMonitor(onOnline)
    monitor.start()

    expect(fetchMock).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(HOST_OFFLINE_PROBE_INTERVAL_MS)
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(onOnline).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(HOST_OFFLINE_PROBE_INTERVAL_MS)
    expect(fetchMock).toHaveBeenCalledTimes(2)
    await vi.advanceTimersByTimeAsync(HOST_OFFLINE_PROBE_INTERVAL_MS)
    expect(fetchMock).toHaveBeenCalledTimes(3)
    expect(onOnline).toHaveBeenCalledTimes(1)
    expect(monitor.active).toBe(false)

    await vi.advanceTimersByTimeAsync(HOST_OFFLINE_PROBE_INTERVAL_MS * 3)
    expect(fetchMock).toHaveBeenCalledTimes(3)
  })

  it('probeNow asks at once and skips the pending timer', async () => {
    const fetchMock = stubHealth([true])
    const onOnline = vi.fn()
    const monitor = new HostOfflineMonitor(onOnline)
    monitor.start()
    monitor.probeNow()
    await vi.advanceTimersByTimeAsync(0)
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(onOnline).toHaveBeenCalledTimes(1)
  })

  it('ignores an answer that arrives after stop', async () => {
    let resolveFetch: (value: Response) => void = () => {}
    vi.stubGlobal(
      'fetch',
      vi.fn(() => new Promise<Response>((resolve) => (resolveFetch = resolve)))
    )
    const onOnline = vi.fn()
    const monitor = new HostOfflineMonitor(onOnline)
    monitor.start()
    monitor.probeNow()
    monitor.stop()
    resolveFetch({ ok: true } as Response)
    await vi.advanceTimersByTimeAsync(0)
    expect(onOnline).not.toHaveBeenCalled()
  })

  it('does nothing on probeNow before start', async () => {
    const fetchMock = stubHealth([true])
    const monitor = new HostOfflineMonitor(vi.fn())
    monitor.probeNow()
    await vi.advanceTimersByTimeAsync(0)
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('reschedules and recovers when an injected probeHealth rejects', async () => {
    let calls = 0
    const onOnline = vi.fn()
    const monitor = new HostOfflineMonitor(onOnline, HOST_OFFLINE_PROBE_INTERVAL_MS, async () => {
      calls += 1
      if (calls === 1) throw new Error('IndexedDB unavailable')
      return true
    })
    monitor.start()

    await vi.advanceTimersByTimeAsync(HOST_OFFLINE_PROBE_INTERVAL_MS)
    expect(calls).toBe(1)
    expect(onOnline).not.toHaveBeenCalled()
    expect(monitor.active).toBe(true)

    await vi.advanceTimersByTimeAsync(HOST_OFFLINE_PROBE_INTERVAL_MS)
    expect(calls).toBe(2)
    expect(onOnline).toHaveBeenCalledTimes(1)
    expect(monitor.active).toBe(false)
  })
})
