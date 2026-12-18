import type { RemoteAccessLamp } from '@shared/remote-access/status'
import type { DevicePublic } from '@shared/types/generated/protocol'
import type { HostReachability } from '@/components/HostSwitcherRow'
import { statusMeta } from '@/components/HostSwitcherRow'
import {
  fillCopy,
  REMOTE_ACCESS_COPY
} from '@/components/settings/remote-access/remote-access-copy'
import type { StatusCardState } from '@/components/settings/remote-access/StatusCard'
import { deviceDisplayState } from '@/hooks/device-trust-helpers'
import type { ConnectionChannelState } from '@/stores/connection-status-store'

/**
 * The Remote button and its popover (build contract 2026-12-18, slice A):
 * one row of the status table per state, the same words in both clients. The
 * Rune twin is `remote_access_popover.rs`; both test the same vectors.
 */

/** This window's link to the computer it shows. */
export type RemoteLink = 'live' | 'connecting' | 'offline'

/** The Share this computer section's state: one status-table row each. */
export type ShareState =
  | 'not-set-up'
  | 'connecting'
  | 'shared'
  | 'offline'
  | 'signed-out'
  | 'link-lost'
  | 'limit'
  | 'admin-off'

/** The one action a share state offers, when it has a button. */
export type ShareAction = 'set-up' | 'sign-in' | 'link-again' | 'limit'

const CHANNEL_RANK: Record<ConnectionChannelState, number> = {
  connected: 0,
  connecting: 1,
  reconnecting: 2,
  disconnected: 3,
  'host-offline': 4
}

/** The worse of the control and terminal channels, as one link state. */
export function remoteLink(
  control: ConnectionChannelState,
  terminal: ConnectionChannelState
): RemoteLink {
  const worst = CHANNEL_RANK[control] >= CHANNEL_RANK[terminal] ? control : terminal
  if (worst === 'connected') return 'live'
  if (worst === 'connecting' || worst === 'reconnecting') return 'connecting'
  return 'offline'
}

export function shareState(card: StatusCardState, link: RemoteLink): ShareState {
  if (link === 'offline') return 'offline'
  if (link === 'connecting') return 'connecting'
  switch (card) {
    case 'online':
    case 'online-view-only':
    case 'online-changes':
    case 'online-web-only':
      return 'shared'
    default:
      return card
  }
}

const SHARE_LAMP: Record<ShareState, RemoteAccessLamp> = {
  'not-set-up': 'muted',
  connecting: 'spinner',
  shared: 'connection',
  offline: 'muted',
  'signed-out': 'warning',
  'link-lost': 'warning',
  limit: 'warning',
  'admin-off': 'muted'
}

/** The Remote button's dot and label. A device asking turns it to warning. */
export function remoteButton(
  share: ShareState,
  asking: number
): { lamp: RemoteAccessLamp; label: string } {
  if (asking > 0) {
    return { lamp: 'warning', label: fillCopy('remote.button.asking', { n: asking }) }
  }
  return { lamp: SHARE_LAMP[share], label: REMOTE_ACCESS_COPY['remote.button'] }
}

export interface ShareLine {
  lamp: RemoteAccessLamp
  title: string
  body: string | null
  action: { kind: ShareAction; label: string } | null
}

export interface ShareVars {
  /** This computer's one name. */
  name: string
  /** The computer this window shows, for the offline line. */
  windowName: string
  /** The running web address while only it shares the computer. */
  webUrl: string | null
  limit: { n: number; max: number } | null
}

/** Title, line and action of the share section (the status table). */
export function shareLine(state: ShareState, vars: ShareVars): ShareLine {
  const name = { name: vars.name }
  const lamp = SHARE_LAMP[state]
  switch (state) {
    case 'not-set-up':
      return {
        lamp,
        title: REMOTE_ACCESS_COPY['status.notSetUp.title'],
        body: fillCopy('popover.share.off.body', name),
        action: { kind: 'set-up', label: REMOTE_ACCESS_COPY['popover.share.off.action'] }
      }
    case 'connecting':
      return {
        lamp,
        title: fillCopy('status.connecting.title', name),
        body: REMOTE_ACCESS_COPY['status.connecting.body'],
        action: null
      }
    case 'shared':
      return {
        lamp,
        title: fillCopy('popover.share.online.title', name),
        body: vars.webUrl ? fillCopy('status.onlineWebOnly.body', { url: vars.webUrl }) : null,
        action: null
      }
    case 'offline':
      return {
        lamp,
        title: fillCopy('status.offline.title', { name: vars.windowName }),
        body: fillCopy('status.offline.body', { name: vars.windowName }),
        action: null
      }
    case 'signed-out':
      return {
        lamp,
        title: REMOTE_ACCESS_COPY['status.signedOut.title'],
        body: null,
        action: { kind: 'sign-in', label: REMOTE_ACCESS_COPY['status.signedOut.action'] }
      }
    case 'link-lost':
      return {
        lamp,
        title: fillCopy('status.linkLost.title', name),
        body: REMOTE_ACCESS_COPY['status.linkLost.body'],
        action: { kind: 'link-again', label: REMOTE_ACCESS_COPY['status.linkLost.action'] }
      }
    case 'limit':
      return {
        lamp,
        title: fillCopy('status.limit.title', { n: vars.limit?.n ?? 0, max: vars.limit?.max ?? 0 }),
        body: null,
        action: { kind: 'limit', label: REMOTE_ACCESS_COPY['status.limit.action'] }
      }
    case 'admin-off':
      return {
        lamp,
        title: REMOTE_ACCESS_COPY['status.adminOff.title'],
        body: REMOTE_ACCESS_COPY['status.adminOff.action'],
        action: null
      }
  }
}

/** A device waiting to join that this computer holds a live code for. */
export interface JoinRequest {
  deviceId: string
  name: string
  code: string
}

/** Devices asking to join: pending, with the code the device shows. */
export function joinRequests(
  devices: readonly DevicePublic[],
  codes: Readonly<Record<string, string>>
): JoinRequest[] {
  return devices.flatMap((device) => {
    const code = codes[device.id]
    return deviceDisplayState(device) === 'pending' && code
      ? [{ deviceId: device.id, name: device.name, code }]
      : []
  })
}

/** "482 913": the six digits in two groups of three. */
export function formatJoinCode(code: string): string {
  return /^\d{6}$/.test(code) ? `${code.slice(0, 3)} ${code.slice(3)}` : code
}

/** What a computer row says after its name: This window, why it is offline, or its status. */
export function openRowNote(
  status: HostReachability,
  isThisWindow: boolean,
  lastSeenAt: number | null,
  now?: number
): { lamp: RemoteAccessLamp; note: string | null } {
  const meta = statusMeta(status, lastSeenAt, now)
  if (isThisWindow) return { lamp: meta.lamp, note: REMOTE_ACCESS_COPY['popover.open.thisWindow'] }
  if (status === 'offline')
    return { lamp: meta.lamp, note: REMOTE_ACCESS_COPY['popover.open.offline'] }
  if (status === 'online') return { lamp: meta.lamp, note: null }
  return { lamp: meta.lamp, note: meta.label }
}
