import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  ConnectivityEpoch,
  MIXED_CONTENT_ROUTE_REASON,
  planRouteRace,
  ROUTE_FALLBACK_DELAY_MS,
  ROUTE_MAX_CONCURRENT_PROBES,
  ROUTE_STANDBY_HEALTH_MS,
  ROUTE_VOLUNTARY_SWITCH_DWELL_MS,
  RouteSwitchPolicy,
  raceRoutes
} from './route-racer'
import type { SavedHostRoute } from './saved-hosts'

const hostId = 'host-1'

function savedRoute(url: string, kind: SavedHostRoute['kind']): SavedHostRoute {
  return { url, kind, source: 'advertised', firstSeenAt: 1, lastSeenAt: 1 }
}

describe('route racer', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.setSystemTime(0)
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  it('starts the tunnel attempt 250 ms after the LAN attempt, lets LAN win when both succeed, and cancels the loser', async () => {
    const lan = savedRoute('http://192.168.1.20:8080', 'lan')
    const tunnel = savedRoute('https://tunnel.example.com', 'tunnel')
    const started: Array<[string, number]> = []
    const signals = new Map<string, AbortSignal>()

    const close = vi.fn()
    const racing = raceRoutes({
      hostId,
      routes: [lan, tunnel],
      close,
      probe: (route, signal) => {
        started.push([route.url, Date.now()])
        signals.set(route.url, signal)
        return new Promise((resolve) => {
          setTimeout(
            () =>
              resolve({
                hostId,
                connection: { route: route.url }
              }),
            route.kind === 'lan' ? 300 : 400
          )
        })
      }
    })

    await vi.advanceTimersByTimeAsync(0)
    expect(started).toEqual([[lan.url, 0]])
    await vi.advanceTimersByTimeAsync(ROUTE_FALLBACK_DELAY_MS - 1)
    expect(started).toEqual([[lan.url, 0]])
    await vi.advanceTimersByTimeAsync(1)
    expect(started).toEqual([
      [lan.url, 0],
      [tunnel.url, ROUTE_FALLBACK_DELAY_MS]
    ])

    await vi.advanceTimersByTimeAsync(50)
    const winner = await racing
    expect(winner.route.url).toBe(lan.url)
    expect(signals.get(tunnel.url)?.aborted).toBe(true)
    expect(signals.get(lan.url)?.aborted).toBe(false)

    await vi.advanceTimersByTimeAsync(350)
    expect(close).toHaveBeenCalledWith({ route: tunnel.url })
  })

  it('does not restart the 250 ms fallback delay when three direct probes occupy the slots', async () => {
    const direct = [1, 2, 3].map((index) => savedRoute(`http://192.168.1.${index}:8080`, 'lan'))
    const tunnel = savedRoute('https://tunnel.example.com', 'tunnel')
    const started: Array<[string, number]> = []
    const rejecters = new Map<string, (error: Error) => void>()
    const resolvers = new Map<string, () => void>()

    const racing = raceRoutes({
      hostId,
      routes: [...direct, tunnel],
      probe: (route) => {
        started.push([route.url, Date.now()])
        return new Promise((resolve, reject) => {
          rejecters.set(route.url, reject)
          resolvers.set(route.url, () => resolve({ hostId, connection: { route: route.url } }))
        })
      }
    })

    await vi.advanceTimersByTimeAsync(ROUTE_FALLBACK_DELAY_MS)
    expect(started).toEqual([
      [direct[0].url, 0],
      [direct[1].url, 0],
      [tunnel.url, 250]
    ])

    resolvers.get(direct[1].url)?.()
    await expect(racing).resolves.toMatchObject({ route: { url: direct[1].url } })
  })

  it('never lets a route that authenticates with a different host id win', async () => {
    const wrong = savedRoute('http://192.168.1.21:8080', 'lan')
    const right = savedRoute('https://tunnel.example.com', 'tunnel')
    const closed: string[] = []

    const racing = raceRoutes({
      hostId,
      routes: [wrong, right],
      close: (connection: { route: string }) => closed.push(connection.route),
      probe: (route) =>
        new Promise((resolve) => {
          setTimeout(
            () =>
              resolve({
                hostId: route.url === wrong.url ? 'host-2' : hostId,
                connection: { route: route.url }
              }),
            route.url === wrong.url ? 100 : 50
          )
        })
    })

    await vi.advanceTimersByTimeAsync(400)
    const winner = await racing
    expect(winner.route.url).toBe(right.url)
    expect(closed).toEqual([wrong.url])
  })

  it('drops ws routes on an HTTPS page and exposes the exact mixed-content reason', () => {
    const lan = savedRoute('ws://192.168.1.20:8080/ws', 'lan')
    const tunnel = savedRoute('wss://tunnel.example.com/ws', 'tunnel')
    const plan = planRouteRace([lan, tunnel], { pageProtocol: 'https:' })

    expect(plan.candidates.map((candidate) => candidate.route.url)).toEqual([
      'https://tunnel.example.com'
    ])
    expect(plan.blocked).toEqual([
      {
        route: { ...lan, url: 'http://192.168.1.20:8080' },
        reason: MIXED_CONTENT_ROUTE_REASON
      }
    ])
    expect(MIXED_CONTENT_ROUTE_REASON).toBe('LAN requires a secure address from this page')
  })

  it('puts the page origin first with no delay when the pinned host served this page', () => {
    const relay = savedRoute('https://connect.usetroupe.dev', 'relay')
    const tunnel = savedRoute('https://tunnel.example.com', 'tunnel')
    const plan = planRouteRace([relay, tunnel], {
      pageProtocol: 'https:',
      lastSuccessfulUrl: relay.url,
      pageOrigin: 'https://termul.example.com'
    })

    expect(plan.candidates.map((candidate) => [candidate.route.url, candidate.delayed])).toEqual([
      ['https://termul.example.com', false],
      ['https://connect.usetroupe.dev', true],
      ['https://tunnel.example.com', true]
    ])
  })

  it('a relay route hint never beats the page origin of the page host', async () => {
    const relay = savedRoute('https://connect.usetroupe.dev', 'relay')
    const racing = raceRoutes({
      hostId,
      routes: [relay],
      pageProtocol: 'https:',
      lastSuccessfulUrl: relay.url,
      pageOrigin: 'https://termul.example.com',
      probe: (route) =>
        new Promise((resolve) => {
          setTimeout(
            () => resolve({ hostId, connection: route.url }),
            route.kind === 'relay' ? 10 : 200
          )
        })
    })

    await vi.advanceTimersByTimeAsync(500)
    const winner = await racing
    expect(winner.route.url).toBe('https://termul.example.com')
  })

  it('requires 10 s of standby LAN health before replacing a healthy tunnel', () => {
    const policy = new RouteSwitchPolicy()
    const tunnel = savedRoute('https://tunnel.example.com', 'tunnel')
    const lan = savedRoute('http://192.168.1.20:8080', 'lan')
    policy.noteHealthy(lan.url, 1_000)

    expect(
      policy.shouldSwitch({ current: tunnel, candidate: lan, currentFailed: false, now: 10_999 })
    ).toBe(false)
    expect(
      policy.shouldSwitch({ current: tunnel, candidate: lan, currentFailed: false, now: 11_000 })
    ).toBe(true)
    expect(ROUTE_STANDBY_HEALTH_MS).toBe(10_000)
  })

  it('does not voluntarily switch within 30 s of the last voluntary switch', () => {
    const policy = new RouteSwitchPolicy()
    const tunnel = savedRoute('https://tunnel.example.com', 'tunnel')
    const lan = savedRoute('http://192.168.1.20:8080', 'lan')
    policy.noteVoluntarySwitch(0)
    policy.noteHealthy(lan.url, 0)

    expect(
      policy.shouldSwitch({ current: tunnel, candidate: lan, currentFailed: false, now: 29_999 })
    ).toBe(false)
    expect(
      policy.shouldSwitch({ current: tunnel, candidate: lan, currentFailed: false, now: 30_000 })
    ).toBe(true)
    expect(ROUTE_VOLUNTARY_SWITCH_DWELL_MS).toBe(30_000)
  })

  it('switches immediately when the working route fails', () => {
    const policy = new RouteSwitchPolicy()
    const tunnel = savedRoute('https://tunnel.example.com', 'tunnel')
    const lan = savedRoute('http://192.168.1.20:8080', 'lan')
    policy.noteVoluntarySwitch(0)
    policy.noteHealthy(lan.url, 2_000)

    expect(
      policy.shouldSwitch({ current: tunnel, candidate: lan, currentFailed: true, now: 2_001 })
    ).toBe(true)
  })

  it('bounds concurrent probes at three per host', async () => {
    const routes = [1, 2, 3, 4].map((index) => savedRoute(`http://192.168.1.${index}:8080`, 'lan'))
    const started: string[] = []
    const resolvers = new Map<string, () => void>()

    const racing = raceRoutes({
      hostId,
      routes,
      probe: (route) => {
        started.push(route.url)
        return new Promise((resolve) => {
          resolvers.set(route.url, () => resolve({ hostId, connection: { route: route.url } }))
        })
      }
    })
    const outcome = racing.catch((error: unknown) => error)

    await vi.advanceTimersByTimeAsync(0)
    expect(started).toHaveLength(ROUTE_MAX_CONCURRENT_PROBES)
    expect(started).toEqual(routes.slice(0, 3).map((route) => route.url))

    resolvers.get(routes[0].url)?.()
    await vi.advanceTimersByTimeAsync(0)
    expect((await outcome).route.url).toBe(routes[0].url)
    expect(started).toHaveLength(3)
    expect(ROUTE_MAX_CONCURRENT_PROBES).toBe(3)
  })

  it('bumps the session-scoped connectivity epoch on online and offline events', () => {
    const listeners = new Map<string, () => void>()
    const target = {
      addEventListener(type: string, listener: () => void) {
        listeners.set(type, listener)
      },
      removeEventListener: vi.fn()
    }
    const epoch = new ConnectivityEpoch(target as unknown as Window)
    const initial = epoch.current
    listeners.get('offline')?.()
    expect(epoch.current).toBe(initial + 1)
    listeners.get('online')?.()
    expect(epoch.current).toBe(initial + 2)
    epoch.dispose()
    expect(target.removeEventListener).toHaveBeenCalledWith('offline', expect.any(Function))
    expect(target.removeEventListener).toHaveBeenCalledWith('online', expect.any(Function))
  })
})
