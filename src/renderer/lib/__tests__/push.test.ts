import { beforeEach, describe, expect, it, vi } from 'vitest'
import { AcpTransportError } from '../acp-transport/types'
import {
  detectPushSupport,
  getPushStatus,
  INSECURE_PUSH_MESSAGE,
  IOS_INSTALL_PUSH_MESSAGE,
  PUSH_SUBSCRIPTION_STORAGE_KEY,
  type PushClientTransport,
  type PushEnvironment,
  subscribeToPush,
  unsubscribeFromPush,
  updatePushHideContent,
  urlBase64ToUint8Array
} from '../push'

vi.mock('../log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

function createMemoryStorage() {
  const data = new Map<string, string>()
  return {
    data,
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => {
      data.set(key, value)
    },
    removeItem: (key: string) => {
      data.delete(key)
    }
  }
}

// 65-byte uncompressed P-256 test keys encoded as URL-safe base64 without padding.
const TEST_VAPID_PUBLIC_KEY =
  'BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFgDzkrxZJjSgSnfckjBJuBkr3qBUYIHBQFLXYp5Nksh8U'
const TEST_VAPID_PUBLIC_KEY_2 =
  'BOp3qBUYIHBQFLXYp5Nksh8UBEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFgDzkrxZJjSgSnfckjBJ'

function createFixture(overrides: Partial<PushEnvironment> = {}) {
  const storage = createMemoryStorage()
  const requestPermission = vi.fn(async (): Promise<NotificationPermission> => 'granted')
  const notificationApi = {
    permission: 'default' as NotificationPermission,
    requestPermission
  }

  let activeBrowserSub: {
    endpoint: string
    expirationTime: number | null
    options: { applicationServerKey?: Uint8Array | null }
    toJSON: () => {
      endpoint: string
      expirationTime: number | null
      keys: { p256dh: string; auth: string }
    }
    unsubscribe: ReturnType<typeof vi.fn>
  } | null = null

  const browserUnsubscribe = vi.fn(async () => {
    activeBrowserSub = null
    return true
  })

  let nextEndpointIndex = 0
  let hideApplicationServerKey = false
  const pushSubscribeBrowser = vi.fn(
    async (opts: { userVisibleOnly: boolean; applicationServerKey: Uint8Array }) => {
      nextEndpointIndex += 1
      const endpoint =
        nextEndpointIndex === 1
          ? 'https://push.example/sub/123'
          : `https://push.example/sub/${122 + nextEndpointIndex}`
      activeBrowserSub = {
        endpoint,
        expirationTime: null,
        options: hideApplicationServerKey
          ? {}
          : { applicationServerKey: opts.applicationServerKey },
        toJSON: () => ({
          endpoint,
          expirationTime: null,
          keys: {
            // Includes standard base64 chars to verify URL-safe no-pad normalization.
            p256dh: 'BO+/testKey==',
            auth: 'auth+/Key=='
          }
        }),
        unsubscribe: browserUnsubscribe
      }
      return activeBrowserSub
    }
  )

  const getSubscription = vi.fn(async () => activeBrowserSub)
  const registration = {
    pushManager: {
      getSubscription,
      subscribe: pushSubscribeBrowser
    }
  }

  let activeHostId: string | null = 'host-1'
  const transport: PushClientTransport & {
    pushConfig: ReturnType<typeof vi.fn>
    pushSubscribe: ReturnType<typeof vi.fn>
    pushUnsubscribe: ReturnType<typeof vi.fn>
    getAuthenticatedHostId: ReturnType<typeof vi.fn>
  } = {
    pushConfig: vi.fn(async () => ({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })),
    pushSubscribe: vi.fn(async () => ({ id: 'sub-host-1' })),
    pushUnsubscribe: vi.fn(async () => ({})),
    getAuthenticatedHostId: vi.fn(() => activeHostId)
  }

  const env: PushEnvironment = {
    isSecureContext: true,
    origin: 'https://troupe.example',
    userAgent: 'Mozilla/5.0 (Linux; Android 14) Chrome/126.0.0.0 Mobile Safari/537.36',
    platform: 'Linux armv8l',
    maxTouchPoints: 5,
    standalone: false,
    matchMedia: () => ({ matches: false }),
    serviceWorker: {
      getRegistration: vi.fn(async () => registration),
      register: vi.fn(async () => registration),
      ready: Promise.resolve(registration)
    },
    hasPushManager: true,
    Notification: notificationApi,
    storage,
    transport,
    ...overrides
  }

  return {
    env,
    storage,
    notificationApi,
    requestPermission,
    pushSubscribeBrowser,
    browserUnsubscribe,
    getSubscription,
    transport,
    setActiveHostId: (next: string | null) => {
      activeHostId = next
    },
    setHideApplicationServerKey: (hide: boolean) => {
      hideApplicationServerKey = hide
    }
  }
}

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
    await fixture.pushSubscribeBrowser({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY)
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

  it('asks to confirm moving push when another host owns the browser subscription with a different VAPID key, then supersedes the old host on confirm', async () => {
    const hostNames: Record<string, string> = {
      'host-b': 'Work Mac',
      'host-a': 'Home Mini'
    }
    const fixture = createFixture({
      resolveHostName: (hostId) => hostNames[hostId] ?? null
    })

    // 1. Subscribe Work Mac (host-b) with KEY_1.
    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect(await subscribeToPush({ hideContent: false, env: fixture.env })).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-work-mac'
    })

    // 2. Switch to Home Mini (host-a) with distinct KEY_2.
    fixture.setActiveHostId('host-a')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY_2,
      supported: true as const
    })
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      message:
        'Push notifications are on for Work Mac in this browser. Turn on to move push notifications here.'
    })

    // 3. Attempting to subscribe without confirmation returns needsMoveConfirmation
    //    and leaves Work Mac's browser subscription completely untouched.
    const promptResult = await subscribeToPush({ hideContent: true, env: fixture.env })
    expect(promptResult).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      needsMoveConfirmation: true,
      message:
        'Push notifications are on for Work Mac in this browser. Move push notifications here? This turns off push notifications for Work Mac on this browser.'
    })
    expect(fixture.browserUnsubscribe).not.toHaveBeenCalled()
    expect(fixture.pushSubscribeBrowser).toHaveBeenCalledTimes(1)
    expect(fixture.transport.pushSubscribe).toHaveBeenCalledTimes(1)

    // Work Mac is still ON if the user cancels.
    fixture.setActiveHostId('host-b')
    expect(await getPushStatus(fixture.env)).toEqual({
      state: 'on',
      hideContent: false,
      subscriptionId: 'sub-work-mac'
    })

    // 4. Confirming move on Home Mini unsubscribes Work Mac's browser endpoint,
    //    subscribes with KEY_2, registers Home Mini, and marks Work Mac superseded.
    fixture.setActiveHostId('host-a')
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-home-mini' })
    const moved = await subscribeToPush({
      hideContent: true,
      replaceOtherHost: true,
      env: fixture.env
    })
    expect(moved).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-home-mini'
    })
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(1)
    expect(fixture.pushSubscribeBrowser).toHaveBeenCalledTimes(2)
    expect(fixture.pushSubscribeBrowser).toHaveBeenLastCalledWith({
      userVisibleOnly: true,
      applicationServerKey: urlBase64ToUint8Array(TEST_VAPID_PUBLIC_KEY_2)
    })
    expect(fixture.transport.pushSubscribe).toHaveBeenLastCalledWith({
      subscription: {
        endpoint: 'https://push.example/sub/124',
        keys: { p256dh: 'BO-_testKey', auth: 'auth-_Key' }
      },
      origin: 'https://troupe.example',
      hideContent: true
    })

    // 5. Work Mac now shows OFF with a superseded note, and unsubscribing on Work Mac
    //    is a safe no-op that never revokes Home Mini's active browser endpoint.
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
    expect(await unsubscribeFromPush({ env: fixture.env })).toEqual({
      state: 'off',
      hideContent: false,
      subscriptionId: null
    })
    expect(fixture.transport.pushUnsubscribe).not.toHaveBeenCalled()
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(1)
  })

  it('detects a different-VAPID host even when the browser omits options.applicationServerKey', async () => {
    const hostNames: Record<string, string> = {
      'host-b': 'Work Mac',
      'host-a': 'Home Mini'
    }
    const fixture = createFixture({
      resolveHostName: (hostId) => hostNames[hostId] ?? null
    })
    fixture.setHideApplicationServerKey(true)

    fixture.setActiveHostId('host-b')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-work-mac' })
    expect((await subscribeToPush({ env: fixture.env })).state).toBe('on')

    fixture.setActiveHostId('host-a')
    fixture.transport.pushConfig.mockResolvedValue({
      publicKey: TEST_VAPID_PUBLIC_KEY_2,
      supported: true as const
    })

    // Even without options.applicationServerKey, stored publicKey mismatch forces confirmation.
    const prompt = await subscribeToPush({ env: fixture.env })
    expect(prompt).toEqual({
      state: 'off',
      hideContent: true,
      subscriptionId: null,
      activeOtherHost: { hostId: 'host-b', hostName: 'Work Mac' },
      needsMoveConfirmation: true,
      message:
        'Push notifications are on for Work Mac in this browser. Move push notifications here? This turns off push notifications for Work Mac on this browser.'
    })
    expect(fixture.browserUnsubscribe).not.toHaveBeenCalled()

    // Confirm replaces the endpoint with KEY_2 instead of reusing the wrong-key endpoint.
    fixture.transport.pushSubscribe.mockResolvedValueOnce({ id: 'sub-home-mini' })
    expect(await subscribeToPush({ replaceOtherHost: true, env: fixture.env })).toEqual({
      state: 'on',
      hideContent: true,
      subscriptionId: 'sub-home-mini'
    })
    expect(fixture.browserUnsubscribe).toHaveBeenCalledTimes(1)
    expect(fixture.pushSubscribeBrowser).toHaveBeenCalledTimes(2)
  })
})
