/**
 * Parity surfaces for device trust (unit d9 / #2381): paired devices list,
 * pairing QR/code panel, revoke confirmation dialog, and full-screen pending
 * approval / rejected gates.
 *
 * Kept under `tools/parity/surfaces/device-trust/` so `tools/parity/surfaces/index.ts`
 * retains exact inventory parity with `src/renderer/` on `dev` until the React
 * half (unit d8) merges into `dev`.
 */

import type { Surface } from '../../types'
import { click, DASHBOARD, label, see, step } from '../dsl'

const openPreferences = click(label('Settings'))
const openAbout = click(label('About'))
const PREFERENCES = step('b-preferences', [openPreferences], see('Preferences', 'Interface zoom'))

/** Literal copy contract shared 1:1 by React (d8) and Rune (d9). */
export const DEVICE_TRUST_COPY_PARITY = {
  adminOff: 'Turned off by your administrator',
  adminViewOnly: 'Limited to view-only by your administrator',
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
  statePending: 'Pending approval',
  stateApproved: 'Approved',
  stateRevoked: 'Revoked',
  stateRejected: 'Rejected',
  secureContextTitle: 'Secure connection required for device pairing'
} as const

export const DEVICE_TRUST_SURFACES: Surface[] = [
  {
    id: 'device-trust.paired-devices',
    area: 'settings',
    title: 'Paired devices list in Settings → About',
    source: { screen: 'settings', name: 'app:about-paired-devices' },
    steps: [
      DASHBOARD,
      PREFERENCES,
      step(
        'c-paired-devices',
        [openAbout],
        process.env.TROUPE_REMOTE_POLICY === 'off'
          ? see('Paired devices', DEVICE_TRUST_COPY_PARITY.adminOff)
          : see('Paired devices', 'Manage devices that can connect to this Troupe host.')
      )
    ]
  },
  {
    id: 'device-trust.pairing-qr',
    area: 'settings',
    title: 'Device pairing QR and access choice',
    source: { screen: 'settings', name: 'app:about-pairing-qr' },
    steps: [
      DASHBOARD,
      PREFERENCES,
      step('c-about', [openAbout], see('Paired devices', 'Pair a device')),
      step(
        'd-pairing-qr',
        [click(label('Pair a device', 'button'))],
        see(
          'Access',
          DEVICE_TRUST_COPY_PARITY.viewOnlyLabel,
          DEVICE_TRUST_COPY_PARITY.fullControlLabel,
          'Copy link'
        )
      )
    ]
  },
  {
    id: 'device-trust.revoke-confirm',
    area: 'settings',
    title: 'Revoke paired device confirm dialog',
    source: { overlay: ['pages/app-preferences/devices-section.tsx'] },
    blocked:
      'requires an approved paired device row in the seeded host; covered by Rune device_trust_tests.rs and React DeviceTrust.test.tsx',
    steps: []
  },
  {
    id: 'device-trust.pending-approval',
    area: 'dialogs',
    title: 'Waiting for approval full-screen gate',
    source: { screen: 'gate', name: 'DevicePendingScreen' },
    blocked:
      'the seeded matrix client signs in as an already-authorized device; covered by Rune device_trust_tests.rs and React DeviceTrust.test.tsx',
    steps: []
  },
  {
    id: 'device-trust.rejected',
    area: 'dialogs',
    title: 'This device was not approved full-screen gate',
    source: { screen: 'gate', name: 'DeviceRejectedScreen' },
    blocked:
      'requires an operator to reject a pending pairing request; covered by Rune device_trust_tests.rs and React DeviceTrust.test.tsx',
    steps: []
  }
]
