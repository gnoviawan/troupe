import { vi } from 'vitest'
import type { PushClientTransport, PushEnvironment } from '../push'

export function createMemoryStorage() {
  const data = new Map<string, string>()
  let shouldFailWrite: ((key: string) => boolean) | null = null
  return {
    data,
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => {
      if (shouldFailWrite?.(key)) {
        throw new Error('QuotaExceededError: storage write failed')
      }
      data.set(key, value)
    },
    removeItem: (key: string) => {
      data.delete(key)
    },
    /** Simulate private mode / quota / security errors on every write. */
    setFailWrites: (fail: boolean | ((key: string) => boolean) | null) => {
      shouldFailWrite = typeof fail === 'function' ? fail : fail ? () => true : null
    }
  }
}

// 65-byte uncompressed P-256 test keys encoded as URL-safe base64 without padding.
export const TEST_VAPID_PUBLIC_KEY =
  'BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFgDzkrxZJjSgSnfckjBJuBkr3qBUYIHBQFLXYp5Nksh8U'
export const TEST_VAPID_PUBLIC_KEY_2 =
  'BOp3qBUYIHBQFLXYp5Nksh8UBEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFgDzkrxZJjSgSnfckjBJ'

export function createFixture(overrides: Partial<PushEnvironment> = {}) {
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

export interface ExclusiveLocksHarness {
  /** Every requested lease, in request order. */
  requested: { name: string; mode: string | undefined }[]
  /** Highest number of concurrently running lease callbacks. */
  maxActive: () => number
  restore: () => void
}

/**
 * Install a real exclusive Web Locks queue on `navigator.locks`, so tests can
 * simulate several tabs of one origin contending for the same lease.
 */
export function installExclusiveNavigatorLocks(): ExclusiveLocksHarness {
  const original = navigator.locks
  const requested: { name: string; mode: string | undefined }[] = []
  let active = 0
  let maxActive = 0
  let queue: Promise<unknown> = Promise.resolve()
  Object.defineProperty(navigator, 'locks', {
    configurable: true,
    value: {
      request: (
        name: string,
        optionsOrCallback: unknown,
        maybeCallback?: unknown
      ): Promise<unknown> => {
        const options =
          typeof optionsOrCallback === 'function'
            ? undefined
            : (optionsOrCallback as { mode?: string } | undefined)
        const callback = (
          typeof optionsOrCallback === 'function' ? optionsOrCallback : maybeCallback
        ) as () => unknown
        requested.push({ name, mode: options?.mode })
        const run = queue.then(async () => {
          active += 1
          maxActive = Math.max(maxActive, active)
          try {
            return await callback()
          } finally {
            active -= 1
          }
        })
        queue = run.then(
          () => undefined,
          () => undefined
        )
        return run
      }
    }
  })
  return {
    requested,
    maxActive: () => maxActive,
    restore: () => {
      Object.defineProperty(navigator, 'locks', { configurable: true, value: original })
    }
  }
}
