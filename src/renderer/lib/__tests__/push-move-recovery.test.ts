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

  it('persists the restore registration id in the marker before the record write (#2380 v1a)', async () => {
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

    // Crash after step (b): marker persisted, old endpoint revoked, an
    // orphaned Home Mini key subscription is live.
    fixture.storage.setItem(PUSH_MOVE_STORAGE_KEY, crashedMarker())
    await fixture.browserUnsubscribe()
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
    })

    // Snapshot every marker write so the ordering is observable.
    const markerWrites: string[] = []
    const origSetItem = fixture.storage.setItem
    fixture.storage.setItem = (key: string, value: string) => {
      if (key === PUSH_MOVE_STORAGE_KEY) markerWrites.push(value)
      origSetItem(key, value)
    }

    fixture.setActiveHostId('host-a')
    expect(await recoverInterruptedPushMove(fixture.env)).toEqual({
      kind: 'restored-old',
      subscriptionId: 'sub-work-mac-restored',
      endpoint: 'https://push.example/sub/125'
    })

    // Between the old host's push.subscribe reply and the local record write
    // the marker named the restore registration id + endpoint, so a crash in
    // that window could attribute or revoke the row.
    const persisted = markerWrites
      .map((raw) => JSON.parse(raw) as Record<string, unknown>)
      .find((move) => typeof move.restoredSubscriptionId === 'string')
    expect(persisted).toMatchObject({
      phase: 'restoring',
      restoredSubscriptionId: 'sub-work-mac-restored',
      restoredEndpoint: 'https://push.example/sub/125'
    })
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()
  })

  it('recognizes a restore that registered but died before the record write and finishes the record (#2380 v1a)', async () => {
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-should-not-be-used' }))
    const unregisterSubscriptionForHost = vi.fn(async () => undefined)
    const fixture = createFixture({
      resolveHostName: (hostId) => HOST_NAMES[hostId] ?? null,
      registerSubscriptionForHost,
      unregisterSubscriptionForHost
    })

    // The previous boot's recovery already registered the restore row on
    // Work Mac and persisted it in the marker, then crashed before writing
    // the local record: the live browser sub is the restored endpoint with
    // Work Mac's key, and NO stored record exists.
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY)
    })
    fixture.storage.setItem(
      PUSH_MOVE_STORAGE_KEY,
      crashedMarker({
        phase: 'restoring',
        // The pre-move endpoint died with the move; the live endpoint is the
        // restore the previous boot registered but never recorded.
        oldEndpoint: 'https://push.example/sub/999',
        restoredSubscriptionId: 'sub-work-mac-restored',
        restoredEndpoint: 'https://push.example/sub/123'
      })
    )
    fixture.browserUnsubscribe.mockClear()
    fixture.pushSubscribeBrowser.mockClear()

    fixture.setActiveHostId('host-a')
    expect(await recoverInterruptedPushMove(fixture.env)).toEqual({
      kind: 'restored-old',
      subscriptionId: 'sub-work-mac-restored',
      endpoint: 'https://push.example/sub/123'
    })

    // No second registration, no unsubscribe: the live row was attributed
    // from the marker, so the dead row is not duplicated on the old host.
    expect(registerSubscriptionForHost).not.toHaveBeenCalled()
    expect(unregisterSubscriptionForHost).not.toHaveBeenCalled()
    expect(fixture.pushSubscribeBrowser).not.toHaveBeenCalled()
    expect(fixture.browserUnsubscribe).not.toHaveBeenCalled()
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()

    // The record exists now — Work Mac shows On with the restored row.
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-work-mac-restored'
    })
  })

  it('revokes the unrecorded restore row when the browser moved off the restored endpoint (#2380 v1a)', async () => {
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-work-mac-restored-2' }))
    const unregisterSubscriptionForHost = vi.fn(async () => undefined)
    const fixture = createFixture({
      resolveHostName: (hostId) => HOST_NAMES[hostId] ?? null,
      registerSubscriptionForHost,
      unregisterSubscriptionForHost
    })

    // The previous boot registered 'sub-work-mac-stale' on Work Mac but died
    // before recording it; the browser has since subscribed on a DIFFERENT
    // endpoint, so that row is dead on the host.
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
    })
    fixture.storage.setItem(
      PUSH_MOVE_STORAGE_KEY,
      crashedMarker({
        phase: 'restoring',
        oldEndpoint: 'https://push.example/sub/999',
        restoredSubscriptionId: 'sub-work-mac-stale',
        restoredEndpoint: 'https://push.example/sub/998'
      })
    )

    fixture.setActiveHostId('host-a')
    expect(await recoverInterruptedPushMove(fixture.env)).toEqual({
      kind: 'restored-old',
      subscriptionId: 'sub-work-mac-restored-2',
      endpoint: 'https://push.example/sub/124'
    })

    // The stale row was revoked on the old host before the fresh restore.
    expect(unregisterSubscriptionForHost).toHaveBeenCalledWith('host-b', 'sub-work-mac-stale')
    expect(registerSubscriptionForHost).toHaveBeenCalledTimes(1)
  })

  it('revokes the restore row the host registered when the record write fails (#2380 v1a)', async () => {
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-work-mac-restored' }))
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

    fixture.storage.setItem(PUSH_MOVE_STORAGE_KEY, crashedMarker())
    await fixture.browserUnsubscribe()
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
    })

    // The local record write during restore fails — after the host row was
    // registered — so recovery must revoke it instead of leaking it.
    fixture.storage.setFailWrites((key) => key === PUSH_SUBSCRIPTIONS_STORAGE_KEY)

    fixture.setActiveHostId('host-a')
    expect(await recoverInterruptedPushMove(fixture.env)).toEqual({ kind: 'both-off' })
    expect(unregisterSubscriptionForHost).toHaveBeenCalledWith('host-b', 'sub-work-mac-restored')
  })

  it('keeps the move marker when the supersede write fails so the next boot retries it (#2380 v1a)', async () => {
    const fixture = createFixture({
      resolveHostName: (hostId) => HOST_NAMES[hostId] ?? null
    })

    // Work Mac subscribed before the move.
    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect((await subscribeToPush({ hideContent: false, env: fixture.env })).state).toBe('on')

    // Move to Home Mini — steps (a)-(d) succeed but the supersede write at
    // step (e) fails, so the marker must survive for next-boot recovery.
    fixture.setActiveHostId('host-a')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY_2,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-home-mini' })
    let subscriptionsWrites = 0
    fixture.storage.setFailWrites(
      (key) => key === PUSH_SUBSCRIPTIONS_STORAGE_KEY && ++subscriptionsWrites === 2
    )
    expect(
      (await subscribeToPush({ hideContent: true, replaceOtherHost: true, env: fixture.env })).state
    ).toBe('on')
    fixture.storage.setFailWrites(null)

    // The marker survived: Work Mac's record is still un-superseded on disk.
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).not.toBeNull()

    // Next boot: recovery sees the finished move, retries the supersede,
    // and only then clears the marker.
    expect(await recoverInterruptedPushMove(fixture.env)).toEqual({ kind: 'moved' })
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()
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

  it('bookkeeps but never restores when an explicit disable tombstoned the move marker (#2380 v1a)', async () => {
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-must-not-exist' }))
    const unregisterSubscriptionForHost = vi.fn(async () => undefined)
    const fixture = createFixture({
      resolveHostName: (hostId) => HOST_NAMES[hostId] ?? null,
      registerSubscriptionForHost,
      unregisterSubscriptionForHost
    })

    // Work Mac's record survived the move; the move to Home Mini finished on
    // the host but its supersede write failed, THEN the user explicitly
    // disabled push — the marker is tombstoned, so recovery may only finish
    // the bookkeeping, never bring Work Mac's registration back.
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
        }
      })
    )
    fixture.storage.setItem(PUSH_MOVE_STORAGE_KEY, crashedMarker({ recoveryDisabled: true }))

    fixture.setActiveHostId('host-a')
    expect(await recoverInterruptedPushMove(fixture.env)).toEqual({ kind: 'disabled' })

    // No re-subscribe, no old-host registration — only bookkeeping ran.
    expect(registerSubscriptionForHost).not.toHaveBeenCalled()
    expect(fixture.pushSubscribeBrowser).not.toHaveBeenCalled()
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()

    // Work Mac's record is superseded, not active: push stays off as asked.
    fixture.setActiveHostId('host-b')
    expect((await getPushStatus(fixture.env)).state).toBe('off')
  })

  it('reports restore persistence as pending, not a finished restore, when the record write fails (#2380 v1a)', async () => {
    const fixture = createFixture({
      resolveHostName: (hostId) => HOST_NAMES[hostId] ?? null
    })

    // The previous boot's recovery registered the restore row on Work Mac and
    // persisted it in the marker, then died before the record write: live
    // browser sub on the restored endpoint, NO stored record.
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY)
    })
    fixture.storage.setItem(
      PUSH_MOVE_STORAGE_KEY,
      crashedMarker({
        phase: 'restoring',
        oldEndpoint: 'https://push.example/sub/999',
        restoredSubscriptionId: 'sub-work-mac-restored',
        restoredEndpoint: 'https://push.example/sub/123'
      })
    )
    fixture.storage.setFailWrites((key) => key === PUSH_SUBSCRIPTIONS_STORAGE_KEY)

    fixture.setActiveHostId('host-a')
    expect(await recoverInterruptedPushMove(fixture.env)).toEqual({
      kind: 'restored-pending',
      subscriptionId: 'sub-work-mac-restored',
      endpoint: 'https://push.example/sub/123'
    })
    // The marker survives so the next boot retries the record write.
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).not.toBeNull()

    // Work Mac still reads On — proven by the live subscription, not the
    // stale record. hideContent is the pref default — no subscribe ran here.
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-work-mac-restored'
    })

    // Storage heals: the next status writes the record and clears the marker.
    fixture.storage.setFailWrites(null)
    expect((await getPushStatus(fixture.env)).state).toBe('on')
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()
  })

  it('tombstones the restored row before revoking it when the record write fails (#2380 v1a)', async () => {
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-work-mac-restored' }))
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

    fixture.storage.setItem(PUSH_MOVE_STORAGE_KEY, crashedMarker())
    await fixture.browserUnsubscribe()
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
    })

    // Order: the restored-revoked tombstone must be persisted BEFORE the
    // revoke call — a crash in between must not let the next boot adopt a
    // row the old host already dropped.
    const order: string[] = []
    const origSetItem = fixture.storage.setItem
    fixture.storage.setItem = (key: string, value: string) => {
      if (
        key === PUSH_MOVE_STORAGE_KEY &&
        (JSON.parse(value) as { phase?: string }).phase === 'restored-revoked'
      ) {
        order.push('tombstone')
      }
      origSetItem(key, value)
    }
    unregisterSubscriptionForHost.mockImplementation(async () => {
      order.push('revoke')
    })
    fixture.storage.setFailWrites((key) => key === PUSH_SUBSCRIPTIONS_STORAGE_KEY)

    fixture.setActiveHostId('host-a')
    expect(await recoverInterruptedPushMove(fixture.env)).toEqual({ kind: 'both-off' })
    expect(unregisterSubscriptionForHost).toHaveBeenCalledWith('host-b', 'sub-work-mac-restored')
    expect(order).toEqual(['tombstone', 'revoke'])
  })

  it('keeps the restored-revoked tombstone through rollback bookkeeping so a dead row is never adopted (#2380 v1a)', async () => {
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-work-mac-restored-2' }))
    const unregisterSubscriptionForHost = vi.fn(async () => undefined)
    const fixture = createFixture({
      resolveHostName: (hostId) => HOST_NAMES[hostId] ?? null,
      registerSubscriptionForHost,
      unregisterSubscriptionForHost
    })

    // The previous boot tombstoned the restore row 'sub-dead' and revoked it
    // on Work Mac, then died mid-rollback: the marker is `restored-revoked`
    // and the browser has since moved to a different endpoint, so nothing is
    // observed and this recovery owns the rollback. `persistRecoveryPhase`
    // must keep the tombstone — rewriting it to `restoring` would let the
    // NEXT boot adopt 'sub-dead' as a live restore.
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
    })
    fixture.storage.setItem(
      PUSH_MOVE_STORAGE_KEY,
      crashedMarker({
        phase: 'restored-revoked',
        oldEndpoint: 'https://push.example/sub/999',
        restoredSubscriptionId: 'sub-dead',
        restoredEndpoint: 'https://push.example/sub/998'
      })
    )

    const markerWrites: Array<Record<string, unknown>> = []
    const origSetItem = fixture.storage.setItem
    fixture.storage.setItem = (key: string, value: string) => {
      if (key === PUSH_MOVE_STORAGE_KEY) markerWrites.push(JSON.parse(value))
      origSetItem(key, value)
    }

    fixture.setActiveHostId('host-a')
    expect(await recoverInterruptedPushMove(fixture.env)).toEqual({
      kind: 'restored-old',
      subscriptionId: 'sub-work-mac-restored-2',
      endpoint: 'https://push.example/sub/124'
    })

    // The dead row's tombstone survived the bookkeeping write, and the dead
    // id was revoked on the old host — it was never rewritten as a live
    // `restoring` row.
    expect(markerWrites).toContainEqual(
      expect.objectContaining({ phase: 'restored-revoked', restoredSubscriptionId: 'sub-dead' })
    )
    expect(markerWrites).not.toContainEqual(
      expect.objectContaining({ phase: 'restoring', restoredSubscriptionId: 'sub-dead' })
    )
    expect(unregisterSubscriptionForHost).toHaveBeenCalledWith('host-b', 'sub-dead')
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()
  })

  it('a recoveryDisabled marker never adopts the restored row — it only finishes bookkeeping (#2380 v1a)', async () => {
    const registerSubscriptionForHost = vi.fn(async () => ({ id: 'sub-must-not-exist' }))
    const unregisterSubscriptionForHost = vi.fn(async () => undefined)
    const fixture = createFixture({
      resolveHostName: (hostId) => HOST_NAMES[hostId] ?? null,
      registerSubscriptionForHost,
      unregisterSubscriptionForHost
    })

    // Same shape as the adopt case — live browser sub on the marker's
    // `restoredEndpoint` with the old key, `restoring` phase naming a
    // restored registration — but the user explicitly disabled push, so the
    // marker is a tombstone: recovery must NOT write a stored record for
    // Work Mac; it revokes the restored row and finishes the supersede.
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY)
    })
    fixture.storage.setItem(
      PUSH_MOVE_STORAGE_KEY,
      crashedMarker({
        phase: 'restoring',
        recoveryDisabled: true,
        oldEndpoint: 'https://push.example/sub/999',
        restoredSubscriptionId: 'sub-work-mac-restored',
        restoredEndpoint: 'https://push.example/sub/123'
      })
    )

    fixture.setActiveHostId('host-a')
    expect(await recoverInterruptedPushMove(fixture.env)).toEqual({ kind: 'disabled' })

    // The disabled move revoked its restored row on Work Mac and never
    // registered a subscription or wrote an old-host record.
    expect(unregisterSubscriptionForHost).toHaveBeenCalledWith('host-b', 'sub-work-mac-restored')
    expect(registerSubscriptionForHost).not.toHaveBeenCalled()
    expect(fixture.pushSubscribeBrowser).toHaveBeenCalledTimes(1)
    expect(fixture.storage.getItem(PUSH_MOVE_STORAGE_KEY)).toBeNull()

    fixture.setActiveHostId('host-b')
    expect((await getPushStatus(fixture.env)).state).toBe('off')
  })
})
