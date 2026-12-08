/**
 * Parity surfaces for device trust (unit d9 / #2381): paired devices list,
 * pairing QR/code panel, revoke confirmation dialog, and full-screen pending
 * approval / rejected gates.
 *
 * Uses `journey` sources so these surfaces register in `SURFACES` and
 * `RUNE_SHELL_SURFACES` alongside the React implementation (#2527).
 */

import type { Surface } from '../../types'
import { click, DASHBOARD, label, see, step, txt, wait, wheel } from '../dsl'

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
    source: { journey: 'device-trust' },
    steps: [
      DASHBOARD,
      PREFERENCES,
      step(
        'c-paired-devices',
        [openAbout],
        process.env.TROUPE_REMOTE_POLICY === 'off'
          ? see('Paired devices', DEVICE_TRUST_COPY_PARITY.adminOff)
          : see('Paired devices', 'Manage devices that can connect to this Troupe host.')
      ),
      step(
        'd-paired-devices-visible',
        [wheel(txt('Tunnel address'), 1200), wait(200)],
        process.env.TROUPE_REMOTE_POLICY === 'off'
          ? see('Paired devices', DEVICE_TRUST_COPY_PARITY.adminOff)
          : see('Paired devices', 'Manage devices that can connect to this Troupe host.', 'Refresh')
      )
    ]
  },
  {
    id: 'device-trust.pairing-qr',
    area: 'settings',
    title: 'Device pairing QR and access choice',
    source: { journey: 'device-trust' },
    blocked:
      'seeded parity world runs a loopback-only server without a LAN listener or tunnel route (pairing.create returns PAIRING_UNAVAILABLE) and uses a 6-hour-ahead frozen clock; covered by Rune device_trust_tests.rs and React DeviceTrust.test.tsx',
    steps: []
  },
  {
    id: 'device-trust.revoke-confirm',
    area: 'settings',
    title: 'Revoke paired device confirm dialog',
    source: { journey: 'device-trust' },
    blocked:
      'requires an approved paired device row in the seeded host; covered by Rune device_trust_tests.rs and React DeviceTrust.test.tsx',
    steps: []
  },
  {
    id: 'device-trust.pending-approval',
    area: 'dialogs',
    title: 'Waiting for approval full-screen gate',
    source: { journey: 'device-trust' },
    blocked:
      'the seeded matrix client signs in as an already-authorized device; covered by Rune device_trust_tests.rs and React DeviceTrust.test.tsx',
    steps: []
  },
  {
    id: 'device-trust.rejected',
    area: 'dialogs',
    title: 'This device was not approved full-screen gate',
    source: { journey: 'device-trust' },
    blocked:
      'requires an operator to reject a pending pairing request; covered by Rune device_trust_tests.rs and React DeviceTrust.test.tsx',
    steps: []
  }
]
