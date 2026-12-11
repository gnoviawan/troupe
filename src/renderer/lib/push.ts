import { AcpTransportError } from './acp-transport'
import { logFrontendError } from './log-api'
import {
  defaultTransport,
  extractErrorCode,
  resolveCurrentHostId,
  resolveEnv,
  resolveHostDisplayName,
  resolveOtherActiveHostRef
} from './push-internal'
import { recoverPushMove } from './push-move'
import { readPushHideContent, writePushHideContent } from './push-prefs'
import { getPushStatusUnlocked, recoverInterruptedPushMoveUnlocked } from './push-status'
import {
  clearPushBothOffNotice,
  clearPushMoveInProgress,
  clearStoredSubscriptionForHost,
  findOtherActiveEndpointOwners,
  hasOtherEndpointOwner,
  markEndpointOwnersSuperseded,
  PUSH_BOTH_OFF_STORAGE_KEY,
  PUSH_HIDE_CONTENT_STORAGE_KEY,
  PUSH_MOVE_STORAGE_KEY,
  PUSH_SUBSCRIPTION_STORAGE_KEY,
  PUSH_SUBSCRIPTIONS_STORAGE_KEY,
  type PushMoveInProgress,
  PushStorageWriteError,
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
  moveNotPreparedMessage,
  movePushConfirmMessage,
  NOT_APPROVED_PUSH_MESSAGE,
  normalizeBase64UrlNoPad,
  otherHostPushMessage,
  PUSH_BOTH_OFF_MESSAGE,
  PUSH_STORAGE_SAVE_FAILED_MESSAGE,
  type PushBrowserSubscription,
  type PushServiceWorkerRegistration,
  type PushState,
  type PushSupportResult,
  pushErrorMessage,
  pushStateMessage,
  serializePushSubscription,
  supersededPushMessage,
  UNSUPPORTED_BROWSER_PUSH_MESSAGE,
  urlBase64ToUint8Array
} from './push-support'
import type { PushClientTransport, PushEnvironment, PushStatus } from './push-types'
import { unwindUnsavedSubscription } from './push-unwind'

export { readPushHideContent, writePushHideContent } from './push-prefs'
export type {
  PushClientTransport,
  PushEnvironment,
  PushHostRef,
  PushStatus
} from './push-types'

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

/** Error code reported when a required push record could not be persisted. */
export const PUSH_PERSIST_FAILED_CODE = 'PUSH_PERSIST_FAILED'

/** Origin-scoped Web Lock name serializing every push mutation across tabs. */
export const PUSH_MUTATION_LOCK_NAME = 'troupe-push-mutation'

let pushMutationTail: Promise<unknown> = Promise.resolve()

function withLocalPushMutationLock<T>(task: () => Promise<T>): Promise<T> {
  const run = pushMutationTail.then(task, task)
  pushMutationTail = run.then(
    () => undefined,
    () => undefined
  )
  return run
}

/**
 * Serialize every push mutation per origin. The browser subscription, the
 * service-worker registration, the local records and the move marker are all
 * origin-wide, so the lease must be too: two tabs that boot with the same move
 * marker must not both run recovery (the second would unsubscribe the endpoint
 * the first just restored).
 *
 * Uses the Web Locks API when available and falls back to an in-module promise
 * chain only when `navigator.locks` is undefined.
 */
function withPushMutationLock<T>(task: () => Promise<T>): Promise<T> {
  let locks: LockManager | undefined
  try {
    locks = typeof navigator !== 'undefined' ? navigator.locks : undefined
  } catch {
    locks = undefined
  }
  if (!locks || typeof locks.request !== 'function') {
    return withLocalPushMutationLock(task)
  }
  try {
    let started = false
    const leased = locks
      .request(PUSH_MUTATION_LOCK_NAME, { mode: 'exclusive' }, () => {
        started = true
        return task()
      })
      .catch((error: unknown) => {
        // Only a failed acquisition may fall back: once the task started, its
        // own failure belongs to the caller.
        if (started) throw error
        void logFrontendError({
          level: 'warn',
          source: 'push',
          message: `Web Locks unavailable for push mutations: ${
            error instanceof Error ? error.message : String(error)
          }`
        })
        return withLocalPushMutationLock(task)
      }) as Promise<T>
    return leased
  } catch {
    // Lock acquisition threw synchronously: the task has not started, so the
    // same-page queue is a safe fallback.
    return withLocalPushMutationLock(task)
  }
}

/** Resume recovery if a previous page session reloaded mid-move. */
export function recoverInterruptedPushMove(
  env?: PushEnvironment
): ReturnType<typeof recoverInterruptedPushMoveUnlocked> {
  // The marker is re-read inside the lock (push-status/recoverPushMove), so a
  // tab that queued behind another tab's finished recovery returns immediately.
  return withPushMutationLock(() => recoverInterruptedPushMoveUnlocked(env))
}

