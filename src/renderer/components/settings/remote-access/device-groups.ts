import type { DevicePublic } from '@shared/types/generated/protocol'
import { isCompatDevice } from '@/hooks/device-trust-helpers'

/** A device not seen for longer than this sits in the "not seen in 30 days" row. */
export const STALE_AFTER_MS = 30 * 86_400_000

/** The Devices section's groups (build contract, data shape 3). */
export interface DeviceGroups {
  /** This device first, then the most recently seen. Pending devices included. */
  active: DevicePublic[]
  /** Not seen in 30 days, never this device or an old access link one. */
  stale: DevicePublic[]
  /** On an old access link (the server token). */
  legacy: DevicePublic[]
  /** Removed or denied devices, listed only under History. */
  removedCount: number
}

export function isRemovedDevice(device: DevicePublic): boolean {
  return device.revoked || device.approval === 'rejected'
}

const newestFirst = (a: DevicePublic, b: DevicePublic): number => b.lastSeen - a.lastSeen

/**
 * Split the host's device list for the Devices section. The Rune twin is
 * `model::device_groups::group_devices`; both replay
 * `src/shared/remote-access/device-groups-vectors.json`.
 */
export function groupDevices(
  devices: readonly DevicePublic[],
  now: number,
  thisDeviceId: string | null
): DeviceGroups {
  const groups: DeviceGroups = { active: [], stale: [], legacy: [], removedCount: 0 }
  for (const device of devices) {
    if (isRemovedDevice(device)) groups.removedCount += 1
    else if (isCompatDevice(device) || device.requiresTokenRotation) groups.legacy.push(device)
    else if (device.id !== thisDeviceId && now - device.lastSeen > STALE_AFTER_MS)
      groups.stale.push(device)
    else groups.active.push(device)
  }
  groups.active.sort(
    (a, b) => Number(b.id === thisDeviceId) - Number(a.id === thisDeviceId) || newestFirst(a, b)
  )
  groups.stale.sort(newestFirst)
  groups.legacy.sort(newestFirst)
  return groups
}
