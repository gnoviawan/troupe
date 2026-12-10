import type {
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
  findOtherActiveEndpointOwners,
  hasOtherEndpointOwner,
  hideContentStorageKey,
  markEndpointOwnersSuperseded,
  PUSH_HIDE_CONTENT_STORAGE_KEY,
  PUSH_SUBSCRIPTION_STORAGE_KEY,
  PUSH_SUBSCRIPTIONS_STORAGE_KEY,
  readStoredSubscriptionForHost,
  type StoredPushSubscription,
  writeStoredSubscription
} from './push-storage'
import {
  bufferToBytes,
  DENIED_PUSH_MESSAGE,
  detectPushSupport,
  equalBytes,
  INSECURE_PUSH_MESSAGE,
  IOS_INSTALL_PUSH_MESSAGE,
  isDeviceApprovalPushError,
  isIosBrowser,
  isStandaloneDisplay,
  movePushConfirmMessage,
  NOT_APPROVED_PUSH_MESSAGE,
  normalizeBase64UrlNoPad,
  otherHostPushMessage,
  type PushBrowserSubscription,
  type PushServiceWorkerContainer,
  type PushServiceWorkerRegistration,
  type PushState,
  type PushSupportEnv,
  type PushSupportResult,
  pushErrorMessage,
  pushStateMessage,
  resolvePushSupportEnv,
  serializePushSubscription,
  supersededPushMessage,
  UNSUPPORTED_BROWSER_PUSH_MESSAGE,
  urlBase64ToUint8Array
} from './push-support'
import { savedHostsStore } from './saved-hosts'

export {
  DENIED_PUSH_MESSAGE,
  detectPushSupport,
  INSECURE_PUSH_MESSAGE,
  IOS_INSTALL_PUSH_MESSAGE,
  isDeviceApprovalPushError,
  isIosBrowser,
  isStandaloneDisplay,
  movePushConfirmMessage,
  NOT_APPROVED_PUSH_MESSAGE,
  otherHostPushMessage,
  PUSH_HIDE_CONTENT_STORAGE_KEY,
  PUSH_SUBSCRIPTION_STORAGE_KEY,
  PUSH_SUBSCRIPTIONS_STORAGE_KEY,
  type PushState,
  type PushSupportResult,
  pushErrorMessage,
  pushStateMessage,
  serializePushSubscription,
  supersededPushMessage,
  UNSUPPORTED_BROWSER_PUSH_MESSAGE,
  urlBase64ToUint8Array
}

export interface PushHostRef {
  hostId: string
  hostName: string
}

export interface PushStatus {
  state: PushState
  hideContent: boolean
  subscriptionId: string | null
  message?: string
  errorCode?: string
  /** Another host currently owns this browser origin's PushManager subscription. */
  activeOtherHost?: PushHostRef
  /** This host's previous subscription was replaced by another host on this browser. */
  supersededBy?: PushHostRef
  /** Subscribing would revoke another host's different-VAPID subscription; confirm first. */
  needsMoveConfirmation?: boolean
}

export interface PushClientTransport {
  pushConfig(): Promise<PushConfigReply>
  pushSubscribe(payload: PushSubscribePayload): Promise<PushSubscribeReply>
  pushUnsubscribe(payload: PushUnsubscribePayload): Promise<PushUnsubscribeReply>
  getAuthenticatedHostId?(): string | null
}

export interface PushEnvironment extends PushSupportEnv {
  transport?: PushClientTransport | null
}

