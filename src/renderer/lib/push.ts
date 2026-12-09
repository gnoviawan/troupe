import type {
  PushSubscription as ProtocolPushSubscription,
  PushConfigReply,
  PushSubscribePayload,
  PushSubscribeReply,
  PushUnsubscribePayload,
  PushUnsubscribeReply
} from '@shared/types/generated/protocol'
import { AcpTransportError, getAcpTransport } from './acp-transport'
import { logFrontendError } from './log-api'
import {
  clearStoredSubscriptionForHost,
  hasOtherEndpointOwner,
  hideContentStorageKey,
  PUSH_HIDE_CONTENT_STORAGE_KEY,
  PUSH_SUBSCRIPTION_STORAGE_KEY,
  PUSH_SUBSCRIPTIONS_STORAGE_KEY,
  type PushStorage,
  readStoredSubscriptionForHost,
  writeStoredSubscription
} from './push-storage'

export {
  PUSH_HIDE_CONTENT_STORAGE_KEY,
  PUSH_SUBSCRIPTION_STORAGE_KEY,
  PUSH_SUBSCRIPTIONS_STORAGE_KEY
}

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

export interface PushStatus {
  state: PushState
  hideContent: boolean
  subscriptionId: string | null
  message?: string
  errorCode?: string
}

export interface PushClientTransport {
  pushConfig(): Promise<PushConfigReply>
  pushSubscribe(payload: PushSubscribePayload): Promise<PushSubscribeReply>
  pushUnsubscribe(payload: PushUnsubscribePayload): Promise<PushUnsubscribeReply>
  getAuthenticatedHostId?(): string | null
}

interface PushNotificationApi {
  permission: NotificationPermission
  requestPermission(): Promise<NotificationPermission>
}

interface PushBrowserSubscription {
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

interface PushServiceWorkerRegistration {
  pushManager?: {
    getSubscription(): Promise<PushBrowserSubscription | null>
    subscribe(options: {
      userVisibleOnly: boolean
      applicationServerKey: Uint8Array<ArrayBuffer>
    }): Promise<PushBrowserSubscription>
  }
}

interface PushServiceWorkerContainer {
  ready?: Promise<PushServiceWorkerRegistration>
  getRegistration?: (scope?: string) => Promise<PushServiceWorkerRegistration | undefined>
  register?: (scriptURL: string) => Promise<PushServiceWorkerRegistration>
}

export interface PushEnvironment {
  isSecureContext?: boolean
  origin?: string
  hostId?: string | null
  userAgent?: string
  platform?: string
  maxTouchPoints?: number
  standalone?: boolean
  matchMedia?: (query: string) => { matches: boolean }
  serviceWorker?: PushServiceWorkerContainer | null
  hasPushManager?: boolean
  Notification?: PushNotificationApi | null
  storage?: PushStorage | null
  transport?: PushClientTransport | null
}

function resolveEnv(overrides?: PushEnvironment) {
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
    transport: overrides?.transport ?? null
  }
}

function defaultTransport(): PushClientTransport {
  const transport = getAcpTransport()
  if (!transport.pushConfig || !transport.pushSubscribe || !transport.pushUnsubscribe) {
    throw new AcpTransportError('PUSH_UNSUPPORTED', 'Push transport is not available on this host')
  }
  return {
    pushConfig: () => transport.pushConfig!(),
    pushSubscribe: (payload) => transport.pushSubscribe!(payload),
    pushUnsubscribe: (payload) => transport.pushUnsubscribe!(payload),
    getAuthenticatedHostId: () => transport.getAuthenticatedHostId?.() ?? null
  }
}

function resolveCurrentHostId(
  resolved: ReturnType<typeof resolveEnv>,
  transport?: PushClientTransport | null
): string | null {
  if (resolved.hasExplicitHostId) {
    return resolved.hostId
  }
  const fromTransport = transport?.getAuthenticatedHostId?.() ?? null
  if (fromTransport) return fromTransport
  if (!resolved.transport) {
    return getAcpTransport().getAuthenticatedHostId?.() ?? null
  }
  return null
}

