import type { Check, Surface } from '../types'
import { click, DASHBOARD, label, see, step } from './dsl'

const pushChecks = (): Check[] => {
  const checks: Check[] = [...see('Notifications', 'Notify when an agent chat needs you')]
  // React p3 lands in parallel; enable strict push-control checks once both clients ship it
  // or when driving Rune directly with TROUPE_PUSH_PARITY=1.
  if (process.env.TROUPE_PUSH_PARITY === '1') {
    checks.push(...see('Push notifications on this device', 'Hide message content'))
  }
  if (process.env.TROUPE_REMOTE_POLICY === 'off') {
    checks.push(...see('Turned off by your administrator'))
  }
  return checks
}

export const PUSH: Surface[] = [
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
