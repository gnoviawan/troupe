import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  _resetNotificationEventDedupeForTesting,
  claimNotificationEventId,
  hasNotifiedEventId,
  NOTIFICATION_DEDUPE_TTL_MS,
  recordPushNotificationEventId
} from '../chat-notify'
import {
  _resetNotificationPermissionForTesting,
  sendDesktopNotification
} from '../tauri-notification-api'

vi.mock('../tauri-runtime', () => ({
  isTauriContext: () => false
}))

vi.mock('../log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

describe('chat-notify eventId dedupe', () => {
  beforeEach(() => {
    _resetNotificationEventDedupeForTesting()
    _resetNotificationPermissionForTesting()
  })

  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('claims a given eventId only once within the TTL window', () => {
    const t0 = 1_000_000
    expect(claimNotificationEventId('evt-1', t0)).toBe(true)
    expect(hasNotifiedEventId('evt-1', t0 + 1_000)).toBe(true)
    expect(claimNotificationEventId('evt-1', t0 + 1_000)).toBe(false)

    // After the 5-minute TTL expires, the id can be claimed again.
    expect(claimNotificationEventId('evt-1', t0 + NOTIFICATION_DEDUPE_TTL_MS + 1)).toBe(true)
  })

  it('suppresses a local notification when push already recorded the same eventId', () => {
    const t0 = 2_000_000
    recordPushNotificationEventId('req-99', t0)
    expect(claimNotificationEventId('req-99', t0 + 500)).toBe(false)
    expect(claimNotificationEventId('req-100', t0 + 500)).toBe(true)
  })

  it('passes tag=eventId to the Web Notification API so browser and SW push share one tag', async () => {
    const ctor = vi.fn(function FakeNotification(this: { onclick: unknown }) {
      this.onclick = null
    })
    Object.assign(ctor, {
      permission: 'granted',
      requestPermission: vi.fn(async () => 'granted')
    })
    vi.stubGlobal('Notification', ctor)

    await sendDesktopNotification('Fix login bug', 'Agent needs your approval', {
      tag: 'req-42'
    })

    expect(ctor).toHaveBeenCalledTimes(1)
    expect(ctor).toHaveBeenCalledWith('Fix login bug', {
      body: 'Agent needs your approval',
      tag: 'req-42'
    })
  })
})
