/**
 * Automatic route choice for one saved host.
 *
 * The racer orders direct routes and this network's last successful route
 * ahead of tunnel/custom fallbacks, probes no more than three at once, and
 * accepts only an authenticated probe that reports the pinned host id.
 */
import type { AcpRuntimePolicy, HistoryMode, Route } from '@shared/types/generated/protocol'
import { pageOriginForHost } from './page-host'
import { normalizeRouteUrl, type SavedHost, type SavedHostRoute } from './saved-hosts'

export const ROUTE_FALLBACK_DELAY_MS = 250
export const ROUTE_PROBE_TIMEOUT_MS = 3_000
export const ROUTE_STANDBY_HEALTH_MS = 10_000
export const ROUTE_VOLUNTARY_SWITCH_DWELL_MS = 30_000
export const ROUTE_MAX_CONCURRENT_PROBES = 3
export const MIXED_CONTENT_ROUTE_REASON = 'LAN requires a secure address from this page'

export interface PlannedRoute {
  route: SavedHostRoute
  delayed: boolean
}

export interface BlockedRoute {
  route: SavedHostRoute
  reason: string
}

export interface RouteRacePlan {
  candidates: PlannedRoute[]
  blocked: BlockedRoute[]
}

export interface RouteProbeResult<TConnection> {
  /** Host id the authenticated socket reported. */
  hostId: string
  connection: TConnection
  /** Routes the host advertised in its authenticate reply, when it did. */
  advertisedRoutes?: Route[]
  /** Session history mode negotiated by the probe's authenticate reply. */
  historyMode?: HistoryMode
  /** Runtime policy negotiated by the probe's authenticate reply. */
  runtimePolicy?: AcpRuntimePolicy
  /** Raw authenticate reply payload so newly enrolled device credentials can be persisted. */
  rawAuthReply?: unknown
}

export type RouteProbe<TConnection> = (
  route: SavedHostRoute,
  signal: AbortSignal,
  host: Pick<SavedHost, 'id' | 'publicSpki'>
) => Promise<RouteProbeResult<TConnection>>

export interface RouteRaceWinner<TConnection> extends RouteProbeResult<TConnection> {
  route: SavedHostRoute
  blocked: BlockedRoute[]
}

export class RouteRaceError extends Error {
  constructor(
    message: string,
    readonly failures: readonly unknown[] = [],
    readonly blocked: readonly BlockedRoute[] = []
  ) {
    super(message)
    this.name = 'RouteRaceError'
  }
}

function isDirect(route: SavedHostRoute): boolean {
  return route.kind === 'lan' || route.kind === 'tailnet'
}

function fallbackPriority(route: SavedHostRoute): number {
  if (route.kind === 'tunnel') return 0
  if (route.kind === 'custom') return 1
  return 2
}

function withNormalizedUrl(route: SavedHostRoute): SavedHostRoute | null {
  const url = normalizeRouteUrl(route.url)
  return url ? { ...route, url } : null
}

/**
 * Filter mixed-content-forbidden routes and order the rest. The network hint
 * changes order only; it never relaxes authentication or host pinning.
 *
 * `pageOrigin` is set only when the pinned host served this page: its origin
 * then goes first with no delay and every other route, the hint included,
 * waits the fallback delay behind it.
 */
export function planRouteRace(
  routes: readonly SavedHostRoute[],
  options: {
    pageProtocol?: string
    lastSuccessfulUrl?: string | null
    pageOrigin?: string | null
  } = {}
): RouteRacePlan {
  const blocked: BlockedRoute[] = []
  const permitted: SavedHostRoute[] = []
  const securePage = options.pageProtocol === 'https:'
  for (const original of routes) {
    const route = withNormalizedUrl(original)
    if (!route) continue
    if (securePage && route.url.startsWith('http:')) {
      blocked.push({ route, reason: MIXED_CONTENT_ROUTE_REASON })
      continue
    }
    permitted.push(route)
  }

  const lastSuccessfulUrl = options.lastSuccessfulUrl
    ? normalizeRouteUrl(options.lastSuccessfulUrl)
    : null
  const last = lastSuccessfulUrl
    ? permitted.find((route) => route.url === lastSuccessfulUrl)
    : undefined
  const direct = permitted.filter((route) => route !== last && isDirect(route))
  const fallback = permitted
    .filter((route) => route !== last && !isDirect(route))
    .sort((a, b) => fallbackPriority(a) - fallbackPriority(b))
  const candidates = [
    ...(last ? [{ route: last, delayed: false }] : []),
    ...direct.map((route) => ({ route, delayed: false })),
    ...fallback.map((route) => ({ route, delayed: true }))
  ]
  const pageOrigin = options.pageOrigin ? normalizeRouteUrl(options.pageOrigin) : null
  if (!pageOrigin) return { candidates, blocked }
  const pageRoute = permitted.find((route) => route.url === pageOrigin) ?? {
    url: pageOrigin,
    kind: 'custom' as const,
    source: 'manual' as const,
    firstSeenAt: 0,
    lastSeenAt: 0
  }
  return {
    candidates: [
      { route: pageRoute, delayed: false },
      ...candidates
        .filter((candidate) => candidate.route !== pageRoute)
        .map((candidate) => ({ ...candidate, delayed: true }))
    ],
    blocked
  }
}

