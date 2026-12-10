import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  getPushStatus,
  PUSH_MOVE_STORAGE_KEY,
  PUSH_SUBSCRIPTIONS_STORAGE_KEY,
  recoverInterruptedPushMove,
  subscribeToPush,
  urlBase64ToUint8Array
} from '../push'
import {
  createFixture,
  installExclusiveNavigatorLocks,
  TEST_VAPID_PUBLIC_KEY,
  TEST_VAPID_PUBLIC_KEY_2
} from './push-fixture'

vi.mock('../log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

const HOST_NAMES: Record<string, string> = {
  'host-b': 'Work Mac',
  'host-a': 'Home Mini'
}

/** Marker shape left behind by a move that crashed after step (b). */
function crashedMarker(overrides: Record<string, unknown> = {}) {
  return JSON.stringify({
    newHostId: 'host-a',
    newHostName: 'Home Mini',
    newHideContent: true,
    oldHostId: 'host-b',
    oldHostName: 'Work Mac',
    oldSubscriptionId: 'sub-work-mac',
    oldEndpoint: 'https://push.example/sub/123',
    oldPublicKey: TEST_VAPID_PUBLIC_KEY,
    oldHideContent: false,
    phase: 'moving',
    ...overrides
  })
}

describe('push move reload recovery', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('runs recovery in exactly one of two tabs booting with the same marker and keeps exactly one host on', async () => {
    const locks = installExclusiveNavigatorLocks()
    try {
      const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-work-mac-restored' }))
      const unregisterSubscriptionForHost = vi.fn(async () => undefined)
      const tabA = createFixture({
        resolveHostName: (hostId) => HOST_NAMES[hostId] ?? null,
        registerSubscriptionForHost,
        unregisterSubscriptionForHost
      })

      // 1. Work Mac subscribed before the crash.
      tabA.setActiveHostId('host-b')
      tabA.transport.pushConfig.mockResolvedValue({
        publicKey: TEST_VAPID_PUBLIC_KEY,
        supported: true as const
      })
      tabA.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
      expect((await subscribeToPush({ hideContent: false, env: tabA.env })).state).toBe('on')

      // 2. Crash after step (b): marker persisted, Work Mac's endpoint revoked,
      //    an orphaned Home Mini key subscription is live.
      tabA.storage.setItem(PUSH_MOVE_STORAGE_KEY, crashedMarker())
      await tabA.browserUnsubscribe()
      await tabA.pushSubscribeBrowser({
        userVisibleOnly: true,
        applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
      })

      // 3. Second tab of the same origin: same localStorage data (distinct
      //    object identity, like a separate renderer) and the same browser
      //    PushManager subscription.
      const tabBStorage = {
        getItem: (key: string) => tabA.storage.getItem(key),
        setItem: (key: string, value: string) => tabA.storage.setItem(key, value),
        removeItem: (key: string) => tabA.storage.removeItem(key)
      }
      const tabB = createFixture({
        storage: tabBStorage,
        serviceWorker: tabA.env.serviceWorker,
        resolveHostName: (hostId) => HOST_NAMES[hostId] ?? null,
        registerSubscriptionForHost,
        unregisterSubscriptionForHost
      })
      tabA.setActiveHostId('host-a')
      tabB.setActiveHostId('host-a')

      // 4. Both tabs boot at the same time and both call getPushStatus.
      const leasesBeforeBoot = locks.requested.length
      const [statusA, statusB] = await Promise.all([
        getPushStatus(tabA.env),
        getPushStatus(tabB.env)
      ])

      // Only one lease ran recovery at a time, on the origin-wide push lock.
      expect(locks.requested.slice(leasesBeforeBoot)).toEqual([
        { name: 'troupe-push-mutation', mode: 'exclusive' },
        { name: 'troupe-push-mutation', mode: 'exclusive' }
      ])
      expect(locks.maxActive()).toBe(1)

      // Recovery ran exactly once: one old-host re-registration, one restore
      // subscription, and only the orphaned new-key endpoint was revoked.
      expect(registerSubscriptionForHost).toHaveBeenCalledTimes(1)
      expect(registerSubscriptionForHost).toHaveBeenCalledWith('host-b', {
        subscription: {
          endpoint: 'https://push.example/sub/125',
          keys: { p256dh: 'BO-_testKey', auth: 'auth-_Key' }
        },
        origin: 'https://troupe.example',
        hideContent: false
      })
      expect(tabA.pushSubscribeBrowser).toHaveBeenCalledTimes(3)
      expect(tabA.browserUnsubscribe).toHaveBeenCalledTimes(2)
      expect(unregisterSubscriptionForHost).not.toHaveBeenCalled()
      expect(tabA.transport.pushSubscribe).toHaveBeenCalledTimes(1)

      // The restored endpoint is still live: the second tab did not treat it
      // as an orphan, so there is no unsubscribe of it and no second restore.
      const live = await tabA.getSubscription()
      expect(live?.endpoint).toBe('https://push.example/sub/125')
      expect(tabA.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()

      // Same-tab new host reports the honest retry state; the queued tab just
      // reads the finished state.
      expect(statusA).toEqual({
        state: 'error',
        hideContent: true,
        subscriptionId: null,
        retryMove: true,
        activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
        message:
          'Could not move push notifications here. Push notifications are still on for Work Mac in this browser.'
      })
      expect(statusB).toEqual({
        state: 'off',
        hideContent: true,
        subscriptionId: null,
        activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
        message:
          'Push notifications are on for Work Mac in this browser. Turn on to move push notifications here.'
      })

      // Exactly one host stays on, with the restored registration.
      const stored = JSON.parse(tabA.storage.getItem(PUSH_SUBSCRIPTIONS_STORAGE_KEY) ?? '{}')
      expect(stored).toEqual({
        'host-b': {
          hostId: 'host-b',
          id: 'sub-work-mac-restored',
          endpoint: 'https://push.example/sub/125',
          hideContent: false,
          publicKey: TEST_VAPID_PUBLIC_KEY,
          hostName: 'Work Mac'
        }
      })
    } finally {
      locks.restore()
    }
  })

  it('clears the marker without any unsubscribe or host call when the restore already completed', async () => {
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-should-not-be-used' }))
    const fixture = createFixture({
      resolveHostName: (hostId) => HOST_NAMES[hostId] ?? null,
      registerSubscriptionForHost
    })

    // Work Mac subscribed before the move.
    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect((await subscribeToPush({ hideContent: false, env: fixture.env })).state).toBe('on')

    // A previous recovery restored Work Mac on endpoint /124 (with Work Mac's
    // key) and wrote its record, then crashed before removing the marker.
    await fixture.browserUnsubscribe()
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY)
    })
    fixture.storage.setItem(
      PUSH_SUBSCRIPTIONS_STORAGE_KEY,
      JSON.stringify({
        'host-b': {
          hostId: 'host-b',
          id: 'sub-work-mac-restored',
          endpoint: 'https://push.example/sub/124',
          hideContent: false,
          publicKey: TEST_VAPID_PUBLIC_KEY,
          hostName: 'Work Mac'
        }
      })
    )
    fixture.storage.setItem(
      PUSH_MOVE_STORAGE_KEY,
      crashedMarker({
        phase: 'restoring',
        newSubscriptionId: 'sub-home-mini',
        newEndpoint: 'https://push.example/sub/124',
        newPublicKey: TEST_VAPID_PUBLIC_KEY_2
      })
    )
    fixture.browserUnsubscribe.mockClear()
    fixture.pushSubscribeBrowser.mockClear()
    fixture.transport.pushSubscribe.mockClear()
    fixture.transport.pushUnsubscribe.mockClear()
    registerSubscriptionForHost.mockClear()

    fixture.setActiveHostId('host-a')
    expect(await recoverInterruptedPushMove(fixture.env)).toEqual({
      kind: 'restored-old',
      subscriptionId: 'sub-work-mac-restored',
      endpoint: 'https://push.example/sub/124'
    })

    // Nothing was revoked or re-registered: the restore is recognized from the
    // live key + the stored record, not from equality with the old endpoint.
    expect(fixture.browserUnsubscribe).not.toHaveBeenCalled()
    expect(fixture.pushSubscribeBrowser).not.toHaveBeenCalled()
    expect(fixture.transport.pushSubscribe).not.toHaveBeenCalled()
    expect(fixture.transport.pushUnsubscribe).not.toHaveBeenCalled()
    expect(registerSubscriptionForHost).not.toHaveBeenCalled()
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()

    // Work Mac still shows On with the restored registration.
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-work-mac-restored'
    })
    expect((await fixture.getSubscription())?.endpoint).toBe('https://push.example/sub/124')
  })

  it('revokes the new-host registration before restoring the old host when the local record write fails', async () => {
    const order: string[] = []
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-work-mac-restored' }))
    const fixture = createFixture({
      resolveHostName: (hostId) => HOST_NAMES[hostId] ?? null,
      registerSubscriptionForHost
    })

    // Work Mac subscribed before the move.
    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect((await subscribeToPush({ hideContent: false, env: fixture.env })).state).toBe('on')

    const origBrowserUnsub = fixture.browserUnsubscribe.getMockImplementation()!
    fixture.browserUnsubscribe.mockImplementation(async () => {
      order.push('browser.unsubscribe')
      return origBrowserUnsub()
    })
    fixture.transport.pushUnsubscribe.mockImplementation(async (payload: { id: string }) => {
      order.push(`push.unsubscribe:${payload.id}`)
      return {}
    })

    // Only the new-host local record write fails (step (d)), once.
    let failRecordWrite = true
    fixture.storage.setFailWrites((key) => {
      if (key === PUSH_SUBSCRIPTIONS_STORAGE_KEY && failRecordWrite) {
        failRecordWrite = false
        return true
      }
      return false
    })

    fixture.setActiveHostId('host-a')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY_2,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-home-mini' })

    const failed = await subscribeToPush({
      hideContent: true,
      replaceOtherHost: true,
      env: fixture.env
    })

    expect(failed).toEqual({
      state: 'error',
      hideContent: true,
      subscriptionId: null,
      errorCode: undefined,
      retryMove: true,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      message:
        'Could not move push notifications here. Push notifications are still on for Work Mac in this browser.'
    })

    // Step (a) revoked the old endpoint, then the rollback revoked the new-host
    // row before replacing the browser endpoint and restoring the old host, so
    // no dead row accumulates on Home Mini.
    expect(fixture.transport.pushUnsubscribe).toHaveBeenCalledTimes(1)
    expect(fixture.transport.pushUnsubscribe).toHaveBeenCalledWith({ id: 'sub-home-mini' })
    expect(order).toEqual([
      'browser.unsubscribe',
      'push.unsubscribe:sub-home-mini',
      'browser.unsubscribe'
    ])

    // The marker is gone and the old host is on with the restored row.
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-work-mac-restored'
    })
    expect(registerSubscriptionForHost).toHaveBeenCalledWith('host-b', {
      subscription: {
        endpoint: 'https://push.example/sub/125',
        keys: { p256dh: 'BO-_testKey', auth: 'auth-_Key' }
      },
      origin: 'https://troupe.example',
      hideContent: false
    })

    // Home Mini is honestly off and the live endpoint belongs to Work Mac.
    fixture.setActiveHostId('host-a')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      message:
        'Push notifications are on for Work Mac in this browser. Turn on to move push notifications here.'
    })
  })

  it('marks the old host superseded and makes no host call when the move already completed before the marker was cleared', async () => {
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-should-not-be-used' }))
    const unregisterSubscriptionForHost = vi.fn(async () => undefined)
    const fixture = createFixture({
      resolveHostName: (hostId) => HOST_NAMES[hostId] ?? null,
      registerSubscriptionForHost,
      unregisterSubscriptionForHost
    })

    // Work Mac subscribed before the move.
    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect((await subscribeToPush({ hideContent: false, env: fixture.env })).state).toBe('on')

    // Steps (a)-(d) succeeded; the page crashed before step (e) superseded the
    // old record and cleared the marker.
    await fixture.browserUnsubscribe()
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
    })
    fixture.storage.setItem(
      PUSH_SUBSCRIPTIONS_STORAGE_KEY,
      JSON.stringify({
        'host-b': {
          hostId: 'host-b',
          id: 'sub-work-mac',
          endpoint: 'https://push.example/sub/123',
          hideContent: false,
          publicKey: TEST_VAPID_PUBLIC_KEY,
          hostName: 'Work Mac'
        },
        'host-a': {
          hostId: 'host-a',
          id: 'sub-home-mini',
          endpoint: 'https://push.example/sub/124',
          hideContent: true,
          publicKey: TEST_VAPID_PUBLIC_KEY_2,
          hostName: 'Home Mini'
        }
      })
    )
    fixture.storage.setItem(
      PUSH_MOVE_STORAGE_KEY,
      crashedMarker({
        newSubscriptionId: 'sub-home-mini',
        newEndpoint: 'https://push.example/sub/124',
        newPublicKey: TEST_VAPID_PUBLIC_KEY_2
      })
    )
    fixture.browserUnsubscribe.mockClear()
    fixture.pushSubscribeBrowser.mockClear()
    fixture.transport.pushSubscribe.mockClear()
    fixture.transport.pushUnsubscribe.mockClear()

    fixture.setActiveHostId('host-a')
    expect(await recoverInterruptedPushMove(fixture.env)).toEqual({ kind: 'moved' })

    expect(fixture.browserUnsubscribe).not.toHaveBeenCalled()
    expect(fixture.pushSubscribeBrowser).not.toHaveBeenCalled()
    expect(fixture.transport.pushSubscribe).not.toHaveBeenCalled()
    expect(fixture.transport.pushUnsubscribe).not.toHaveBeenCalled()
    expect(unregisterSubscriptionForHost).not.toHaveBeenCalled()
    expect(registerSubscriptionForHost).not.toHaveBeenCalled()
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()

    fixture.setActiveHostId('host-a')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-home-mini'
    })
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: false,
      subscriptionId: null,
      supersededBy: { hostId: 'host-a', hostName: 'Home Mini' },
      activeOtherHost: { hostId: 'host-a', hostName: 'Home Mini' },
      message:
        'Push notifications are off here because push was moved to Home Mini in this browser.'
    })
  })
})
