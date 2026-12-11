import { beforeEach, describe, expect, it, vi } from 'vitest'
import { AcpTransportError } from '../acp-transport/types'
import {
  detectPushSupport,
  getPushStatus,
  INSECURE_PUSH_MESSAGE,
  IOS_INSTALL_PUSH_MESSAGE,
  PUSH_SUBSCRIPTION_STORAGE_KEY,
  subscribeToPush,
  unsubscribeFromPush,
  updatePushHideContent,
  urlBase64ToUint8Array
} from '../push'
import { createFixture, TEST_VAPID_PUBLIC_KEY, TEST_VAPID_PUBLIC_KEY_2 } from './push-fixture'

vi.mock('../log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

describe('renderer push module', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })
  it('returns literal insecure message and never prompts permission in an insecure context', async () => {
    const fixture = createFixture({ isSecureContext: false })

    expect(detectPushSupport(fixture.env)).toBe('unsupported-insecure')

    const result = await subscribeToPush({ env: fixture.env })

    expect(result).toEqual({
      state: 'unsupported-insecure',
      hideContent: true,
      subscriptionId: null,
      message:
        'Notifications need a secure (HTTPS) address. Open Troupe through your tunnel address or HTTPS to turn them on.'
    })
    expect(result.message).toBe(INSECURE_PUSH_MESSAGE)
    expect(fixture.requestPermission).not.toHaveBeenCalled()
    expect(fixture.transport.pushConfig).not.toHaveBeenCalled()
    expect(fixture.pushSubscribeBrowser).not.toHaveBeenCalled()
  })

  it('returns literal iOS Home Screen install message on non-standalone iOS Safari', async () => {
    const fixture = createFixture({
      userAgent:
        'Mozilla/5.0 (iPhone; CPU iPhone OS 17_4 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148 Safari/604.1',
      platform: 'iPhone',
      standalone: false,
      hasPushManager: false,
      Notification: null
    })

    expect(detectPushSupport(fixture.env)).toBe('ios-needs-install')

    const status = await getPushStatus(fixture.env)
    expect(status).toEqual({
      state: 'ios-needs-install',
      hideContent: true,
      subscriptionId: null,
      message:
        'On iPhone and iPad, add Troupe to your Home Screen first, then turn on notifications here.'
    })
    expect(status.message).toBe(IOS_INSTALL_PUSH_MESSAGE)
    expect(fixture.requestPermission).not.toHaveBeenCalled()
  })

  it('detects iPadOS desktop-mode UA as iOS and allows standalone installed iOS PWA', () => {
    const nonStandaloneIpad = createFixture({
      userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15',
      platform: 'MacIntel',
      maxTouchPoints: 5,
      standalone: false
    })
    expect(detectPushSupport(nonStandaloneIpad.env)).toBe('ios-needs-install')

    const standaloneIphone = createFixture({
      userAgent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 17_4 like Mac OS X) AppleWebKit/605.1.15',
      platform: 'iPhone',
      standalone: true
    })
    expect(detectPushSupport(standaloneIphone.env)).toBe('supported')
  })

  it('detects unsupported browser and denied permission states', () => {
    const noPush = createFixture({ hasPushManager: false })
    expect(detectPushSupport(noPush.env)).toBe('unsupported-browser')

    const denied = createFixture()
    denied.notificationApi.permission = 'denied'
    expect(detectPushSupport(denied.env)).toBe('denied')
  })

  it('subscribes by calling push.config then pushManager.subscribe then push.subscribe with hideContent true by default', async () => {
    const fixture = createFixture()
    const callOrder: string[] = []
    fixture.requestPermission.mockImplementation(async () => {
      callOrder.push('requestPermission')
      fixture.notificationApi.permission = 'granted'
      return 'granted'
    })
    fixture.transport.pushConfig.mockImplementation(async () => {
      callOrder.push('push.config')
      return { publicKey: TEST_VAPID_PUBLIC_KEY, supported: true as const }
    })
    const origSubscribe = fixture.pushSubscribeBrowser.getMockImplementation()!
    fixture.pushSubscribeBrowser.mockImplementation(async (opts) => {
      callOrder.push('pushManager.subscribe')
      return origSubscribe(opts)
    })
    fixture.transport.pushSubscribe.mockImplementation(async () => {
      callOrder.push('push.subscribe')
      return { id: 'sub-host-1' }
    })

    const result = await subscribeToPush({ env: fixture.env })

    expect(callOrder).toEqual([
      'requestPermission',
      'push.config',
      'pushManager.subscribe',
      'push.subscribe'
    ])
    expect(fixture.pushSubscribeBrowser).toHaveBeenCalledWith({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY)
    })
    expect(fixture.transport.pushSubscribe).toHaveBeenCalledWith({
      subscription: {
        endpoint: 'https://push.example/sub/123',
        keys: {
          p256dh: 'BO-_testKey',
          auth: 'auth-_Key'
        }
      },
      origin: 'https://troupe.example',
      hideContent: true
    })
    expect(result).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-host-1'
    })

    const statusAfter = await getPushStatus(fixture.env)
    expect(statusAfter).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-host-1'
    })
  })

  it('unsubscribes by calling push.unsubscribe on the host and pushManager unsubscribe locally', async () => {
    const fixture = createFixture()
    await subscribeToPush({ env: fixture.env })

    const result = await unsubscribeFromPush({ env: fixture.env })

    expect(fixture.transport.pushUnsubscribe).toHaveBeenCalledWith({ id: 'sub-host-1' })
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(1)
    expect(result).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null
    })
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null
    })
  })

  it('updates hideContent on the host when already subscribed', async () => {
    const fixture = createFixture()
    await subscribeToPush({ env: fixture.env })
    fixture.transport.pushSubscribe.mockClear()

    const updated = await updatePushHideContent(false, { env: fixture.env })

    expect(fixture.transport.pushSubscribe).toHaveBeenCalledWith({
      subscription: {
        endpoint: 'https://push.example/sub/123',
        keys: {
          p256dh: 'BO-_testKey',
          auth: 'auth-_Key'
        }
      },
      origin: 'https://troupe.example',
      hideContent: false
    })
    expect(updated).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-host-1'
    })
  })

  it('does not persist unconfirmed hideContent when host update rejects', async () => {
    const fixture = createFixture()
    await subscribeToPush({ hideContent: false, env: fixture.env })
    fixture.transport.pushSubscribe.mockRejectedValueOnce(
      new AcpTransportError('PUSH_STORAGE', 'host unavailable')
    )

    const failed = await updatePushHideContent(true, { env: fixture.env })

    expect(failed.state).toBe('error')
    expect(failed.hideContent).toBe(false)
    expect(failed.subscriptionId).toBe('sub-host-1')
    const statusAfter = await getPushStatus(fixture.env)
    expect(statusAfter).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-host-1'
    })
  })

  it('surfaces DEVICE_PENDING refusal cleanly as an error state', async () => {
    const fixture = createFixture()
    fixture.transport.pushConfig.mockRejectedValueOnce(
      new AcpTransportError('DEVICE_PENDING', 'push request refused')
    )

    const result = await subscribeToPush({ env: fixture.env })

    expect(result).toEqual({
      state: 'error',
      hideContent: true,
      subscriptionId: null,
      errorCode: 'DEVICE_PENDING',
      message: 'Approve this device on the host before turning on push notifications.'
    })
  })

  it('scopes subscription status, unsubscribe, and re-subscribe per authenticated host sharing one browser endpoint', async () => {
    const fixture = createFixture()

    // Subscribe on host-b with hideContent=false.
    fixture.setActiveHostId('host-b')
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-b' })
    expect(await subscribeToPush({ hideContent: false, env: fixture.env })).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-b'
    })

    // Origin now authenticates host-a: host-a must show OFF (default hideContent=true)
    // with a note identifying host-b, and unsubscribing on host-a must NOT send host-b's
    // id or revoke the browser endpoint.
    fixture.setActiveHostId('host-a')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      activeOtherHost: { hostId: 'host-b', hostName: 'host-b' },
      message:
        'Push notifications are on for host-b in this browser. Turn on to move push notifications here.'
    })
    expect(await unsubscribeFromPush({ env: fixture.env })).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null
    })
    expect(fixture.transport.pushUnsubscribe).not.toHaveBeenCalled()
    expect(fixture.browserUnsubscribe).not.toHaveBeenCalled()

    // Subscribe host-a on the same shared browser endpoint (same VAPID key): shares endpoint without confirmation.
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-a' })
    expect(await subscribeToPush({ hideContent: true, env: fixture.env })).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-a'
    })
    expect(fixture.pushSubscribeBrowser).toHaveBeenCalledTimes(1)

    // Both hosts report ON with their own subscription ids and hideContent settings.
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-a'
    })
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-b'
    })

    // Unsubscribe host-a only: removes sub-a on host-a, keeps shared browser endpoint alive for host-b.
    fixture.setActiveHostId('host-a')
    expect(await unsubscribeFromPush({ env: fixture.env })).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null
    })
    expect(fixture.transport.pushUnsubscribe).toHaveBeenCalledTimes(1)
    expect(fixture.transport.pushUnsubscribe).toHaveBeenCalledWith({ id: 'sub-a' })
    expect(fixture.browserUnsubscribe).not.toHaveBeenCalled()

    // host-b is still ON; unsubscribing host-b now revokes the shared browser endpoint too.
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-b'
    })
    expect(await unsubscribeFromPush({ env: fixture.env })).toEqual({
      state: 'off',
      hideContent: false,
      subscriptionId: null
    })
    expect(fixture.transport.pushUnsubscribe).toHaveBeenCalledTimes(2)
    expect(fixture.transport.pushUnsubscribe).toHaveBeenLastCalledWith({ id: 'sub-b' })
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(1)

    // Re-subscribing on host-a creates a fresh browser subscription and returns ON.
    fixture.setActiveHostId('host-a')
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-a-2' })
    expect(await subscribeToPush({ env: fixture.env })).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-a-2'
    })
    expect(fixture.pushSubscribeBrowser).toHaveBeenCalledTimes(2)
  })

  it('treats legacy unattributed push records without a hostId as off and never sends their id on unsubscribe', async () => {
    const fixture = createFixture()
    // Seed an active browser subscription + a legacy storage record with no hostId.
    // Another host's key: the unattributed legacy record does not belong to this host.
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
    })
    fixture.storage.setItem(
      PUSH_SUBSCRIPTION_STORAGE_KEY,
      JSON.stringify({
        id: 'legacy-sub-unknown-host',
        endpoint: 'https://push.example/sub/123',
        hideContent: false
      })
    )

    fixture.setActiveHostId('host-a')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      activeOtherHost: { hostId: '', hostName: 'another host' },
      message:
        'Push notifications are on for another host in this browser. Turn on to move push notifications here.'
    })
    expect(await unsubscribeFromPush({ env: fixture.env })).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null
    })
    expect(fixture.transport.pushUnsubscribe).not.toHaveBeenCalled()
    expect(fixture.browserUnsubscribe).not.toHaveBeenCalled()
  })
  it('unwinds the host and browser subscription and reports off when the local record cannot be saved', async () => {
    const fixture = createFixture()

    // Reads keep working; every write fails like private mode or a full quota.
    fixture.storage.setFailWrites(true)

    const result = await subscribeToPush({ env: fixture.env })

    expect(result).toEqual({
      state: 'error',
      hideContent: true,
      subscriptionId: null,
      errorCode: 'PUSH_PERSIST_FAILED',
      message: "Couldn't save notification settings on this device. Push stays off."
    })
    // Host registration and browser subscription were both undone, so no push
    // can arrive while the UI reports off.
    expect(fixture.transport.pushSubscribe).toHaveBeenCalledTimes(1)
    expect(fixture.transport.pushUnsubscribe).toHaveBeenCalledWith({ id: 'sub-host-1' })
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(1)
    expect(await fixture.getSubscription()).toBeNull()
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null
    })
  })

  it('unsubscribes host and browser when the record is missing but the browser subscription matches this host key', async () => {
    const fixture = createFixture()
    // Browser holds a live subscription with host-1's VAPID key, but the local
    // record was never persisted (for example an earlier storage failure).
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY)
    })
    fixture.storage.data.clear()
    // push.subscribe is an idempotent upsert per (device, endpoint) and returns
    // the existing subscription id.
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-orphan' })

    expect(await unsubscribeFromPush({ env: fixture.env })).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null
    })

    expect(fixture.transport.pushConfig).toHaveBeenCalledTimes(1)
    expect(fixture.transport.pushSubscribe).toHaveBeenCalledWith({
      subscription: {
        endpoint: 'https://push.example/sub/123',
        keys: { p256dh: 'BO-_testKey', auth: 'auth-_Key' }
      },
      origin: 'https://troupe.example',
      hideContent: true
    })
    expect(fixture.transport.pushUnsubscribe).toHaveBeenCalledWith({ id: 'sub-orphan' })
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(1)
    expect(await fixture.getSubscription()).toBeNull()
  })

  it('leaves a live browser subscription alone when no record exists and the key belongs to another host', async () => {
    const fixture = createFixture()
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
    })
    fixture.storage.data.clear()

    expect(await unsubscribeFromPush({ env: fixture.env })).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null
    })

    expect(fixture.transport.pushSubscribe).not.toHaveBeenCalled()
    expect(fixture.transport.pushUnsubscribe).not.toHaveBeenCalled()
    expect(fixture.browserUnsubscribe).not.toHaveBeenCalled()
    expect(await fixture.getSubscription()).not.toBeNull()
  })
})