/** The newest successful route hint for this connectivity epoch. */
export function lastSuccessfulRouteUrl(host: SavedHost, epoch: number): string | null {
  return host.networkHints?.find((hint) => hint.epoch === epoch)?.routeUrl ?? null
}

/**
 * Race the planned routes. Losing probes are aborted as soon as a probe both
 * authenticates and reports `hostId`; a wrong-host answer is a failure and its
 * connection is closed instead of winning.
 */
export function raceRoutes<TConnection>(options: {
  hostId: string
  hostPublicSpki?: string
  routes: readonly SavedHostRoute[]
  probe: RouteProbe<TConnection>
  pageProtocol?: string
  lastSuccessfulUrl?: string | null
  /** Defaults to the page origin when `hostId` served this page. */
  pageOrigin?: string | null
  close?: (connection: TConnection) => void
  maxConcurrent?: number
  fallbackDelayMs?: number
  probeTimeoutMs?: number
}): Promise<RouteRaceWinner<TConnection>> {
  const plan = planRouteRace(options.routes, {
    pageProtocol: options.pageProtocol,
    lastSuccessfulUrl: options.lastSuccessfulUrl,
    pageOrigin:
      options.pageOrigin === undefined ? pageOriginForHost(options.hostId) : options.pageOrigin
  })
  const maxConcurrent =
    typeof options.maxConcurrent === 'number' && Number.isFinite(options.maxConcurrent)
      ? Math.max(1, Math.min(Math.floor(options.maxConcurrent), ROUTE_MAX_CONCURRENT_PROBES))
      : ROUTE_MAX_CONCURRENT_PROBES
  const fallbackDelayMs = options.fallbackDelayMs ?? ROUTE_FALLBACK_DELAY_MS
  const probeTimeoutMs = options.probeTimeoutMs ?? ROUTE_PROBE_TIMEOUT_MS

  return new Promise((resolve, reject) => {
    if (plan.candidates.length === 0) {
      reject(new RouteRaceError('no usable routes for host', [], plan.blocked))
      return
    }

    let nextIndex = 0
    let active = 0
    let completed = 0
    let fallbackOpen = false
    let fallbackTimer: ReturnType<typeof setTimeout> | null = null
    let settled = false
    const failures: unknown[] = []
    const attempts = new Map<
      PlannedRoute,
      { controller: AbortController; deadline: ReturnType<typeof setTimeout>; settled: boolean }
    >()

    const finishFailure = (planned: PlannedRoute, failure: unknown): void => {
      const attempt = attempts.get(planned)
      if (!attempt || attempt.settled || settled) return
      attempt.settled = true
      clearTimeout(attempt.deadline)
      attempts.delete(planned)
      active -= 1
      completed += 1
      failures.push(failure)
      if (completed === plan.candidates.length) {
        settled = true
        if (fallbackTimer) clearTimeout(fallbackTimer)
        reject(
          new RouteRaceError(
            `no route authenticated as host ${options.hostId}`,
            failures,
            plan.blocked
          )
        )
        return
      }
      pump()
    }

    const cancelLosers = (winner: PlannedRoute): void => {
      if (fallbackTimer) {
        clearTimeout(fallbackTimer)
        fallbackTimer = null
      }
      for (const [planned, attempt] of attempts) {
        if (planned === winner) continue
        attempt.settled = true
        clearTimeout(attempt.deadline)
        attempt.controller.abort(new Error('another route won'))
      }
      attempts.clear()
    }

    const start = (planned: PlannedRoute): void => {
      active += 1
      const controller = new AbortController()
      const attempt = {
        controller,
        deadline: 0 as unknown as ReturnType<typeof setTimeout>,
        settled: false
      }
      attempts.set(planned, attempt)
      attempt.deadline = setTimeout(() => {
        controller.abort(new Error('route probe timed out'))
        finishFailure(planned, new Error(`route probe timed out after ${probeTimeoutMs}ms`))
      }, probeTimeoutMs)

      void Promise.resolve()
        .then(() =>
          options.probe(planned.route, controller.signal, {
            id: options.hostId,
            publicSpki: options.hostPublicSpki ?? ''
          })
        )
        .then(
          (result) => {
            if (attempt.settled || settled) {
              try {
                options.close?.(result.connection)
              } catch {
                // Best-effort cleanup of a late loser.
              }
              return
            }
            if (result.hostId !== options.hostId) {
              try {
                options.close?.(result.connection)
              } catch {
                // Best-effort cleanup only; the wrong host must never win either way.
              }
              finishFailure(planned, new Error('route authenticated as a different host'))
              return
            }
            attempt.settled = true
            clearTimeout(attempt.deadline)
            settled = true
            cancelLosers(planned)
            resolve({ ...result, route: planned.route, blocked: plan.blocked })
          },
          (failure: unknown) => finishFailure(planned, failure)
        )
    }

    const pump = (): void => {
      if (settled) return
      while (active < maxConcurrent && nextIndex < plan.candidates.length) {
        const pendingFallback = plan.candidates.findIndex(
          (candidate, index) => index >= nextIndex && candidate.delayed
        )
        if (pendingFallback >= 0 && active >= maxConcurrent - 1) {
          if (!fallbackOpen) return
          const [fallback] = plan.candidates.splice(pendingFallback, 1)
          plan.candidates.splice(nextIndex, 0, fallback)
        }
        const planned = plan.candidates[nextIndex]
        if (planned.delayed && !fallbackOpen) return
        nextIndex += 1
        start(planned)
      }
    }

    // The fallback delay is measured from the start of the race, not from the
    // first time a concurrency slot happens to open beneath three direct probes.
    if (plan.candidates.some((planned) => planned.delayed)) {
      fallbackTimer = setTimeout(() => {
        fallbackTimer = null
        fallbackOpen = true
        pump()
      }, fallbackDelayMs)
    }
    pump()
  })
}

