import type { Check, Surface } from '../types'
import { click, DASHBOARD, label, see, step } from './dsl'

/** Literal copy contract shared 1:1 by React (p3 / #2530) and Rune (p4 / #2534). */
export const PUSH_COPY_PARITY = {
  toggleLabel: 'Push notifications on this device',
  hideContentLabel: 'Hide message content',
  insecure:
    'Notifications need a secure (HTTPS) address. Open Troupe through your tunnel address or HTTPS to turn them on.',
  iosNotInstalled:
    'On iPhone and iPad, add Troupe to your Home Screen first, then turn on notifications here.',
  adminOff: 'Turned off by your administrator',
  notApproved: 'Approve this device on the host before turning on push notifications.',
  unsupported: 'This browser does not support Web Push notifications.',
  denied:
    'Notifications are blocked in this browser. Allow them in your browser site settings, then try again.',
  hiddenTitle: 'Troupe',
  hiddenBodyNeedsYou: 'An agent needs you',
  hiddenBodyFinished: 'An agent finished'
} as const

const pushChecks = (): Check[] => {
  const checks: Check[] = [...see('Notifications', 'Notify when an agent chat needs you')]
  // React p3 (#2530) lands in parallel; enable push-control checks once both clients ship it
  // or when driving Rune directly with TROUPE_PUSH_PARITY=1.
  if (process.env.TROUPE_PUSH_PARITY === '1') {
    checks.push(...see(PUSH_COPY_PARITY.toggleLabel, PUSH_COPY_PARITY.hideContentLabel))
  }
  if (process.env.TROUPE_REMOTE_POLICY === 'off') {
    checks.push(...see(PUSH_COPY_PARITY.adminOff))
  }
  return checks
}

export const PUSH: Surface[] = [
  {
    id: 'notifications.push-move-confirm',
    area: 'notifications',
    title: 'Move push notifications here confirm',
    source: { overlay: ['pages/app-preferences/push-notifications-card.tsx'] },
    blocked:
      'opens only when push notifications are already registered with another saved host; the seeded device has no push registration',
    steps: []
  },
  {
    id: 'notifications.push',
    area: 'notifications',
    title: 'App preferences: Notifications & Web Push',
    source: { journey: 'push' },
    steps: [
      DASHBOARD,
      step('b-preferences', [click(label('Settings'))], see('Preferences', 'Notifications')),
      step('c-push', [], pushChecks())
    ]
  }
]
