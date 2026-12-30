import { remoteAccessStatus, remoteAccessStatusWord } from '@shared/remote-access/status'

export interface FleetStatusLike {
  online: boolean
  e2eeOnly: boolean
  routes: ReadonlyArray<{ kind: string; url?: string }>
}

export const TROUPE_CONNECT_PAGE_ID = 'troupe-connect'

/**
 * Another computer's status word, from the shared vocabulary
 * (`remoteAccessStatus`, #2840 spec 5.2). The route is never part of it.
 */
export function humanFleetStatus(host: FleetStatusLike): string {
  return remoteAccessStatusWord(
    remoteAccessStatus({
      isThisComputer: false,
      adminOff: false,
      linked: true,
      online: host.online,
      directRoute: false,
      needsYou: false,
      linkLost: false
    })
  )
}

export function planSummaryLabel(plan: string, activeHosts: number, maxHosts: number): string {
  const tier = plan === 'pro' ? 'Pro' : plan === 'team' ? 'Team' : 'Free'
  return `${tier} · ${activeHosts} of ${maxHosts} computers`
}

/** What the hosted link page says when a `troupe-server connect` link cannot be used. */
export function hostLinkErrorMessage(code: string): string {
  switch (code) {
    case 'NOT_FOUND':
      return 'This link is not valid for your account. Run troupe-server connect on the computer again and open the new link.'
    case 'REQUEST_EXPIRED':
      return 'This link expired or was already used. Run troupe-server connect on the computer again for a new link.'
    case 'TOO_MANY_ATTEMPTS':
      return 'Too many invalid links. Wait a few minutes, then open the newest link again.'
    case 'HOST_LIMIT_EXCEEDED':
      return 'Your plan has no room for another computer. Disconnect one under Your computers, then run troupe-server connect again.'
    case 'HOST_KEY_MISMATCH':
      return 'This computer has a new identity since it was last linked. Disconnect it under Your computers, then run troupe-server connect again.'
    case 'HOST_OWNERSHIP_CONFLICT':
      return 'This computer is linked to another account. Unlink it there first, then run troupe-server connect again.'
    default:
      return 'Could not reach Troupe Connect. Check your connection and reload this page.'
  }
}