/** Read current push state without prompting for permission or hitting the network. */
export function getPushStatus(env?: PushEnvironment): Promise<PushStatus> {
  return withPushMutationLock(() => getPushStatusUnlocked(env))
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
export function subscribeToPush(options?: {
  hideContent?: boolean
  replaceOtherHost?: boolean
  env?: PushEnvironment
}): Promise<PushStatus> {
  return withPushMutationLock(() => subscribeToPushUnlocked(options))
}

async function subscribeToPushUnlocked(options?: {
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
  let registeredSubscription: {
    id: string
    endpoint: string
    hostId: string
    browserSub: PushBrowserSubscription
  } | null = null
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
            ...(primaryOwner ? {} : { oldWasUnattributedLegacy: true }),
            phase: 'moving'
          }
          // Persist move marker BEFORE step (a) so reload mid-move resumes recovery.
          // If the marker is not durable, abort while the old host is still on.
          try {
            writePushMoveInProgress(resolved.storage, pendingMove)
          } catch (markerError: unknown) {
            void logFrontendError({
              level: 'warn',
              source: 'push',
              message: `Web Push move aborted before revoking the old endpoint: could not persist the in-progress marker (${extractErrorCode(markerError) ?? 'unknown'})`
            })
            return {
              state: 'error',
              hideContent,
              subscriptionId: null,
              errorCode: PUSH_PERSIST_FAILED_CODE,
              activeOtherHost: otherHostRef,
              message: moveNotPreparedMessage(otherHostRef.hostName)
            }
          }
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
    registeredSubscription = {
      id: reply.id,
      endpoint: subscription.endpoint,
      hostId,
      browserSub
    }

    // Record the new-host registration id in the durable marker BEFORE any
    // later step, so a reload (or a failed local write) can revoke the row it
    // never managed to record locally.
    if (pendingMove) {
      pendingMove = {
        ...pendingMove,
        phase: 'moving',
        newSubscriptionId: reply.id,
        newEndpoint: subscription.endpoint,
        newPublicKey
      }
      writePushMoveInProgress(resolved.storage, pendingMove)
    }

    // Step (d): persist this host's record. Status checks and unsubscribe trust
    // only this record, so it must be durable before any old record is retired.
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

    // Step (e): only after (a)-(d) all succeed, mark old record superseded.
    if (pendingMove) {
      const superseded = markEndpointOwnersSuperseded(
        resolved.storage,
        hostId,
        currentHostName,
        pendingMove.oldEndpoint
      )
      if (superseded.writeFailed) {
        // The move completed on the host but the supersede bookkeeping did
        // not persist: keep the marker so the next boot's recovery retries
        // it instead of leaving the old record active forever.
        void logFrontendError({
          level: 'warn',
          source: 'push',
          message: `Moved Web Push subscription to host ${hostId} but could not persist the superseded records; keeping the in-progress marker for next-boot recovery`
        })
      } else {
        clearPushMoveInProgress(resolved.storage)
      }
      void logFrontendError({
        level: 'info',
        source: 'push',
        message: `Moved Web Push subscription to host ${hostId}; superseded ${superseded.supersededHostIds.length} prior host record(s)`
      })
    }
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
      // Step (c) may have registered with the new host before a later step
      // failed (including the local record write): revoke that row before the
      // rollback restores the old host, or repeated moves hit PUSH_LIMIT.
      let revokedNewRegistrationId: string | undefined
      if (registeredSubscription && activeTransport) {
        try {
          await activeTransport.pushUnsubscribe({ id: registeredSubscription.id })
          revokedNewRegistrationId = registeredSubscription.id
        } catch {
          // Best effort: the marker still carries the id so reload recovery retries.
        }
      }
      const recovery = await recoverPushMove({
        move: pendingMove,
        pushManager: activePushManager,
        storage: resolved.storage,
        origin: resolved.origin,
        currentHostId: activeHostId,
        currentTransport: activeTransport,
        registerSubscriptionForHost: resolved.registerSubscriptionForHost,
        unregisterSubscriptionForHost: resolved.unregisterSubscriptionForHost,
        ...(revokedNewRegistrationId ? { revokedNewRegistrationId } : {})
      })
      if (recovery.kind === 'restored-old' || recovery.kind === 'restored-pending') {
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
    if (error instanceof PushStorageWriteError && registeredSubscription && activeTransport) {
      // The host and browser registrations succeeded but no local record is
      // durable: unwind both so push cannot stay live while the UI says off.
      await unwindUnsavedSubscription({
        transport: activeTransport,
        storage: resolved.storage,
        hostId: registeredSubscription.hostId,
        registeredId: registeredSubscription.id,
        endpoint: registeredSubscription.endpoint,
        browserSub: registeredSubscription.browserSub
      })
      void logFrontendError({
        level: 'warn',
        source: 'push',
        message: `Web Push subscription rolled back for host ${activeHostId ?? 'unknown'}: local record could not be persisted`
      })
      return {
        state: 'error',
        hideContent,
        subscriptionId: null,
        errorCode: PUSH_PERSIST_FAILED_CODE,
        message: PUSH_STORAGE_SAVE_FAILED_MESSAGE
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
export function unsubscribeFromPush(options?: { env?: PushEnvironment }): Promise<PushStatus> {
  return withPushMutationLock(() => unsubscribeFromPushUnlocked(options))
}

async function unsubscribeFromPushUnlocked(options?: {
  env?: PushEnvironment
}): Promise<PushStatus> {
  const env = options?.env
  const resolved = resolveEnv(env)
  const hideContent = readPushHideContent(env)
  const hostId = resolveCurrentHostId(resolved, resolved.transport)
  const stored = readStoredSubscriptionForHost(resolved.storage, hostId)

  // A superseded record points at an endpoint another host now owns: leave it alone.
  if (!hostId || stored?.supersededByHostId) {
    return {
      state: 'off',
      hideContent,
      subscriptionId: null
    }
  }

  try {
    const transport = resolved.transport ?? defaultTransport()
    // Without a stored record, a live browser subscription that still matches
    // this host's VAPID key must be revoked too, or push keeps arriving for an
    // origin the UI reports as off.
    const target = stored
      ? { id: stored.id, endpoint: stored.endpoint }
      : await findLiveSubscriptionForHost(resolved, hostId, transport, hideContent)
    if (!target) {
      return {
        state: 'off',
        hideContent,
        subscriptionId: null
      }
    }
    try {
      await transport.pushUnsubscribe({ id: target.id })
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
      browserSub.endpoint === target.endpoint &&
      !hasOtherEndpointOwner(resolved.storage, hostId, browserSub.endpoint)
    ) {
      await browserSub.unsubscribe()
    }
    // An explicit disable on either side of an unfinished move must not let
    // its marker later restore the old host: tombstone the recovery intent.
    // The supersede bookkeeping still runs on the next recovery.
    const pendingMove = readPushMoveInProgress(resolved.storage)
    if (pendingMove && (pendingMove.newHostId === hostId || pendingMove.oldHostId === hostId)) {
      try {
        writePushMoveInProgress(resolved.storage, { ...pendingMove, recoveryDisabled: true })
      } catch {
        // Best effort: the same storage failure is why the marker lingered.
      }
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
      subscriptionId: stored?.id ?? null,
      errorCode: code,
      message: pushErrorMessage(code, error instanceof Error ? error.message : undefined)
    }
  }
}

/**
 * Find a live browser subscription owned by this host when no local record
 * exists (for example the record write failed). The key must match this host's
 * VAPID public key; a non-matching endpoint belongs to another host.
 *
 * `push.subscribe` is an idempotent upsert per (device, endpoint), so it returns
 * the host's existing subscription id without creating a duplicate.
 */
async function findLiveSubscriptionForHost(
  resolved: ReturnType<typeof resolveEnv>,
  currentHostId: string,
  transport: PushClientTransport,
  hideContent: boolean
): Promise<{ id: string; endpoint: string } | null> {
  const registration = await getExistingPushRegistration(resolved.serviceWorker)
  const browserSub = await registration?.pushManager?.getSubscription()
  if (!browserSub) return null
  // A record held by another host owns this endpoint (hosts can share one VAPID
  // key); this host has nothing of its own to revoke there.
  if (hasOtherEndpointOwner(resolved.storage, currentHostId, browserSub.endpoint)) return null
  const config = await transport.pushConfig()
  const matches = browserSubMatchesKey(
    browserSub,
    urlBase64ToUint8Array(config.publicKey),
    normalizeBase64UrlNoPad(config.publicKey),
    [],
    false
  )
  if (!matches) return null
  const subscription = serializePushSubscription(browserSub)
  const reply = await transport.pushSubscribe({
    subscription,
    origin: resolved.origin,
    hideContent
  })
  return { id: reply.id, endpoint: subscription.endpoint }
}

/** Persist the hideContent preference and sync it with the current host if subscribed. */
export function updatePushHideContent(
  hideContent: boolean,
  options?: { env?: PushEnvironment }
): Promise<PushStatus> {
  return withPushMutationLock(() => updatePushHideContentUnlocked(hideContent, options))
}

async function updatePushHideContentUnlocked(
  hideContent: boolean,
  options?: { env?: PushEnvironment }
): Promise<PushStatus> {
  const env = options?.env
  const resolved = resolveEnv(env)

  const current = await getPushStatusUnlocked(env)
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