export function isIosBrowser(env?: PushEnvironment): boolean {
  const resolved = resolveEnv(env)
  if (/iPad|iPhone|iPod/i.test(resolved.userAgent)) return true
  return resolved.platform === 'MacIntel' && resolved.maxTouchPoints > 1
}

export function isStandaloneDisplay(env?: PushEnvironment): boolean {
  const resolved = resolveEnv(env)
  if (resolved.standalone) return true
  try {
    return resolved.matchMedia?.('(display-mode: standalone)')?.matches === true
  } catch {
    return false
  }
}

export type PushSupportResult =
  | 'supported'
  | 'unsupported-insecure'
  | 'ios-needs-install'
  | 'unsupported-browser'
  | 'denied'

/**
 * Evaluate whether Web Push can be turned on in the current browser context.
 * Secure context and iOS Home Screen installation are checked before API
 * presence because iOS Safari hides PushManager/Notification until installed.
 */
export function detectPushSupport(env?: PushEnvironment): PushSupportResult {
  const resolved = resolveEnv(env)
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

function bytesToBase64UrlNoPad(bytes: Uint8Array): string {
  let binary = ''
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i])
  }
  return btoa(binary).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '')
}

function normalizeBase64UrlNoPad(value: string): string {
  return value.replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '')
}

function bufferToBytes(input: ArrayBuffer | ArrayBufferView): Uint8Array {
  if (input instanceof ArrayBuffer) return new Uint8Array(input)
  return new Uint8Array(input.buffer, input.byteOffset, input.byteLength)
}

