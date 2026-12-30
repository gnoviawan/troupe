import type {
  PushSubscription as ProtocolPushSubscription,
  PushSubscribePayload,
  PushSubscribeReply
} from '@shared/types/generated/protocol'
import type { PushStorage, StoredPushSubscription } from './push-storage'

export type PushState =
  | 'unsupported-insecure'
  | 'unsupported-browser'
  | 'ios-needs-install'
  | 'denied'
  | 'off'
  | 'on'
  | 'error'

export const INSECURE_PUSH_MESSAGE =
  'Notifications need a secure (HTTPS) address. Open Troupe through your tunnel address or HTTPS to turn them on.'

export const IOS_INSTALL_PUSH_MESSAGE =
  'On iPhone and iPad, add Troupe to your Home Screen first, then turn on notifications here.'

export const UNSUPPORTED_BROWSER_PUSH_MESSAGE =
  'This browser does not support Web Push notifications.'

export const DENIED_PUSH_MESSAGE =
  'Notifications are blocked in this browser. Allow them in your browser site settings, then try again.'

export const NOT_APPROVED_PUSH_MESSAGE =
  'Approve this device on the host before turning on push notifications.'

export const PUSH_BOTH_OFF_MESSAGE = 'Push is off for both hosts. Turn it on again.'

export const PUSH_STORAGE_SAVE_FAILED_MESSAGE =
  "Couldn't save notification settings on this device. Push stays off."

export function moveNotPreparedMessage(oldHostName: string): string {
  return `Couldn't save notification settings on this device. Push notifications stay on for ${oldHostName} in this browser.`
}

export function moveFailedRestoredMessage(oldHostName: string): string {
  return `Could not move push notifications here. Push notifications are still on for ${oldHostName} in this browser.`
}

export function otherHostPushMessage(hostName: string): string {
  return `Push notifications are on for ${hostName} in this browser. Turn on to move push notifications here.`
}

export function movePushConfirmMessage(hostName: string): string {
  return `Push notifications are on for ${hostName} in this browser. Move push notifications here? This turns off push notifications for ${hostName} on this browser.`
}

export function supersededPushMessage(hostName: string): string {
  return `Push notifications are off here because push was moved to ${hostName} in this browser.`
}

export interface PushNotificationApi {
  permission: NotificationPermission
  requestPermission(): Promise<NotificationPermission>
}

export interface PushBrowserSubscription {
  endpoint: string
  expirationTime?: number | null
  options?: { applicationServerKey?: ArrayBuffer | ArrayBufferView | null }
  toJSON?: () => {
    endpoint?: string
    expirationTime?: number | null
    keys?: { p256dh?: string; auth?: string }
  }
  getKey?: (name: 'p256dh' | 'auth') => ArrayBuffer | null
  unsubscribe(): Promise<boolean>
}

export interface PushServiceWorkerRegistration {
  pushManager?: {
    getSubscription(): Promise<PushBrowserSubscription | null>
    subscribe(options: {
      userVisibleOnly: boolean
      applicationServerKey: Uint8Array<ArrayBuffer>
    }): Promise<PushBrowserSubscription>
  }
}

export interface PushServiceWorkerContainer {
  ready?: Promise<PushServiceWorkerRegistration>
  getRegistration?: (scope?: string) => Promise<PushServiceWorkerRegistration | undefined>
  register?: (scriptURL: string) => Promise<PushServiceWorkerRegistration>
}

export interface PushSupportEnv {
  isSecureContext?: boolean
  origin?: string
  hostId?: string | null
  resolveHostName?: (hostId: string) => Promise<string | null> | string | null
  registerSubscriptionForHost?: (
    hostId: string,
    payload: PushSubscribePayload
  ) => Promise<PushSubscribeReply>
  /** Revoke a host's push subscription record by id (move rollback / reload recovery). */
  unregisterSubscriptionForHost?: (hostId: string, subscriptionId: string) => Promise<void>
  userAgent?: string
  platform?: string
  maxTouchPoints?: number
  standalone?: boolean
  matchMedia?: (query: string) => { matches: boolean }
  serviceWorker?: PushServiceWorkerContainer | null
  hasPushManager?: boolean
  Notification?: PushNotificationApi | null
  storage?: PushStorage | null
}

export type PushSupportResult =
  | 'supported'
  | 'unsupported-insecure'
  | 'ios-needs-install'
  | 'unsupported-browser'
  | 'denied'

