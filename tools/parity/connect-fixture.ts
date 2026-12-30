/**
 * A signed-in Troupe Connect account for the surfaces of Your computers (the
 * web home, `HostedFleetLobby` and Rune's `first_run_fleet`): the session a
 * browser keeps, and the account's API answered in the page by route
 * interception, so no Connect server runs. The account holds two computers,
 * one online and one offline since ten minutes before the world's clock.
 */

import type { BrowserContext, Route } from 'playwright'

export const CONNECT_URL = 'https://connect.parity.test'
export const CONNECT_LOGIN = 'octo'
const RELAY = /^wss?:\/\/connect\.parity\.test\//

/** The session both clients keep in `localStorage` (React `session-cache.ts`, Rune `session_store`). */
export const CONNECT_SESSION_KEY = 'troupe.connect.session.v1'

export function connectSessionStorage(): Record<string, string> {
  return {
    [CONNECT_SESSION_KEY]: JSON.stringify({
      connectUrl: CONNECT_URL,
      sessionToken: 'tcs_parity',
      issuerPublicSpki: '',
      user: { githubUserId: 7, githubLogin: CONNECT_LOGIN, avatarUrl: null }
    })
  }
}

function fleet(clock: number) {
  const host = (hostId: string, online: boolean, lastSeenAtMs: number, repos: number) => ({
    hostId,
    displayName: hostId,
    publicSpki: '',
    e2eeOnly: false,
    online,
    relayConnected: online,
    lastSeenAtMs,
    managedHostname: null,
    routes: [{ kind: 'relay', url: CONNECT_URL, source: 'advertised' }],
    repos: Array.from({ length: repos }, (_, i) => `${CONNECT_LOGIN}/repo-${i}`)
  })
  return {
    user: { githubUserId: 7, githubLogin: CONNECT_LOGIN, avatarUrl: null },
    entitlement: { plan: 'free', maxHosts: 3, activeHosts: 2 },
    issuerPublicSpki: '',
    hosts: [host('contabo', true, clock, 8), host('HOME', false, clock - 10 * 60_000, 10)],
    pendingRequests: []
  }
}

async function answer(route: Route, clock: number): Promise<void> {
  const request = route.request()
  const origin = request.headers().origin ?? '*'
  const cors = {
    'access-control-allow-origin': origin,
    'access-control-allow-credentials': 'true',
    'access-control-allow-methods': 'GET, POST, DELETE, OPTIONS',
    'access-control-allow-headers': request.headers()['access-control-request-headers'] ?? '*'
  }
  if (request.method() === 'OPTIONS') {
    await route.fulfill({ status: 204, headers: cors })
    return
  }
  const json = (status: number, body: unknown) =>
    route.fulfill({
      status,
      headers: cors,
      contentType: 'application/json',
      body: JSON.stringify(body)
    })
  const { pathname } = new URL(request.url())
  if (pathname === '/v1/meta') {
    // The page is the hosted app: Rune draws Your computers, not one computer's sign-in.
    return json(200, {
      connectPublicUrl: CONNECT_URL,
      appPublicUrl: origin,
      issuerPublicSpki: '',
      defaultMaxHosts: 3,
      proMaxHosts: 10,
      devAuthEnabled: false
    })
  }
  if (pathname === '/v1/fleet') return json(200, fleet(clock))
  if (pathname.startsWith('/v1/github/')) return json(200, { repos: [] })
  if (pathname === '/v1/grants')
    return json(200, { grant: 'parity-grant', expiresAtMs: clock + 60_000 })
  return json(404, { code: 'NOT_FOUND', error: 'not in the parity fixture' })
}

/**
 * Answer the account's API in every page of `context`. The relay accepts a
 * computer's socket and never answers, so an opened computer stays connecting.
 */
export async function routeConnect(context: BrowserContext, clock: number): Promise<void> {
  await context.route(`${CONNECT_URL}/**`, (route) => answer(route, clock))
  await context.routeWebSocket(RELAY, () => {})
}