function equalBytes(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false
  for (let i = 0; i < a.length; i++) {
    if (a[i] !== b[i]) return false
  }
  return true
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

/** Hide message content defaults to ON for privacy, scoped per authenticated host. */
export function readPushHideContent(env?: PushEnvironment): boolean {
  const resolved = resolveEnv(env)
  const { storage } = resolved
  if (!storage) return true
  const hostId = resolveCurrentHostId(resolved, resolved.transport)
  try {
    const raw = storage.getItem(hideContentStorageKey(hostId))
    if (raw === 'false') return false
    if (raw === 'true') return true
    const stored = readStoredSubscriptionForHost(storage, hostId)
    return stored ? stored.hideContent : true
  } catch {
    return true
  }
}

export function writePushHideContent(
  hideContent: boolean,
  env?: PushEnvironment,
  hostIdOverride?: string | null
): void {
  const resolved = resolveEnv(env)
  const { storage } = resolved
  if (!storage) return
  const hostId =
    hostIdOverride !== undefined
      ? hostIdOverride
      : resolveCurrentHostId(resolved, resolved.transport)
  try {
    storage.setItem(hideContentStorageKey(hostId), hideContent ? 'true' : 'false')
  } catch {
    // Ignore storage write errors.
  }
}

async function getExistingRegistration(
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

async function ensureRegistration(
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

function extractErrorCode(error: unknown): string | undefined {
  if (error instanceof AcpTransportError) return error.code
  if (error && typeof error === 'object' && 'code' in error && typeof error.code === 'string') {
    return error.code
  }
  return undefined
}

/** Read current push state without prompting for permission or hitting the network. */
export async function getPushStatus(env?: PushEnvironment): Promise<PushStatus> {
  const resolved = resolveEnv(env)
  const hideContent = readPushHideContent(env)
  const support = detectPushSupport(env)
  if (support !== 'supported') {
    return {
      state: support,
      hideContent,
      subscriptionId: null,
      message: pushStateMessage(support)
    }
  }
  const hostId = resolveCurrentHostId(resolved, resolved.transport)
  if (!hostId) {
    return {
      state: 'off',
      hideContent,
      subscriptionId: null
    }
  }
  const stored = readStoredSubscriptionForHost(resolved.storage, hostId)
  try {
    const registration = await getExistingRegistration(resolved.serviceWorker)
    const browserSub = await registration?.pushManager?.getSubscription()
    if (
      browserSub &&
      stored &&
      stored.hostId === hostId &&
      browserSub.endpoint === stored.endpoint
    ) {
      return {
        state: 'on',
        hideContent,
        subscriptionId: stored.id
      }
    }
    return {
      state: 'off',
      hideContent,
      subscriptionId: null
    }
  } catch (error: unknown) {
    const code = extractErrorCode(error)
    void logFrontendError({
      level: 'warn',
      source: 'push',
      message: `Failed to inspect push subscription state: ${error instanceof Error ? error.message : String(error)}`
    })
    return {
      state: 'error',
      hideContent,
      subscriptionId: null,
      errorCode: code,
      message: pushErrorMessage(code, 'Could not read push notification status.')
    }
  }
}

/**
 * Turn on Web Push notifications on this device.
 * Call ONLY from a user gesture (for example, toggling the settings switch).
 */
export async function subscribeToPush(options?: {
  hideContent?: boolean
  env?: PushEnvironment
}): Promise<PushStatus> {
  const env = options?.env
  const resolved = resolveEnv(env)
  const hideContent = options?.hideContent ?? readPushHideContent(env)

  const support = detectPushSupport(env)
  if (support !== 'supported') {
    return {
      state: support,
      hideContent,
      subscriptionId: null,
      message: pushStateMessage(support)
    }
  }

  const notificationApi = resolved.Notification!
  try {
    let permission = notificationApi.permission
    if (permission !== 'granted') {
      permission = await notificationApi.requestPermission()
    }
    if (permission === 'denied') {
      return {
        state: 'denied',
        hideContent,
        subscriptionId: null,
        message: DENIED_PUSH_MESSAGE
      }
    }
    if (permission !== 'granted') {
      return {
        state: 'off',
        hideContent,
        subscriptionId: null
      }
    }

    const transport = resolved.transport ?? defaultTransport()
    const config = await transport.pushConfig()
    const applicationServerKey = urlBase64ToUint8Array(config.publicKey)
    const registration = await ensureRegistration(resolved.serviceWorker)
    const pushManager = registration.pushManager
    if (!pushManager) {
      return {
        state: 'unsupported-browser',
        hideContent,
        subscriptionId: null,
        message: UNSUPPORTED_BROWSER_PUSH_MESSAGE
      }
    }

    let browserSub = await pushManager.getSubscription()
    if (browserSub?.options?.applicationServerKey) {
      const existingKey = bufferToBytes(browserSub.options.applicationServerKey)
      if (!equalBytes(existingKey, applicationServerKey)) {
        await browserSub.unsubscribe()
        browserSub = null
      }
    }
    if (!browserSub) {
      browserSub = await pushManager.subscribe({
        userVisibleOnly: true,
        applicationServerKey
      })
    }

    const subscription = serializePushSubscription(browserSub)
    const reply = await transport.pushSubscribe({
      subscription,
      origin: resolved.origin,
      hideContent
    })
    const hostId = resolveCurrentHostId(resolved, transport)
    if (!hostId) {
      throw new AcpTransportError(
        'AUTH_HOST_UNKNOWN',
        'Could not determine authenticated host for push subscription.'
      )
    }
    writePushHideContent(hideContent, env, hostId)
    writeStoredSubscription(resolved.storage, {
      hostId,
      id: reply.id,
      endpoint: subscription.endpoint,
      hideContent
    })
    void logFrontendError({
      level: 'info',
      source: 'push',
      message: `Web Push subscription enabled for host ${hostId} (hideContent=${hideContent})`
    })
    return {
      state: 'on',
      hideContent,
      subscriptionId: reply.id
    }
  } catch (error: unknown) {
    const code = extractErrorCode(error)
    void logFrontendError({
      level: 'warn',
      source: 'push',
      message: `Web Push subscribe failed (${code ?? 'unknown'}): ${error instanceof Error ? error.message : String(error)}`
    })
    return {
      state: 'error',
      hideContent,
      subscriptionId: null,
      errorCode: code,
      message: pushErrorMessage(code, error instanceof Error ? error.message : undefined)
    }
  }
}

/** Turn off Web Push notifications on this device for the current authenticated host. */
export async function unsubscribeFromPush(options?: {
  env?: PushEnvironment
}): Promise<PushStatus> {
  const env = options?.env
  const resolved = resolveEnv(env)
  const hideContent = readPushHideContent(env)
  const hostId = resolveCurrentHostId(resolved, resolved.transport)
  const stored = readStoredSubscriptionForHost(resolved.storage, hostId)

  if (!hostId || !stored) {
    return {
      state: 'off',
      hideContent,
      subscriptionId: null
    }
  }

  try {
    const transport = resolved.transport ?? defaultTransport()
    try {
      await transport.pushUnsubscribe({ id: stored.id })
    } catch (error: unknown) {
      // Already removed on the host (e.g. 410 Gone or rotated) — finish local cleanup.
      if (extractErrorCode(error) !== 'PUSH_NOT_FOUND') {
        throw error
      }
    }

    clearStoredSubscriptionForHost(resolved.storage, hostId)
    const registration = await getExistingRegistration(resolved.serviceWorker)
    const browserSub = await registration?.pushManager?.getSubscription()
    if (
      browserSub &&
      browserSub.endpoint === stored.endpoint &&
      !hasOtherEndpointOwner(resolved.storage, hostId, browserSub.endpoint)
    ) {
      await browserSub.unsubscribe()
    }
    void logFrontendError({
      level: 'info',
      source: 'push',
      message: `Web Push subscription disabled for host ${hostId}`
    })
    return {
      state: 'off',
      hideContent,
      subscriptionId: null
    }
  } catch (error: unknown) {
    const code = extractErrorCode(error)
    void logFrontendError({
      level: 'warn',
      source: 'push',
      message: `Web Push unsubscribe failed (${code ?? 'unknown'}): ${error instanceof Error ? error.message : String(error)}`
    })
    return {
      state: 'error',
      hideContent,
      subscriptionId: stored.id,
      errorCode: code,
      message: pushErrorMessage(code, error instanceof Error ? error.message : undefined)
    }
  }
}

/** Persist the hideContent preference and sync it with the current host if subscribed. */
export async function updatePushHideContent(
  hideContent: boolean,
  options?: { env?: PushEnvironment }
): Promise<PushStatus> {
  const env = options?.env
  const resolved = resolveEnv(env)

  const current = await getPushStatus(env)
  const hostId = resolveCurrentHostId(resolved, resolved.transport)
  if (current.state !== 'on' || !hostId) {
    writePushHideContent(hideContent, env, hostId)
    return { ...current, hideContent }
  }

  try {
    const registration = await getExistingRegistration(resolved.serviceWorker)
    const browserSub = await registration?.pushManager?.getSubscription()
    if (!browserSub) {
      clearStoredSubscriptionForHost(resolved.storage, hostId)
      writePushHideContent(hideContent, env, hostId)
      return { state: 'off', hideContent, subscriptionId: null }
    }
    const transport = resolved.transport ?? defaultTransport()
    const subscription = serializePushSubscription(browserSub)
    const reply = await transport.pushSubscribe({
      subscription,
      origin: resolved.origin,
      hideContent
    })
    writePushHideContent(hideContent, env, hostId)
    writeStoredSubscription(resolved.storage, {
      hostId,
      id: reply.id,
      endpoint: subscription.endpoint,
      hideContent
    })
    return {
      state: 'on',
      hideContent,
      subscriptionId: reply.id
    }
  } catch (error: unknown) {
    const code = extractErrorCode(error)
    void logFrontendError({
      level: 'warn',
      source: 'push',
      message: `Web Push hideContent update failed (${code ?? 'unknown'}): ${error instanceof Error ? error.message : String(error)}`
    })
    return {
      state: 'error',
      hideContent: current.hideContent,
      subscriptionId: current.subscriptionId,
      errorCode: code,
      message: pushErrorMessage(code, error instanceof Error ? error.message : undefined)
    }
  }
}