export function resolvePushSupportEnv(overrides?: PushSupportEnv) {
  const win = typeof window !== 'undefined' ? window : undefined
  const nav =
    typeof navigator !== 'undefined'
      ? (navigator as Navigator & { standalone?: boolean })
      : undefined

  return {
    isSecureContext:
      overrides?.isSecureContext ??
      (win && typeof win.isSecureContext === 'boolean' ? win.isSecureContext : false),
    origin: overrides?.origin ?? win?.location?.origin ?? '',
    hasExplicitHostId: Boolean(overrides && 'hostId' in overrides),
    hostId:
      overrides && 'hostId' in overrides && typeof overrides.hostId === 'string' && overrides.hostId
        ? overrides.hostId
        : null,
    userAgent: overrides?.userAgent ?? nav?.userAgent ?? '',
    platform: overrides?.platform ?? nav?.platform ?? '',
    maxTouchPoints: overrides?.maxTouchPoints ?? nav?.maxTouchPoints ?? 0,
    standalone: overrides?.standalone ?? nav?.standalone ?? false,
    matchMedia:
      overrides?.matchMedia ??
      (win && typeof win.matchMedia === 'function' ? win.matchMedia.bind(win) : undefined),
    serviceWorker:
      overrides && 'serviceWorker' in overrides
        ? (overrides.serviceWorker ?? null)
        : ((nav?.serviceWorker as PushServiceWorkerContainer | undefined) ?? null),
    hasPushManager:
      overrides?.hasPushManager ??
      (typeof PushManager !== 'undefined' || (win !== undefined && 'PushManager' in win)),
    Notification:
      overrides && 'Notification' in overrides
        ? (overrides.Notification ?? null)
        : typeof Notification !== 'undefined'
          ? Notification
          : null,
    storage:
      overrides && 'storage' in overrides
        ? (overrides.storage ?? null)
        : (() => {
            try {
              return win?.localStorage ?? null
            } catch {
              return null
            }
          })(),
    resolveHostName: overrides?.resolveHostName,
    registerSubscriptionForHost: overrides?.registerSubscriptionForHost,
    unregisterSubscriptionForHost: overrides?.unregisterSubscriptionForHost
  }
}

export function isIosBrowser(env?: PushSupportEnv): boolean {
  const resolved = resolvePushSupportEnv(env)
  if (/iPad|iPhone|iPod/i.test(resolved.userAgent)) return true
  return resolved.platform === 'MacIntel' && resolved.maxTouchPoints > 1
}

export function isStandaloneDisplay(env?: PushSupportEnv): boolean {
  const resolved = resolvePushSupportEnv(env)
  if (resolved.standalone) return true
  try {
    return resolved.matchMedia?.('(display-mode: standalone)')?.matches === true
  } catch {
    return false
  }
}

/**
 * Evaluate whether Web Push can be turned on in the current browser context.
 * Secure context and iOS Home Screen installation are checked before API
 * presence because iOS Safari hides PushManager/Notification until installed.
 */
export function detectPushSupport(env?: PushSupportEnv): PushSupportResult {
  const resolved = resolvePushSupportEnv(env)
  if (!resolved.isSecureContext) return 'unsupported-insecure'
  if (isIosBrowser(env) && !isStandaloneDisplay(env)) return 'ios-needs-install'
  if (!resolved.serviceWorker || !resolved.hasPushManager || !resolved.Notification) {
    return 'unsupported-browser'
  }
  if (resolved.Notification.permission === 'denied') return 'denied'
  return 'supported'
}

export function pushStateMessage(state: PushState): string | undefined {
  switch (state) {
    case 'unsupported-insecure':
      return INSECURE_PUSH_MESSAGE
    case 'ios-needs-install':
      return IOS_INSTALL_PUSH_MESSAGE
    case 'unsupported-browser':
      return UNSUPPORTED_BROWSER_PUSH_MESSAGE
    case 'denied':
      return DENIED_PUSH_MESSAGE
    default:
      return undefined
  }
}

export function isDeviceApprovalPushError(code?: string): boolean {
  return (
    code === 'DEVICE_PENDING' ||
    code === 'DEVICE_REJECTED' ||
    code === 'DEVICE_REVOKED' ||
    code === 'AUTH_NOT_A_DEVICE' ||
    code === 'AUTH_REVOKED' ||
    code === 'AUTH_NOT_APPROVED'
  )
}

export function pushErrorMessage(code?: string, fallback?: string): string {
  switch (code) {
    case 'DEVICE_PENDING':
      return NOT_APPROVED_PUSH_MESSAGE
    case 'DEVICE_REJECTED':
    case 'DEVICE_REVOKED':
    case 'AUTH_REVOKED':
    case 'AUTH_NOT_APPROVED':
      return 'This device is not approved for push notifications.'
    case 'AUTH_NOT_A_DEVICE':
      return 'Pair this device before turning on push notifications.'
    case 'PUSH_RATE_LIMITED':
      return 'Too many push requests. Try again in a minute.'
    case 'PUSH_LIMIT':
      return 'Too many push subscriptions on this device. Remove an old one and try again.'
    default:
      return fallback || 'Could not update push notifications.'
  }
}

