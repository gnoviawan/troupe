import type { DeviceAccess, DevicePublic } from '@shared/types/generated/protocol'
import type { ChangesRefusal } from '@/lib/device-changes-request'

/**
 * Shared copy for device-trust UI (pairing QR, paired devices list, and the
 * pending/rejected approval screens) so React and Rune keep 1:1 parity.
 */
export const DEVICE_TRUST_COPY = {
  adminOff: 'Turned off by your administrator',
  adminViewOnly: 'Limited to view-only by your administrator',
  pairingNotAllowed: "This device isn't allowed to pair new devices.",
  pairingUnavailable:
    'Pairing is unavailable until a LAN listener or tunnel is running. While End-to-end encrypted relay only is on in Troupe Connect, sign in to Troupe Connect on the other device instead.',
  pairingRelayOnly:
    'End-to-end encrypted relay only (Troupe Connect > Advanced) keeps the tunnel off, so this computer cannot show a pairing code. To add a device, sign in to Troupe Connect on it.',
  pairingNetworkError: 'Could not reach the server to create a pairing code.',
  devicesNotAllowed: "This device isn't allowed to manage paired devices.",
  devicesLoadError: 'Could not load paired devices.',
  devicesActionError: 'Could not update device trust. Try again.',
  approvalCodeInvalid: 'Approval code does not match.',
  cancelPendingError: 'Could not clear the pending device credential. Try again.',
  emptyTitle: 'No paired devices',
  emptyDescription: 'Devices that scan a pairing QR code appear here.',
  waitingTitle: 'Waiting for approval',
  waitingDescription: 'Confirm this code matches on a trusted device, then approve access.',
  rejectedTitle: 'This device was not approved',
  rejectedDescription:
    'This pairing request was rejected. Ask a trusted device for a new pairing code to try again.',
  fullControlLabel: 'Full control',
  viewOnlyLabel: 'View only',
  thisDeviceBadge: 'This device',
  changeToFullControl: 'Change to Full control',
  changeToViewOnly: 'Change to View only',
  selfViewOnlyConfirmTitle: 'Change this device to View only?',
  selfViewOnlyConfirmLabel: 'Change this device to View only',
  compatAccessLocked:
    'Legacy token clients keep their access. To change it, revoke this device, then sign in to Troupe Connect on it.',
  statePending: 'Pending approval',
  stateApproved: 'Approved',
  stateRevoked: 'Revoked',
  stateRejected: 'Rejected',
  fullControlWarning:
    'This single-use link grants full control: prompt agents, run commands, and edit files. Share it only with devices you trust.',
  viewOnlyWarning:
    'This single-use link grants view-only access to live sessions on this server. Share it only with devices you trust.',
  changesApprove: 'Approve',
  changesDeny: 'Deny',
  changesCodePlaceholder: '6-digit code',
  makeChanges: 'Make changes',
  changesTooSoon: 'Wait a minute, then try again.',
  changesFailed: "Couldn't ask. Try again.",
  thisComputer: 'this computer'
} as const

/**
 * THIS device's status line while it is view only on a computer it opened
 * through Troupe Connect (everything but the open request, which shows
 * `banner.viewOnly.requested` and its code). Matches Rune's `changes_status_line`.
 */
export function formatChangesStatusLine(
  status: 'available' | 'asking' | 'refused',
  refusal: ChangesRefusal | null,
  hostName: string | null
): string {
  const host = hostName ?? DEVICE_TRUST_COPY.thisComputer
  if (status === 'available') return `View only on ${host}`
  if (status === 'asking') return `Asking ${host}…`
  switch (refusal) {
    case 'denied':
      return `${host} said no for now. Try again in a few minutes.`
    case 'too-soon':
      return DEVICE_TRUST_COPY.changesTooSoon
    case 'host-view-only':
      return `${host} lets devices view only. Change it on ${host} in Settings > Remote access.`
    case 'admin-view-only':
      return DEVICE_TRUST_COPY.adminViewOnly
    case 'busy':
      return `Too many devices are waiting for ${host}. Try again later.`
    default:
      return DEVICE_TRUST_COPY.changesFailed
  }
}

/** Device list Row B title for a device asking to make changes. Matches Rune's `changes_request_title`. */
export function formatChangesRequestTitle(name: string): string {
  return `${name} wants to make changes`
}

/** Row B line naming the code the owner checks on the device. Matches Rune's `changes_request_check`. */
export function formatChangesRequestCheck(name: string, code: string): string {
  return `Check that ${name} shows ${code}.`
}

/** Accessible name of the code field when this computer missed the request's code. */
export function formatChangesCodeLabel(name: string): string {
  return `Code shown on ${name}`
}

/** Toast on the device once the owner approved it. Matches Rune's `changes_approved_toast`. */
export function formatChangesApprovedToast(hostName: string): string {
  return `You can make changes on ${hostName} now.`
}

/**
 * Warning shown before THIS device lowers itself to view-only, which drops its
 * own full control (including managing paired devices). Matches Rune's
 * `self_view_only_confirm_message`.
 */
export function formatSelfViewOnlyConfirmMessage(name: string): string {
  return `Warning: ${name} is this device. Changing it to View only will reconnect your session and remove its full control, including managing paired devices. Only another full-control device can change it back.`
}

export type DeviceTrustErrorKind =
  | 'policy-off'
  | 'not-allowed'
  | 'unavailable'
  | 'invalid-code'
  | 'network'

export interface ClassifiedDeviceTrustError {
  kind: DeviceTrustErrorKind
  message: string
  code: string | null
}

function readErrorCode(error: unknown): string | null {
  if (typeof error === 'object' && error !== null && 'code' in error) {
    const code = (error as { code?: unknown }).code
    if (typeof code === 'string' && code.length > 0) return code
  }
  return null
}

