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
  type PushMoveRecoveryResult,
  recoverPushMove,
  runDeduplicatedMoveRecovery
} from './push-move'
import {
  clearPushBothOffNotice,
  clearPushMoveInProgress,
  clearStoredSubscriptionForHost,
  findOtherActiveEndpointOwners,
  hasOtherEndpointOwner,
  hasPushBothOffNotice,
  hideContentStorageKey,
  markEndpointOwnersSuperseded,
  PUSH_BOTH_OFF_STORAGE_KEY,
  PUSH_HIDE_CONTENT_STORAGE_KEY,
  PUSH_MOVE_STORAGE_KEY,
  PUSH_SUBSCRIPTION_STORAGE_KEY,
  PUSH_SUBSCRIPTIONS_STORAGE_KEY,
  type PushMoveInProgress,
  readPushMoveInProgress,
  readStoredSubscriptionForHost,
  writePushMoveInProgress,
  writeStoredSubscription
} from './push-storage'
import {
  browserSubMatchesKey,
  bufferToBytes,
  bytesToBase64UrlNoPad,
  DENIED_PUSH_MESSAGE,
  detectPushSupport,
  ensurePushRegistration,
  getExistingPushRegistration,
  INSECURE_PUSH_MESSAGE,
  IOS_INSTALL_PUSH_MESSAGE,
  isDeviceApprovalPushError,
  isIosBrowser,
  isStandaloneDisplay,
  moveFailedRestoredMessage,
  movePushConfirmMessage,
  NOT_APPROVED_PUSH_MESSAGE,
  normalizeBase64UrlNoPad,
  otherHostPushMessage,
  PUSH_BOTH_OFF_MESSAGE,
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
  moveFailedRestoredMessage,
  movePushConfirmMessage,
  NOT_APPROVED_PUSH_MESSAGE,
  otherHostPushMessage,
  PUSH_BOTH_OFF_MESSAGE,
  PUSH_BOTH_OFF_STORAGE_KEY,
  PUSH_HIDE_CONTENT_STORAGE_KEY,
  PUSH_MOVE_STORAGE_KEY,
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
  /** A confirmed move failed and the previous host was restored; show a Retry action. */
  retryMove?: boolean
  /** Move and rollback both failed; both hosts are off until the user turns push on again. */
  bothOff?: boolean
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

function extractErrorCode(error: unknown): string | undefined {
  if (error instanceof AcpTransportError) return error.code
  if (error && typeof error === 'object' && 'code' in error && typeof error.code === 'string') {
    return error.code
  }
  return undefined
}

function tryDefaultTransport(): PushClientTransport | null {
  try {
    return defaultTransport()
  } catch {
    return null
  }
}

function runInterruptedMoveRecovery(
  resolved: ReturnType<typeof resolveEnv>,
  transport: PushClientTransport | null
): Promise<{ move: PushMoveInProgress; result: PushMoveRecoveryResult } | null> {
  return runDeduplicatedMoveRecovery({
    storage: resolved.storage,
    serviceWorker: resolved.serviceWorker,
    origin: resolved.origin,
    getCurrentHostAndTransport: () => {
      const activeTransport = transport ?? tryDefaultTransport()
      return {
        currentHostId: resolveCurrentHostId(resolved, activeTransport),
        currentTransport: activeTransport
      }
    },
    registerSubscriptionForHost: resolved.registerSubscriptionForHost
  })
}

/** Resume recovery if a previous page session reloaded mid-move. */
export async function recoverInterruptedPushMove(
  env?: PushEnvironment
): Promise<PushMoveRecoveryResult | null> {
  const resolved = resolveEnv(env)
  if (!resolved.storage || !readPushMoveInProgress(resolved.storage)) return null
  const recovered = await runInterruptedMoveRecovery(resolved, resolved.transport)
  return recovered?.result ?? null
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
  try {
    const recovered = await runInterruptedMoveRecovery(resolved, resolved.transport)
    if (recovered) {
      if (recovered.result.kind === 'restored-old' && hostId === recovered.move.newHostId) {
        return {
          state: 'error',
          hideContent,
          subscriptionId: null,
          retryMove: true,
          activeOtherHost: {
            hostId: recovered.move.oldHostId,
            hostName: recovered.move.oldHostName
          },
          message: moveFailedRestoredMessage(recovered.move.oldHostName)
        }
      }
      if (recovered.result.kind === 'both-off') {
        return {
          state: 'off',
          hideContent,
          subscriptionId: null,
          bothOff: true,
          message: PUSH_BOTH_OFF_MESSAGE
        }
      }
    }

    const stored = readStoredSubscriptionForHost(resolved.storage, hostId)
    const registration = await getExistingPushRegistration(resolved.serviceWorker)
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

    if (hasPushBothOffNotice(resolved.storage, hostId) && !activeOtherHost) {
      return {
        state: 'off',
        hideContent,
        subscriptionId: null,
        bothOff: true,
        message: PUSH_BOTH_OFF_MESSAGE
      }
    }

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
  let pendingMove: PushMoveInProgress | null = null
  let moveRevokedOldEndpoint = false
  let activePushManager: PushServiceWorkerRegistration['pushManager']
  let activeTransport: PushClientTransport | null = null
  let activeHostId: string | null = null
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
    activeTransport = transport
    const config = await transport.pushConfig()
    const hostId = resolveCurrentHostId(resolved, transport)
    if (!hostId) {
      throw new AcpTransportError(
        'AUTH_HOST_UNKNOWN',
        'Could not determine authenticated host for push subscription.'
      )
    }
    activeHostId = hostId

    const newPublicKey = normalizeBase64UrlNoPad(config.publicKey)
    const applicationServerKey = urlBase64ToUint8Array(config.publicKey)
    const registration = await ensurePushRegistration(resolved.serviceWorker)
    const pushManager = registration.pushManager
    activePushManager = pushManager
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
        if (otherHostRef) {
          const primaryOwner = otherOwners.owners[0] ?? null
          const oldPublicKey =
            primaryOwner?.publicKey ??
            (browserSub.options?.applicationServerKey
              ? bytesToBase64UrlNoPad(bufferToBytes(browserSub.options.applicationServerKey))
              : undefined)
          pendingMove = {
            newHostId: hostId,
            newHostName: currentHostName,
            newHideContent: hideContent,
            oldHostId: primaryOwner?.hostId ?? '',
            oldHostName: otherHostRef.hostName,
            oldSubscriptionId: primaryOwner?.id ?? '',
            oldEndpoint: browserSub.endpoint,
            ...(oldPublicKey ? { oldPublicKey } : {}),
            oldHideContent: primaryOwner?.hideContent ?? true,
            ...(primaryOwner ? {} : { oldWasUnattributedLegacy: true })
          }
          // Persist move marker BEFORE step (a) so reload mid-move resumes recovery.
          writePushMoveInProgress(resolved.storage, pendingMove)
        }
        // Step (a): unsubscribe the old browser endpoint.
        await browserSub.unsubscribe()
        browserSub = null
        if (pendingMove) moveRevokedOldEndpoint = true
      }
    }

    // Step (b): subscribe the browser with the new host's VAPID key.
    if (!browserSub) {
      browserSub = await pushManager.subscribe({
        userVisibleOnly: true,
        applicationServerKey
      })
    }

    // Step (c): register the new subscription with the new host.
    const subscription = serializePushSubscription(browserSub)
    const reply = await transport.pushSubscribe({
      subscription,
      origin: resolved.origin,
      hideContent
    })

    // Step (d): only after (a), (b), and (c) all succeed, mark old record superseded.
    if (pendingMove) {
      const superseded = markEndpointOwnersSuperseded(
        resolved.storage,
        hostId,
        currentHostName,
        pendingMove.oldEndpoint
      )
      clearPushMoveInProgress(resolved.storage)
      void logFrontendError({
        level: 'info',
        source: 'push',
        message: `Moved Web Push subscription to host ${hostId}; superseded ${superseded.length} prior host record(s)`
      })
    }
    clearPushBothOffNotice(resolved.storage)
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
    if (pendingMove && moveRevokedOldEndpoint) {
      const recovery = await recoverPushMove({
        move: pendingMove,
        pushManager: activePushManager,
        storage: resolved.storage,
        origin: resolved.origin,
        currentHostId: activeHostId,
        currentTransport: activeTransport,
        registerSubscriptionForHost: resolved.registerSubscriptionForHost
      })
      if (recovery.kind === 'restored-old') {
        return {
          state: 'error',
          hideContent,
          subscriptionId: null,
          errorCode: code,
          retryMove: true,
          activeOtherHost: {
            hostId: pendingMove.oldHostId,
            hostName: pendingMove.oldHostName
          },
          message: moveFailedRestoredMessage(pendingMove.oldHostName)
        }
      }
      return {
        state: 'error',
        hideContent,
        subscriptionId: null,
        errorCode: code,
        bothOff: true,
        message: PUSH_BOTH_OFF_MESSAGE
      }
    }
    if (pendingMove) {
      clearPushMoveInProgress(resolved.storage)
    }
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
    const registration = await getExistingPushRegistration(resolved.serviceWorker)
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
    const registration = await getExistingPushRegistration(resolved.serviceWorker)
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
