/**
 * One status vocabulary for every computer (#2840 spec section 5.2).
 *
 * Every surface that shows a host's remote-access status uses this function:
 * the Remote access status card, Your computers, the host picker, the
 * popover and the phone's computer list. The Rune client mirrors it as
 * `remote_access_status` in `apps/rune/crates/model/src/remote_access.rs`;
 * both read `status-vectors.json` in this folder, so the two cannot drift.
 *
 * The route ("Cloud", "Encrypted relay", "Same Wi-Fi", "Tailnet") is never
 * part of the status word. It shows only as the lock icon (end-to-end
 * encrypted only) and in the This computer detail line.
 */

export type RemoteAccessStatus =
  | 'online'
  | 'connecting'
  | 'offline'
  | 'not_set_up'
  | 'needs_you'
  | 'link_lost'
  | 'off'

/** The lamp per `docs/design/status.md`. `spinner` is a muted spinner, `none` no lamp. */
export type RemoteAccessLamp = 'connection' | 'spinner' | 'muted' | 'warning' | 'none'

export interface RemoteAccessStatusInput {
  /** The computer this client runs on (desktop local host, or the web page's host). */
  isThisComputer: boolean
  /** The administrator policy turned remote access off on this host. */
  adminOff: boolean
  /** Linked to a Troupe Connect account. */
  linked: boolean
  /** Reachable through at least one route (relay, web address or LAN). */
  online: boolean
  /** A web address or LAN listener is configured on this host. */
  directRoute: boolean
  /** Session expired, computer limit reached, or a device waits for approval. */
  needsYou: boolean
  /** Linked, but Troupe Connect no longer has a record of the host. */
  linkLost: boolean
}

export function remoteAccessStatus(host: RemoteAccessStatusInput): RemoteAccessStatus {
  if (host.adminOff) return 'off'
  if (host.linkLost) return 'link_lost'
  if (host.needsYou) return 'needs_you'
  if (host.online) return 'online'
  if (!host.isThisComputer) return 'offline'
  if (!host.linked && !host.directRoute) return 'not_set_up'
  return 'connecting'
}

export const REMOTE_ACCESS_STATUS_WORD: Record<RemoteAccessStatus, string> = {
  online: 'Online',
  connecting: 'Connecting',
  offline: 'Offline',
  not_set_up: 'Not set up',
  needs_you: 'Needs you',
  link_lost: 'Link lost',
  off: 'Off'
}

export const REMOTE_ACCESS_STATUS_LAMP: Record<RemoteAccessStatus, RemoteAccessLamp> = {
  online: 'connection',
  connecting: 'spinner',
  offline: 'muted',
  not_set_up: 'none',
  needs_you: 'warning',
  link_lost: 'warning',
  off: 'muted'
}

export function remoteAccessStatusWord(status: RemoteAccessStatus): string {
  return REMOTE_ACCESS_STATUS_WORD[status]
}

export function remoteAccessStatusLamp(status: RemoteAccessStatus): RemoteAccessLamp {
  return REMOTE_ACCESS_STATUS_LAMP[status]
}