export function urlBase64ToUint8Array(base64Url: string): Uint8Array<ArrayBuffer> {
  const normalized = base64Url.replaceAll('-', '+').replaceAll('_', '/')
  const padding = '='.repeat((4 - (normalized.length % 4)) % 4)
  const raw = atob(normalized + padding)
  const bytes = new Uint8Array(new ArrayBuffer(raw.length))
  for (let i = 0; i < raw.length; i++) {
    bytes[i] = raw.charCodeAt(i)
  }
  return bytes
}

export function bytesToBase64UrlNoPad(bytes: Uint8Array): string {
  let binary = ''
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i])
  }
  return btoa(binary).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '')
}

export function normalizeBase64UrlNoPad(value: string): string {
  return value.replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '')
}

export function bufferToBytes(input: ArrayBuffer | ArrayBufferView): Uint8Array {
  if (input instanceof ArrayBuffer) return new Uint8Array(input)
  return new Uint8Array(input.buffer, input.byteOffset, input.byteLength)
}

export function equalBytes(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false
  for (let i = 0; i < a.length; i++) {
    if (a[i] !== b[i]) return false
  }
  return true
}

export function browserSubMatchesKey(
  browserSub: PushBrowserSubscription,
  applicationServerKey: Uint8Array,
  newPublicKey: string,
  endpointOwners: StoredPushSubscription[],
  hasUnattributedLegacy: boolean
): boolean {
  if (browserSub.options?.applicationServerKey) {
    return equalBytes(bufferToBytes(browserSub.options.applicationServerKey), applicationServerKey)
  }
  // When a browser hides `options.applicationServerKey`, only treat the
  // existing subscription as same-key when every active local owner explicitly
  // recorded the matching VAPID public key.
  if (hasUnattributedLegacy || endpointOwners.length === 0) return false
  return endpointOwners.every(
    (owner) =>
      typeof owner.publicKey === 'string' &&
      owner.publicKey.length > 0 &&
      normalizeBase64UrlNoPad(owner.publicKey) === newPublicKey
  )
}

export async function getExistingPushRegistration(
  sw: PushServiceWorkerContainer | null
): Promise<PushServiceWorkerRegistration | null> {
  if (!sw) return null
  if (typeof sw.getRegistration === 'function') {
    const existing = await sw.getRegistration('/')
    if (existing) return existing
  }
  if (sw.ready) {
    return sw.ready
  }
  return null
}

export async function ensurePushRegistration(
  sw: PushServiceWorkerContainer | null
): Promise<PushServiceWorkerRegistration> {
  if (!sw) throw new Error('Service worker unavailable')
  if (typeof sw.getRegistration === 'function') {
    const existing = await sw.getRegistration('/')
    if (existing?.pushManager) return existing
  }
  if (typeof sw.register === 'function') {
    const registered = await sw.register('/sw.js')
    if (sw.ready) {
      const ready = await sw.ready
      if (ready?.pushManager) return ready
    }
    if (registered?.pushManager) return registered
  }
  if (sw.ready) {
    const ready = await sw.ready
    if (ready?.pushManager) return ready
  }
  throw new Error('Service worker PushManager unavailable')
}

export function serializePushSubscription(sub: PushBrowserSubscription): ProtocolPushSubscription {
  const json = typeof sub.toJSON === 'function' ? sub.toJSON() : {}
  const endpoint = json.endpoint ?? sub.endpoint
  const rawP256dh =
    json.keys?.p256dh ??
    (() => {
      const key = sub.getKey?.('p256dh')
      return key ? bytesToBase64UrlNoPad(new Uint8Array(key)) : ''
    })()
  const rawAuth =
    json.keys?.auth ??
    (() => {
      const key = sub.getKey?.('auth')
      return key ? bytesToBase64UrlNoPad(new Uint8Array(key)) : ''
    })()
  if (!endpoint || !rawP256dh || !rawAuth) {
    throw new Error('Browser returned an incomplete push subscription')
  }
  const expirationTime = json.expirationTime ?? sub.expirationTime
  return {
    endpoint,
    keys: {
      p256dh: normalizeBase64UrlNoPad(rawP256dh),
      auth: normalizeBase64UrlNoPad(rawAuth)
    },
    ...(typeof expirationTime === 'number' && Number.isFinite(expirationTime)
      ? { expirationTime }
      : {})
  }
}
