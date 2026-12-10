export interface FleetStatusLike {
  online: boolean
  e2eeOnly: boolean
  routes: ReadonlyArray<{ kind: string; url?: string }>
}

export const TROUPE_CONNECT_PAGE_ID = 'troupe-connect'

export const TROUPE_CONNECT_ANCHORS = {
  account: 'troupe-connect-account',
  thisComputer: 'troupe-connect-this-computer',
  fleet: 'troupe-connect-fleet',
  e2eeOnly: 'troupe-connect-e2ee-only',
  workspaceFolder: 'troupe-connect-workspace-folder',
  serverUrl: 'troupe-connect-server-url'
} as const

export function humanFleetStatus(host: FleetStatusLike): string {
  if (!host.online) return 'Offline'
  const isHttpOrigin = typeof location !== 'undefined' && location.protocol === 'http:'
  if (isHttpOrigin && host.routes.some((r) => r.kind === 'lan')) return 'Online · Same Wi-Fi'
  if (
    host.routes.some(
      (r) =>
        r.kind === 'tailnet' &&
        (isHttpOrigin || r.url?.startsWith('https:') || r.url?.startsWith('wss:'))
    )
  ) {
    return 'Online · Tailnet'
  }
  return host.e2eeOnly ? 'Online · Encrypted relay' : 'Online · Cloud'
}

export function planSummaryLabel(plan: string, activeHosts: number, maxHosts: number): string {
  const tier = plan === 'pro' ? 'Pro' : plan === 'team' ? 'Team' : 'Free'
  return `${tier} · ${activeHosts} of ${maxHosts} computers`
}
