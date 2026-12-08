/**
 * Tracks the currently adopted remote `SavedHost` and winning `SavedHostRoute`
 * so `serverBase()` (`lib/ipc/http.ts`) and `/terminal/ws`
 * (`lib/web-terminal-api.ts`) follow the active machine seamlessly when hosted
 * on `app.usetroupe.dev` or a cross-origin browser tab.
 */

import { routeEndpointBase, type SavedHostRoute } from './saved-hosts'

export interface ActiveRemoteRouteState {
  hostId: string
  hostPublicSpki: string
  route: SavedHostRoute
  endpointBase: string
}

let current: ActiveRemoteRouteState | null = null

export function setActiveRemoteRoute(
  input: { hostId: string; hostPublicSpki: string; route: SavedHostRoute } | null
): void {
  if (!input) {
    current = null
    return
  }
  const endpointBase = routeEndpointBase(input.route, input.hostId)
  if (!endpointBase) {
    current = null
    return
  }
  current = { ...input, endpointBase }
}

export function getActiveRemoteRoute(): ActiveRemoteRouteState | null {
  return current
}

export function getActiveRemoteHttpBase(): string | null {
  return current?.endpointBase ?? null
}

export function getActiveRemoteWsUrl(subpath: '/ws' | '/terminal/ws'): string | null {
  if (!current) return null
  const url = new URL(current.endpointBase)
  url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:'
  url.pathname = `${url.pathname.replace(/\/$/, '')}${subpath}`
  url.search = ''
  url.hash = ''
  return url.toString()
}