function resolveEnv(overrides?: PushEnvironment) {
  return {
    ...resolvePushSupportEnv(overrides),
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

async function resolveHostDisplayName(
  hostId: string,
  fallbackName: string | undefined,
  resolved: ReturnType<typeof resolveEnv>
): Promise<string> {
  try {
    const lookedUp = resolved.resolveHostName
      ? await resolved.resolveHostName(hostId)
      : (await savedHostsStore().getHost(hostId))?.displayName
    if (typeof lookedUp === 'string' && lookedUp.trim().length > 0) {
      return lookedUp.trim()
    }
  } catch {
    // Saved-hosts store unavailable; fall back to cached name or host id.
  }
  return fallbackName && fallbackName.trim().length > 0 ? fallbackName.trim() : hostId
}

async function resolveOtherActiveHostRef(
  resolved: ReturnType<typeof resolveEnv>,
  hostId: string,
  endpoint: string
): Promise<PushHostRef | null> {
  const { owners, hasUnattributedLegacy } = findOtherActiveEndpointOwners(
    resolved.storage,
    hostId,
    endpoint
  )
  if (owners.length > 0) {
    const primary = owners[0]
    const hostName = await resolveHostDisplayName(primary.hostId, primary.hostName, resolved)
    return { hostId: primary.hostId, hostName }
  }
  if (hasUnattributedLegacy) {
    return { hostId: '', hostName: 'another host' }
  }
  return null
}

function browserSubMatchesKey(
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
      !stored.supersededByHostId &&
      stored.hostId === hostId &&
      browserSub.endpoint === stored.endpoint
    ) {
      return {
        state: 'on',
        hideContent,
        subscriptionId: stored.id
      }
    }

    const activeOtherHost = browserSub
      ? await resolveOtherActiveHostRef(resolved, hostId, browserSub.endpoint)
      : null

    if (stored?.supersededByHostId) {
      const supersededHostName = await resolveHostDisplayName(
        stored.supersededByHostId,
        stored.supersededByHostName,
        resolved
      )
      return {
        state: 'off',
        hideContent,
        subscriptionId: null,
        supersededBy: {
          hostId: stored.supersededByHostId,
          hostName: supersededHostName
        },
        ...(activeOtherHost ? { activeOtherHost } : {}),
        message: supersededPushMessage(supersededHostName)
      }
    }

    if (activeOtherHost) {
      return {
        state: 'off',
        hideContent,
        subscriptionId: null,
        activeOtherHost,
        message: otherHostPushMessage(activeOtherHost.hostName)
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
 *
 * A browser origin holds one PushManager subscription at a time. When another
 * host owns that subscription with a different VAPID key, `subscribeToPush`
 * returns `needsMoveConfirmation: true` without revoking the other host unless
 * `replaceOtherHost: true` is passed after user confirmation. Same-key hosts
 * share the existing endpoint without confirmation.
 */
export async function subscribeToPush(options?: {
  hideContent?: boolean
  replaceOtherHost?: boolean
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
    const hostId = resolveCurrentHostId(resolved, transport)
    if (!hostId) {
      throw new AcpTransportError(
        'AUTH_HOST_UNKNOWN',
        'Could not determine authenticated host for push subscription.'
      )
    }

    const newPublicKey = normalizeBase64UrlNoPad(config.publicKey)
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

    const currentHostName = await resolveHostDisplayName(hostId, undefined, resolved)
    let browserSub = await pushManager.getSubscription()
    if (browserSub) {
      const otherOwners = findOtherActiveEndpointOwners(
        resolved.storage,
        hostId,
        browserSub.endpoint
      )
      const selfStored = readStoredSubscriptionForHost(resolved.storage, hostId)
      const endpointOwners = [
        ...otherOwners.owners,
        ...(selfStored &&
        !selfStored.supersededByHostId &&
        selfStored.endpoint === browserSub.endpoint
          ? [selfStored]
          : [])
      ]
      const sameKey = browserSubMatchesKey(
        browserSub,
        applicationServerKey,
        newPublicKey,
        endpointOwners,
        otherOwners.hasUnattributedLegacy
      )
      if (!sameKey) {
        const otherHostRef = await resolveOtherActiveHostRef(resolved, hostId, browserSub.endpoint)
        if (otherHostRef && !options?.replaceOtherHost) {
          return {
            state: 'off',
            hideContent,
            subscriptionId: null,
            activeOtherHost: otherHostRef,
            needsMoveConfirmation: true,
            message: movePushConfirmMessage(otherHostRef.hostName)
          }
        }
        const oldEndpoint = browserSub.endpoint
        await browserSub.unsubscribe()
        browserSub = null
        if (otherHostRef) {
          const superseded = markEndpointOwnersSuperseded(
            resolved.storage,
            hostId,
            currentHostName,
            oldEndpoint
          )
          void logFrontendError({
            level: 'info',
            source: 'push',
            message: `Moved Web Push subscription to host ${hostId}; superseded ${superseded.length} prior host record(s)`
          })
        }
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
    writePushHideContent(hideContent, env, hostId)
    writeStoredSubscription(resolved.storage, {
      hostId,
      id: reply.id,
      endpoint: subscription.endpoint,
      hideContent,
      publicKey: newPublicKey,
      hostName: currentHostName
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

  if (!hostId || !stored || stored.supersededByHostId) {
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
    const existing = readStoredSubscriptionForHost(resolved.storage, hostId)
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
      hideContent,
      ...(existing?.publicKey ? { publicKey: existing.publicKey } : {}),
      ...(existing?.hostName ? { hostName: existing.hostName } : {})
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
