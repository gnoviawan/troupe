import { resolveCurrentHostId, resolveEnv } from './push-internal'
import { hideContentStorageKey, readStoredSubscriptionForHost } from './push-storage'
import type { PushEnvironment } from './push-types'

/** Hide message content defaults to ON for privacy, scoped per authenticated host. */
export function readPushHideContent(env?: PushEnvironment): boolean {
  const resolved = resolveEnv(env)
  const { storage } = resolved
  if (!storage) return true
  const hostId = resolveCurrentHostId(resolved, resolved.transport)
  try {
    const raw = storage.getItem(hideContentStorageKey(hostId))
    if (raw === 'false') return false
    if (raw === 'true') return true
    const stored = readStoredSubscriptionForHost(storage, hostId)
    return stored ? stored.hideContent : true
  } catch {
    return true
  }
}

export function writePushHideContent(
  hideContent: boolean,
  env?: PushEnvironment,
  hostIdOverride?: string | null
): void {
  const resolved = resolveEnv(env)
  const { storage } = resolved
  if (!storage) return
  const hostId =
    hostIdOverride !== undefined
      ? hostIdOverride
      : resolveCurrentHostId(resolved, resolved.transport)
  try {
    storage.setItem(hideContentStorageKey(hostId), hideContent ? 'true' : 'false')
  } catch {
    // Ignore storage write errors.
  }
}
