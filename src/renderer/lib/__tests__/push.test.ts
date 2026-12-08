import { beforeEach, describe, expect, it, vi } from 'vitest'
import { AcpTransportError } from '../acp-transport/types'
import {
  detectPushSupport,
  getPushStatus,
  INSECURE_PUSH_MESSAGE,
  IOS_INSTALL_PUSH_MESSAGE,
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

// 65-byte uncompressed P-256 test key encoded as URL-safe base64 without padding.
const TEST_VAPID_PUBLIC_KEY =
  'BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFgDzkrxZJjSgSnfckjBJuBkr3qBUYIHBQFLXYp5Nksh8U'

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
    options: { applicationServerKey: Uint8Array }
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

  const pushSubscribeBrowser = vi.fn(
    async (opts: { userVisibleOnly: boolean; applicationServerKey: Uint8Array }) => {
      activeBrowserSub = {
        endpoint: 'https://push.example/sub/123',
        expirationTime: null,
        options: { applicationServerKey: opts.applicationServerKey },
        toJSON: () => ({
          endpoint: 'https://push.example/sub/123',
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

  const transport: PushClientTransport & {
    pushConfig: ReturnType<typeof vi.fn>
    pushSubscribe: ReturnType<typeof vi.fn>
    pushUnsubscribe: ReturnType<typeof vi.fn>
  } = {
    pushConfig: vi.fn(async () => ({
      publicKey: TEST_VAPID_PUBLIC_KEY,
      supported: true as const
    })),
    pushSubscribe: vi.fn(async () => ({ id: 'sub-host-1' })),
    pushUnsubscribe: vi.fn(async () => ({}))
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
    transport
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
})
