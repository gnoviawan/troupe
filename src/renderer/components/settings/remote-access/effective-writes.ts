import type { DeviceAccess } from '@shared/types/generated/protocol'
import type { ServerRemotePolicy } from '@/lib/tauri-runtime'

/**
 * Whether devices may make changes, the one value the status line, the
 * "Let my devices make changes" switch and every device row show. The host's
 * setting already includes `--allow-remote-writes` (and a saved choice that
 * overrides it); administrator policy caps it. `null` while either is
 * unknown, so no surface claims an answer before the host gave one.
 */
export function effectiveHostWrites(
  policy: ServerRemotePolicy,
  hostWrites: boolean | null
): boolean | null {
  if (policy === 'off' || policy === 'view-only') return false
  if (policy !== 'unrestricted') return null
  return hostWrites
}

/** The access a device row shows: Make changes only while the host allows it. */
export function shownDeviceAccess(access: DeviceAccess, writes: boolean | null): DeviceAccess {
  return writes === true ? access : 'view-only'
}
