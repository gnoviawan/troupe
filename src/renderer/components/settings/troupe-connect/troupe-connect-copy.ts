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

/** Warning shown while this linked host lets Connect devices only view. */
export const CONNECT_VIEW_ONLY_NOTICE = {
  title: 'Devices on Troupe Connect can only view',
  body: 'Turn on Allow full control above to let them make changes.'
} as const

/** The host-wide "Allow full control" row on this page (#2840). */
export const CONNECT_FULL_CONTROL_ROW = {
  id: 'troupe-connect-allow-full-control',
  label: 'Allow full control',
  description:
    'Let devices on Troupe Connect and remote access prompt agents, run commands, and edit files. Off: view only.'
} as const

/**
 * The status line of "This computer", in the same words as "Your computers"
 * ({@link humanFleetStatus}): the end-to-end encrypted relay reads
 * "Encrypted relay" in both places.
 */
export function thisComputerStatusLabel(
  linked: boolean,
  relayConnected: boolean,
  e2eeOnly: boolean
): string {
  if (!linked) return 'Not linked'
  if (!relayConnected) return 'Linked · Connecting'
  return e2eeOnly ? 'Online · Encrypted relay' : 'Online · Cloud'
}

/**
 * Whether Settings > Troupe Connect warns that Connect devices can only view:
 * the host is linked, the administrator policy is unrestricted (a view-only or
 * off policy already shows its own admin text), and the host's remote-writes
 * setting is known to be off. `null` (not read yet, or unreadable) hides it.
 */
export function showConnectViewOnlyNotice(
  linked: boolean,
  remotePolicy: string,
  hostWrites: boolean | null
): boolean {
  return linked && remotePolicy === 'unrestricted' && hostWrites === false
}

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