export function classifyDeviceTrustError(
  error: unknown,
  scope: 'pairing' | 'devices' | 'action'
): ClassifiedDeviceTrustError {
  const code = readErrorCode(error)
  if (code === 'REMOTE_POLICY_OFF') {
    return { kind: 'policy-off', message: DEVICE_TRUST_COPY.adminOff, code }
  }
  if (
    code === 'PAIRING_NOT_AUTHORIZED' ||
    code === 'DEVICE_MANAGEMENT_FORBIDDEN' ||
    code === 'forbidden' ||
    code === 'permission_denied'
  ) {
    return {
      kind: 'not-allowed',
      message:
        scope === 'pairing'
          ? DEVICE_TRUST_COPY.pairingNotAllowed
          : DEVICE_TRUST_COPY.devicesNotAllowed,
      code
    }
  }
  if (code === 'REMOTE_POLICY_VIEW_ONLY') {
    return { kind: 'not-allowed', message: DEVICE_TRUST_COPY.adminViewOnly, code }
  }
  if (code === 'DEVICE_ACCESS_COMPAT_UNSUPPORTED') {
    return { kind: 'not-allowed', message: DEVICE_TRUST_COPY.compatAccessLocked, code }
  }
  if (code === 'PAIRING_UNAVAILABLE') {
    return { kind: 'unavailable', message: DEVICE_TRUST_COPY.pairingUnavailable, code }
  }
  if (code === 'DEVICE_APPROVAL_CODE_INVALID') {
    return { kind: 'invalid-code', message: DEVICE_TRUST_COPY.approvalCodeInvalid, code }
  }
  return {
    kind: 'network',
    message:
      scope === 'pairing'
        ? DEVICE_TRUST_COPY.pairingNetworkError
        : scope === 'devices'
          ? DEVICE_TRUST_COPY.devicesLoadError
          : DEVICE_TRUST_COPY.devicesActionError,
    code
  }
}

export function formatPairingCountdown(remainingMs: number): string {
  const totalSeconds = Math.max(0, Math.ceil(remainingMs / 1000))
  const minutes = Math.floor(totalSeconds / 60)
  const seconds = totalSeconds % 60
  return `Expires in ${minutes}:${String(seconds).padStart(2, '0')}`
}

export type DeviceDisplayState = 'pending' | 'approved' | 'rejected' | 'revoked'

export function deviceDisplayState(device: DevicePublic): DeviceDisplayState {
  if (device.revoked) return 'revoked'
  if (device.approval === 'pending') return 'pending'
  if (device.approval === 'rejected') return 'rejected'
  return 'approved'
}

export function formatDeviceAccess(access: DeviceAccess): string {
  return access === 'full-control'
    ? DEVICE_TRUST_COPY.fullControlLabel
    : DEVICE_TRUST_COPY.viewOnlyLabel
}

/** The access a "Change access" action switches an approved device to. */
export function toggledDeviceAccess(access: DeviceAccess): DeviceAccess {
  return access === 'full-control' ? 'view-only' : 'full-control'
}

/**
 * Whether `device` is a legacy compatibility (token) client. Its legacy
 * sockets bypass the host's registry-backed access guard, so the host refuses
 * access changes for it and the device list does not offer them.
 */
export function isCompatDevice(device: Pick<DevicePublic, 'compat' | 'origin'>): boolean {
  return device.compat === true || device.origin === 'compat'
}

/**
 * Whether a removed device can be restored. Mirrors the host's
 * `devices.restore` rule: only a revoked, approved, signed device. A pending
 * device has no approval code left and a denied one would stay refused.
 */
export function canRestoreDevice(
  device: Pick<DevicePublic, 'revoked' | 'approval' | 'compat' | 'origin'>
): boolean {
  return device.revoked && device.approval === 'approved' && !isCompatDevice(device)
}

/** Label of the "Change access" action for a device that currently has `access`. */
export function formatChangeAccessAction(access: DeviceAccess): string {
  return access === 'full-control'
    ? DEVICE_TRUST_COPY.changeToViewOnly
    : DEVICE_TRUST_COPY.changeToFullControl
}

export function formatDeviceState(state: DeviceDisplayState): string {
  switch (state) {
    case 'pending':
      return DEVICE_TRUST_COPY.statePending
    case 'approved':
      return DEVICE_TRUST_COPY.stateApproved
    case 'revoked':
      return DEVICE_TRUST_COPY.stateRevoked
    case 'rejected':
      return DEVICE_TRUST_COPY.stateRejected
  }
}

export function formatDeviceLastSeen(timestampMs: number, now = Date.now()): string {
  if (!Number.isFinite(timestampMs) || timestampMs <= 0) return 'Unknown'
  const diff = Math.max(0, now - timestampMs)
  if (diff < 60_000) return 'Just now'
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)}m ago`
  if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)}h ago`
  return new Date(timestampMs).toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
    year: 'numeric'
  })
}

const STATE_SORT_ORDER: Record<DeviceDisplayState, number> = {
  pending: 0,
  approved: 1,
  rejected: 2,
  revoked: 3
}

export function sortDevices(
  devices: readonly DevicePublic[],
  currentDeviceId: string | null
): DevicePublic[] {
  return [...devices].sort((a, b) => {
    const rankDiff =
      STATE_SORT_ORDER[deviceDisplayState(a)] - STATE_SORT_ORDER[deviceDisplayState(b)]
    if (rankDiff !== 0) return rankDiff
    if (currentDeviceId) {
      if (a.id === currentDeviceId && b.id !== currentDeviceId) return -1
      if (b.id === currentDeviceId && a.id !== currentDeviceId) return 1
    }
    return b.lastSeen - a.lastSeen
  })
}
