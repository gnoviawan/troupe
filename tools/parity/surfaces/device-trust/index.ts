/**
 * Parity surfaces for device trust (unit d9 / #2381): paired devices list (Settings → Remote access → Devices),
 * pairing QR/code panel, revoke confirmation dialog, and full-screen pending
 * approval / rejected gates.
 *
 * Uses `journey` sources so these surfaces register in `SURFACES` and
 * `RUNE_SHELL_SURFACES` alongside the React implementation (#2527).
 */

import { spawnSync } from 'node:child_process'
import type { Surface } from '../../types'
import type { World } from '../../world'
import { click, DASHBOARD, label, see, step, txt, wait, wheel } from '../dsl'

const openPreferences = click(label('Settings'))
const openRemoteAccess = click(label('Remote access'))
const PREFERENCES = step('b-preferences', [openPreferences], see('Preferences', 'Interface zoom'))

/** Settings → Remote access → Devices: the approval switch (#2869 Rune, #2870 React). */
const APPROVAL = 'Require approval for new devices'

/** Sets the host setting the way a headless owner does, so each run starts from a known state. */
async function setDeviceApproval(world: World, require: boolean): Promise<void> {
  const { binary, stateDir, home } = world.server
  const args = ['devices', 'approval', require ? 'on' : 'off', '--state-dir', stateDir]
  const run = spawnSync(binary, args, { env: { ...process.env, HOME: home }, encoding: 'utf8' })
  if (run.status !== 0)
    throw new Error(`troupe-server ${args.join(' ')}: ${run.stderr || run.stdout}`)
}

/** The Devices card with the approval row, scrolled up under the section title. */
const approvalSteps = (state: 'off' | 'on') => [
  DASHBOARD,
  PREFERENCES,
  step('c-remote-access', [click(label('Remote access'))], see('Remote access')),
  step(
    `d-approval-${state}`,
    [wheel(txt('Let my devices make changes'), 400), wait(300)],
    see('Let my devices make changes', APPROVAL)
  )
]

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

/** Copy of the Remote access page's Devices group (React `remote-access-copy.ts`, Rune `settings_remote_access_devices_view.rs`). */
const REMOTE_ACCESS_COPY = {
  devicesWrites: 'Let my devices make changes',
  devicesAdminOff: 'Your administrator turned off remote access.',
  devicesAdminViewOnly: 'Set to view only by your administrator.'
} as const

export const DEVICE_TRUST_SURFACES: Surface[] = [
  {
    id: 'device-trust.paired-devices',
    area: 'settings',
    title: 'Paired devices list in Settings → Remote access → Devices',
    source: { journey: 'device-trust' },
    steps: [
      DASHBOARD,
      PREFERENCES,
      step(
        'c-remote-access',
        [openRemoteAccess],
        process.env.TROUPE_REMOTE_POLICY === 'off'
          ? see('Devices', REMOTE_ACCESS_COPY.devicesAdminOff)
          : see('Devices', REMOTE_ACCESS_COPY.devicesWrites)
      ),
      step(
        'd-devices-visible',
        [wheel(txt('Devices'), 1200), wait(200)],
        process.env.TROUPE_REMOTE_POLICY === 'off'
          ? see('Devices', REMOTE_ACCESS_COPY.devicesAdminOff)
          : process.env.TROUPE_REMOTE_POLICY === 'view-only'
            ? see('Devices', REMOTE_ACCESS_COPY.devicesAdminViewOnly)
            : see('Devices', 'Add a device')
      )
    ]
  },
  {
    id: 'device-trust.device-approval',
    area: 'settings',
    title: 'Require approval for new devices switch in Settings → Remote access → Devices',
    source: { journey: 'device-trust' },
    prepare: (world) => setDeviceApproval(world, false),
    steps: approvalSteps('off')
  },
  {
    id: 'device-trust.device-approval-on',
    area: 'settings',
    title: 'Require approval for new devices, turned on from the host',
    source: { journey: 'device-trust' },
    prepare: (world) => setDeviceApproval(world, true),
    steps: approvalSteps('on')
  },
  {
    id: 'device-trust.new-device-notice',
    area: 'notifications',
    title: 'New device signed in toast with Revoke and Dismiss',
    source: { journey: 'device-trust' },
    blocked:
      'device.enrolled goes only to host-local or approved full-control sockets, and only after a connectGrant from a linked Troupe Connect issuer; the seeded host is unlinked and its matrix clients are view-only browsers (remote writes off, no host-local proof); covered by React use-new-device-notice.test.tsx and Rune settings_remote_access_approval_tests.rs',
    steps: []
  },
  {
    id: 'device-trust.view-only-banner',
    area: 'notifications',
    title: 'View only for now banner with the approve --code line',
    source: { journey: 'device-trust' },
    blocked:
      'shows only on a view-only device that opened this computer through Troupe Connect with an open change request; the seeded matrix clients sign in with the host token; covered by React DeviceChangesBanner.test.tsx and Rune device_trust_changes_tests.rs',
    steps: []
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
