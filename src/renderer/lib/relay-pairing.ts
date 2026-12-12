/**
 * Pairing without GitHub over the Troupe Connect relay (#2840 H3).
 *
 * A relay pairing link opens the hosted web app at
 * `{app}/c/{hostId}/#pair=…&host=…&key=…&spki=…&relay=…`. Every secret is in
 * the fragment, which never reaches the app host or the Connect edge. This
 * module turns that link into the selected saved host:
 *
 * 1. the host id from the link becomes the active host before the workspace
 *    mounts (`selectRelayPairingHost` in `device-pairing.ts`), so the hosted
 *    computer list is skipped;
 * 2. before the transport looks the host up, the host is saved with its
 *    pinned public key and a manual `relay` route (`ensureRelayPairingHost`).
 *
 * The transport then races that route like any other relay route: the socket
 * runs the E2EE handshake pinned to `spki` and authenticates with the pairing
 * code (`DeviceAuth.hasPairingFor`). The `spki` is only trusted when its
 * fingerprint equals the link's `key`, the value the host signs pairing with.
 */

import { hostFingerprint } from './device-credential'
import {
  getInitialDevicePairing,
  type RelayPairingTarget,
  relayPairingTarget
} from './device-pairing'
import { logFrontendError } from './log-api'
import { savedHostsStore } from './saved-hosts'
import { isHostedWebClient } from './troupe-connect/hosted-mode'

const SOURCE = 'relay-pairing'

let pendingSave: { hostId: string; promise: Promise<void> } | null = null

/**
 * Save the relay pairing link's host before the transport reads it. A no-op
 * for any other host or link, and when this browser already pinned a
 * different key for the host (the handshake then fails as a key change).
 */
export function ensureRelayPairingHost(activeHostId: string): Promise<void> {
  const target = relayPairingTarget(getInitialDevicePairing())
  if (!target || target.hostId !== activeHostId || !isHostedWebClient()) {
    return Promise.resolve()
  }
  if (pendingSave?.hostId === target.hostId) return pendingSave.promise
  const pairing = getInitialDevicePairing()
  const promise = saveRelayPairingHost(target, pairing?.fingerprint ?? '')
  pendingSave = { hostId: target.hostId, promise }
  return promise
}

async function saveRelayPairingHost(
  target: RelayPairingTarget,
  fingerprint: string
): Promise<void> {
  try {
    if ((await hostFingerprint(target.publicSpki)) !== fingerprint) {
      void logFrontendError({
        level: 'warn',
        source: SOURCE,
        message: `Relay pairing link for host ${target.hostId} carries a key that does not match its fingerprint; not saving it`
      })
      return
    }
    const store = savedHostsStore()
    const existing = await store.getHost(target.hostId)
    await store.upsertHost(
      {
        id: target.hostId,
        displayName: existing?.displayName ?? 'Troupe computer',
        publicSpki: target.publicSpki,
        generation: 1
      },
      []
    )
    await store.addManualRoute(target.hostId, target.relayUrl, 'relay')
    void logFrontendError({
      level: 'info',
      source: SOURCE,
      message: `Opening relay pairing link: saved host ${target.hostId} with its Troupe Connect relay route`
    })
  } catch (error) {
    void logFrontendError({
      level: 'warn',
      source: SOURCE,
      message: `Could not save relay pairing host ${target.hostId}: ${
        error instanceof Error ? error.name : String(error)
      }`
    })
  }
}

/** @internal */
export function __resetRelayPairingForTesting(): void {
  pendingSave = null
}
