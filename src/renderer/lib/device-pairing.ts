import { consumePairingFragment } from './device-credential'

export const initialDevicePairing =
  typeof location === 'undefined' ? null : consumePairingFragment()
