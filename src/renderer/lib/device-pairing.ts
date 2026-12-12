import { normalizeRouteUrl } from './active-remote-route'
import { consumePairingFragment, type PairingFragment } from './device-credential'
import { getActiveHostId, setActiveHostId } from './host-context'
import { isHostedWebClient } from './troupe-connect/hosted-mode'

export type InitialDevicePairing = PairingFragment

export interface RelayPairingTarget {
  hostId: string
  publicSpki: string
  /** Connect origin; the saved `relay` route expands it to `/v1/relay/{hostId}`. */
  relayUrl: string
}

/**
 * The relay target of a pairing link (#2840 H3), or `null` for a direct
 * (LAN/tunnel) link. A relay must be HTTPS, except a loopback Connect server
 * in development.
 */
export function relayPairingTarget(pairing: PairingFragment | null): RelayPairingTarget | null {
  if (!pairing?.spki || !pairing.relay) return null
  const relayUrl = normalizeRouteUrl(pairing.relay)
  if (!relayUrl) return null
  const { protocol, hostname } = new URL(relayUrl)
  const loopback = hostname === 'localhost' || hostname === '127.0.0.1' || hostname === '[::1]'
  if (protocol !== 'https:' && !loopback) return null
  return { hostId: pairing.hostId, publicSpki: pairing.spki, relayUrl }
}

/**
 * Make a relay pairing link's host the active host before anything mounts, so
 * the hosted web app skips its computer list and connects to that host. A
 * troupe-server origin keeps pairing with itself. Returns the selected host id.
 */
export function selectRelayPairingHost(pairing: PairingFragment | null): string | null {
  const target = relayPairingTarget(pairing)
  if (!target || !isHostedWebClient()) return null
  if (getActiveHostId() !== target.hostId) setActiveHostId(target.hostId)
  return target.hostId
}

export const initialDevicePairing: InitialDevicePairing | null =
  typeof location === 'undefined' ? null : consumePairingFragment()

selectRelayPairingHost(initialDevicePairing)

let activeInitialDevicePairing: InitialDevicePairing | null = initialDevicePairing

/** Current unconsumed QR pairing fragment captured at page load, if any. */
export function getInitialDevicePairing(): InitialDevicePairing | null {
  return activeInitialDevicePairing
}

/** Clear the page-load pairing fragment once consumed, cancelled, or rejected. */
export function clearInitialDevicePairing(): void {
  activeInitialDevicePairing = null
}

/** @internal Test helper to simulate landing on a `#pair=` URL. */
export function _setInitialDevicePairingForTesting(pairing: InitialDevicePairing | null): void {
  activeInitialDevicePairing = pairing
}