const SESSION_CONNECTIVITY_EPOCH_BASE =
  typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function'
    ? crypto.getRandomValues(new Uint32Array(1))[0]
    : Math.floor(Math.random() * 2 ** 32)

/** Session-scoped browser connectivity epoch. */
export class ConnectivityEpoch {
  // Random per JS session and shared by every transport in it: a hint persisted
  // by an earlier browser session must never match merely because both counted
  // from one, while transports in this session can still reuse the hint.
  private value = SESSION_CONNECTIVITY_EPOCH_BASE
  private readonly bump = (): void => {
    this.value += 1
  }

  constructor(target?: Pick<Window, 'addEventListener' | 'removeEventListener'>) {
    this.target = target ?? (typeof window === 'undefined' ? undefined : window)
    this.target?.addEventListener('online', this.bump)
    this.target?.addEventListener('offline', this.bump)
  }

  private readonly target?: Pick<Window, 'addEventListener' | 'removeEventListener'>

  get current(): number {
    return this.value
  }

  dispose(): void {
    this.target?.removeEventListener('online', this.bump)
    this.target?.removeEventListener('offline', this.bump)
  }
}

/**
 * Flap prevention for standby direct routes. Failure of the working route is
 * the only immediate voluntary replacement; a healthy tunnel, relay, or custom
 * fallback is replaced only by a direct route that stayed healthy through the
 * stability window and only outside the inter-switch dwell.
 */
export class RouteSwitchPolicy {
  private readonly healthySince = new Map<string, number>()
  private lastVoluntarySwitchAt = Number.NEGATIVE_INFINITY

  noteHealthy(routeUrl: string, now = Date.now()): void {
    const url = normalizeRouteUrl(routeUrl)
    if (url && !this.healthySince.has(url)) this.healthySince.set(url, now)
  }

  noteUnhealthy(routeUrl: string): void {
    const url = normalizeRouteUrl(routeUrl)
    if (url) this.healthySince.delete(url)
  }

  noteVoluntarySwitch(now = Date.now()): void {
    this.lastVoluntarySwitchAt = now
  }

  shouldSwitch(input: {
    current: SavedHostRoute
    candidate: SavedHostRoute
    currentFailed: boolean
    now?: number
  }): boolean {
    const now = input.now ?? Date.now()
    if (input.currentFailed) return true
    if (!isDirect(input.candidate)) return false
    if (
      input.current.kind !== 'tunnel' &&
      input.current.kind !== 'custom' &&
      input.current.kind !== 'relay'
    ) {
      return false
    }
    const currentUrl = normalizeRouteUrl(input.current.url)
    const candidateUrl = normalizeRouteUrl(input.candidate.url)
    if (!candidateUrl || candidateUrl === currentUrl) return false
    const since = this.healthySince.get(candidateUrl)
    if (since === undefined || now - since < ROUTE_STANDBY_HEALTH_MS) return false
    return now - this.lastVoluntarySwitchAt >= ROUTE_VOLUNTARY_SWITCH_DWELL_MS
  }
}
