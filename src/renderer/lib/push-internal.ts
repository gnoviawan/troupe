import { AcpTransportError, getAcpTransport } from './acp-transport'
import type { PushMoveRecoveryResult } from './push-move'
import { runDeduplicatedMoveRecovery } from './push-move'
import { findOtherActiveEndpointOwners, type PushMoveInProgress } from './push-storage'
import { resolvePushSupportEnv } from './push-support'
import type { PushClientTransport, PushEnvironment, PushHostRef } from './push-types'
import { savedHostsStore } from './saved-hosts'

/** Resolve the support environment plus the optional host transport. */
export function resolveEnv(overrides?: PushEnvironment) {
  return {
    ...resolvePushSupportEnv(overrides),
    transport: overrides?.transport ?? null
  }
}

export function defaultTransport(): PushClientTransport {
  const transport = getAcpTransport()
  if (!transport.pushConfig || !transport.pushSubscribe || !transport.pushUnsubscribe) {
    throw new AcpTransportError('PUSH_UNSUPPORTED', 'Push transport is not available on this host')
  }
  return {
    pushConfig: () => transport.pushConfig!(),
    pushSubscribe: (payload) => transport.pushSubscribe!(payload),
    pushUnsubscribe: (payload) => transport.pushUnsubscribe!(payload),
    getAuthenticatedHostId: () => transport.getAuthenticatedHostId?.() ?? null
  }
}

export function tryDefaultTransport(): PushClientTransport | null {
  try {
    return defaultTransport()
  } catch {
    return null
  }
}

export function resolveCurrentHostId(
  resolved: ReturnType<typeof resolveEnv>,
  transport?: PushClientTransport | null
): string | null {
  if (resolved.hasExplicitHostId) {
    return resolved.hostId
  }
  const fromTransport = transport?.getAuthenticatedHostId?.() ?? null
  if (fromTransport) return fromTransport
  if (!resolved.transport) {
    return getAcpTransport().getAuthenticatedHostId?.() ?? null
  }
  return null
}

export async function resolveHostDisplayName(
  hostId: string,
  fallbackName: string | undefined,
  resolved: ReturnType<typeof resolveEnv>
): Promise<string> {
  try {
    const lookedUp = resolved.resolveHostName
      ? await resolved.resolveHostName(hostId)
      : (await savedHostsStore().getHost(hostId))?.displayName
    if (typeof lookedUp === 'string' && lookedUp.trim().length > 0) {
      return lookedUp.trim()
    }
  } catch {
    // Saved-hosts store unavailable; fall back to cached name or host id.
  }
  return fallbackName && fallbackName.trim().length > 0 ? fallbackName.trim() : hostId
}

export async function resolveOtherActiveHostRef(
  resolved: ReturnType<typeof resolveEnv>,
  hostId: string,
  endpoint: string
): Promise<PushHostRef | null> {
  const { owners, hasUnattributedLegacy } = findOtherActiveEndpointOwners(
    resolved.storage,
    hostId,
    endpoint
  )
  if (owners.length > 0) {
    const primary = owners[0]
    const hostName = await resolveHostDisplayName(primary.hostId, primary.hostName, resolved)
    return { hostId: primary.hostId, hostName }
  }
  if (hasUnattributedLegacy) {
    return { hostId: '', hostName: 'another host' }
  }
  return null
}

export function extractErrorCode(error: unknown): string | undefined {
  if (error instanceof AcpTransportError) return error.code
  if (error && typeof error === 'object' && 'code' in error && typeof error.code === 'string') {
    return error.code
  }
  return undefined
}

export function runInterruptedMoveRecovery(
  resolved: ReturnType<typeof resolveEnv>,
  transport: PushClientTransport | null
): Promise<{ move: PushMoveInProgress; result: PushMoveRecoveryResult } | null> {
  return runDeduplicatedMoveRecovery({
    storage: resolved.storage,
    serviceWorker: resolved.serviceWorker,
    origin: resolved.origin,
    getCurrentHostAndTransport: () => {
      const activeTransport = transport ?? tryDefaultTransport()
      return {
        currentHostId: resolveCurrentHostId(resolved, activeTransport),
        currentTransport: activeTransport
      }
    },
    registerSubscriptionForHost: resolved.registerSubscriptionForHost,
    unregisterSubscriptionForHost: resolved.unregisterSubscriptionForHost
  })
}
