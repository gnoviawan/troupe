import { consumePairingFragment } from './device-credential'

export type InitialDevicePairing = NonNullable<ReturnType<typeof consumePairingFragment>>

export const initialDevicePairing: InitialDevicePairing | null =
  typeof location === 'undefined' ? null : consumePairingFragment()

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
