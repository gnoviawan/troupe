import type { PushSubscribePayload, PushSubscribeReply } from '@shared/types/generated/protocol'
import { AcpTransportError } from './acp-transport/types'
import { probeWebSocketRoute } from './acp-transport/ws-route-probe'
import { DeviceAuth } from './device-auth'
import type { DeviceChallenge } from './device-credential'
import { logFrontendError } from './log-api'
import {
  clearPushBothOffNotice,
  clearPushMoveInProgress,
  clearStoredSubscriptionForHost,
  clearUnattributedLegacyIfEndpoint,
  markEndpointOwnersSuperseded,
  type PushMoveInProgress,
  type PushStorage,
  readPushMoveInProgress,
  readStoredSubscriptionForHost,
  writePushBothOffNotice,
  writePushMoveInProgress,
  writeStoredSubscription
} from './push-storage'
import {
  bufferToBytes,
  equalBytes,
  getExistingPushRegistration,
  type PushBrowserSubscription,
  type PushServiceWorkerContainer,
  type PushServiceWorkerRegistration,
  serializePushSubscription,
  urlBase64ToUint8Array
} from './push-support'
import { raceRoutes } from './route-racer'
import { savedHostsStore } from './saved-hosts'
import { randomUUID } from './uuid'

const CROSS_HOST_PUSH_SUBSCRIBE_TIMEOUT_MS = 10_000

export type RegisterHostPushSubscription = (
  hostId: string,
  payload: PushSubscribePayload
) => Promise<PushSubscribeReply>

export type UnregisterHostPushSubscription = (
  hostId: string,
  subscriptionId: string
) => Promise<void>

export interface RecoverPushMoveTransport {
  pushSubscribe(payload: PushSubscribePayload): Promise<PushSubscribeReply>
  pushUnsubscribe?(payload: { id: string }): Promise<unknown>
}

export type PushMoveRecoveryResult =
  | { kind: 'intact-old' }
  | { kind: 'restored-old'; subscriptionId: string; endpoint: string }
  | {
      /** Restore row + browser subscription exist but the local record write is still pending. */
      kind: 'restored-pending'
      subscriptionId: string
      endpoint: string
    }
  | { kind: 'moved' }
  | { kind: 'both-off' }
  | { kind: 'disabled' }

/**
 * Send one request frame over a pinned socket and settle on the first reply with
 * a matching id. Shared by the cross-host push.subscribe (restore) and
 * push.unsubscribe (new-registration cleanup) one-shot paths.
 */
function requestOverOneShotSocket(
  ws: WebSocket,
  type: 'push.subscribe' | 'push.unsubscribe',
  payload: PushSubscribePayload | { id: string },
  failureMessage: string
): Promise<Record<string, unknown> | undefined> {
  return new Promise((resolve, reject) => {
    const reqId = randomUUID()
    let settled = false
    const cleanup = (): void => {
      clearTimeout(timer)
      ws.onmessage = null
      ws.onerror = null
      ws.onclose = null
    }
    const fail = (error: Error): void => {
      if (settled) return
      settled = true
      cleanup()
      reject(error)
    }
    const timer = setTimeout(() => {
      fail(new Error(failureMessage))
    }, CROSS_HOST_PUSH_SUBSCRIBE_TIMEOUT_MS)

    ws.onerror = () => fail(new Error('Socket error while restoring previous host push'))
    ws.onclose = () => fail(new Error('Socket closed while restoring previous host push'))
    ws.onmessage = (event) => {
      if (settled) return
      let frame: Record<string, unknown>
      try {
        frame = JSON.parse(String(event.data)) as Record<string, unknown>
      } catch {
        return
      }
      if (frame.id !== reqId) return
      if (frame.ok === true) {
        settled = true
        cleanup()
        resolve(frame.payload as Record<string, unknown> | undefined)
        return
      }
      const err = frame.err as { code?: unknown; message?: unknown } | undefined
      fail(
        new AcpTransportError(
          typeof err?.code === 'string' ? err.code : 'PUSH_RESTORE_FAILED',
          typeof err?.message === 'string'
            ? err.message
            : 'Previous host refused push re-registration'
        )
      )
    }

    try {
      ws.send(JSON.stringify({ id: reqId, type, payload }))
    } catch (error) {
      fail(error instanceof Error ? error : new Error(String(error)))
    }
  })
}

function sendPushSubscribeOverSocket(
  ws: WebSocket,
  payload: PushSubscribePayload
): Promise<PushSubscribeReply> {
  return requestOverOneShotSocket(
    ws,
    'push.subscribe',
    payload,
    'Timed out re-registering push subscription on previous host'
  ).then((reply) => {
    if (typeof reply?.id === 'string' && reply.id.length > 0) {
      return { id: reply.id }
    }
    throw new Error('Previous host returned an invalid push.subscribe reply')
  })
}

/** Open a device-authenticated one-shot socket to a saved host. */
async function openPinnedHostSocket(hostId: string): Promise<WebSocket> {
  const savedHost = await savedHostsStore().getHost(hostId)
  if (!savedHost || savedHost.routes.length === 0) {
    throw new Error('Saved host routes unavailable for push restore')
  }
  const deviceAuth = new DeviceAuth()
  const hasCredential = await deviceAuth.restore(hostId)
  if (!hasCredential) {
    throw new Error('Device credential unavailable for push restore')
  }
  const winner = await raceRoutes<WebSocket>({
    hostId: savedHost.id,
    hostPublicSpki: savedHost.publicSpki,
    routes: savedHost.routes,
    pageProtocol: typeof window !== 'undefined' ? window.location.protocol : undefined,
    probe: (route, signal, identity) =>
      probeWebSocketRoute(route, signal, {
        authenticatePayload: ({ challenge }) =>
          deviceAuth.payload(challenge as DeviceChallenge, null, true),
        expectedHostId: identity.id,
        expectedPublicSpki: identity.publicSpki
      }),
    close: (ws) => {
      try {
        ws.close()
      } catch {
        // Already closed.
      }
    }
  })
  return winner.connection
}

/**
 * Re-register a restored browser push subscription with `hostId`. Uses the
 * active transport when already authenticated to `hostId`, or opens a pinned
 * one-shot authenticated socket over `hostId`'s saved routes.
 */
export async function defaultRegisterSubscriptionForHost(
  hostId: string,
  payload: PushSubscribePayload,
  currentHostId: string | null,
  currentTransport: RecoverPushMoveTransport | null
): Promise<PushSubscribeReply> {
  if (currentHostId === hostId && currentTransport) {
    return currentTransport.pushSubscribe(payload)
  }
  const connection = await openPinnedHostSocket(hostId)
  try {
    return await sendPushSubscribeOverSocket(connection, payload)
  } finally {
    try {
      connection.close()
    } catch {
      // Already closed.
    }
  }
}

/**
 * Revoke a host registration created by a move that then failed locally. Uses
 * the active transport when it belongs to `hostId`, otherwise a pinned one-shot
 * socket, so a reload on the previous host can still clean up.
 */
export async function defaultUnregisterSubscriptionForHost(
  hostId: string,
  subscriptionId: string,
  currentHostId: string | null,
  currentTransport: RecoverPushMoveTransport | null
): Promise<void> {
  if (currentHostId === hostId && currentTransport?.pushUnsubscribe) {
    await currentTransport.pushUnsubscribe({ id: subscriptionId })
    return
  }
  const connection = await openPinnedHostSocket(hostId)
  try {
    await requestOverOneShotSocket(
      connection,
      'push.unsubscribe',
      { id: subscriptionId },
      'Timed out revoking push subscription on previous host'
    )
  } finally {
    try {
      connection.close()
    } catch {
      // Already closed.
    }
  }
}

/** `true`/`false` when the live subscription exposes its key, `null` when hidden. */
function liveSubscriptionKeyMatches(
  sub: PushBrowserSubscription,
  publicKeyBase64: string | undefined
): boolean | null {
  if (!publicKeyBase64) return null
  if (!sub.options?.applicationServerKey) return null
  return equalBytes(
    bufferToBytes(sub.options.applicationServerKey),
    urlBase64ToUint8Array(publicKeyBase64)
  )
}

/** Best-effort marker phase update: the marker already exists, so a failure is not fatal. */
function persistRecoveryPhase(storage: PushStorage | null, move: PushMoveInProgress): void {
  try {
    // A `restored-revoked` tombstone names a row the old host already dropped:
    // keep the phase — rewriting it to `restoring` would let a later boot
    // adopt that dead row as a live restore.
    writePushMoveInProgress(storage, {
      ...move,
      phase: move.phase === 'restored-revoked' ? 'restored-revoked' : 'restoring'
    })
  } catch (error: unknown) {
    void logFrontendError({
      level: 'warn',
      source: 'push',
      message: `Push move recovery could not persist its phase: ${
        error instanceof Error ? error.message : String(error)
      }`
    })
  }
}

/** Revoke the new host's row registered by step (c) before rolling the move back. */
async function revokeNewHostRegistration(
  unregisterForHost: UnregisterHostPushSubscription,
  move: PushMoveInProgress,
  alreadyRevokedId: string | undefined
): Promise<void> {
  const id = move.newSubscriptionId
  if (!id || id === alreadyRevokedId) return
  try {
    await unregisterForHost(move.newHostId, id)
  } catch (error: unknown) {
    void logFrontendError({
      level: 'warn',
      source: 'push',
      message: `Push move recovery could not revoke the new host registration: ${
        error instanceof Error ? error.message : String(error)
      }`
    })
  }
}

/**
 * Recover from a failed or reload-interrupted cross-host push move. Recovery is
 * idempotent by OBSERVED state rather than by endpoint equality:
 * 1. If the old browser endpoint is still active, clear the marker and leave the old host on.
 * 2. If the live subscription is already registered to the old host (restore
 *    finished before the marker was cleared), clear the marker and stop.
 * 3. If the live subscription is already registered to the new host (move
 *    finished before the marker was cleared), mark the old host superseded and stop.
 * 4. Otherwise revoke any new-host registration, clean up the orphaned
 *    new-key browser subscription, re-subscribe with the old VAPID key, and
 *    re-register with the old host.
 * 5. If restore also fails, clean up every browser subscription and host
 *    record, and persist the both-off notice so neither host claims On for a
 *    dead endpoint.
 */
export async function recoverPushMove(input: {
  move: PushMoveInProgress
  pushManager: PushServiceWorkerRegistration['pushManager']
  storage: PushStorage | null
  origin: string
  currentHostId: string | null
  currentTransport: RecoverPushMoveTransport | null
  registerSubscriptionForHost?: RegisterHostPushSubscription
  unregisterSubscriptionForHost?: UnregisterHostPushSubscription
  /** New-host registration already revoked by the in-process rollback. */
  revokedNewRegistrationId?: string
}): Promise<PushMoveRecoveryResult> {
  const { move, pushManager, storage, origin, currentHostId, currentTransport } = input
  const registerForHost: RegisterHostPushSubscription =
    input.registerSubscriptionForHost ??
    ((hostId, payload) =>
      defaultRegisterSubscriptionForHost(hostId, payload, currentHostId, currentTransport))
  const unregisterForHost: UnregisterHostPushSubscription =
    input.unregisterSubscriptionForHost ??
    ((hostId, id) =>
      defaultUnregisterSubscriptionForHost(hostId, id, currentHostId, currentTransport))

  let existingSub = null as Awaited<
    ReturnType<NonNullable<PushServiceWorkerRegistration['pushManager']>['getSubscription']>
  >
  try {
    existingSub = (await pushManager?.getSubscription()) ?? null
  } catch {
    existingSub = null
  }

  // Reload occurred before step (a) revoked the old browser endpoint.
  if (existingSub && existingSub.endpoint === move.oldEndpoint) {
    clearPushMoveInProgress(storage)
    return { kind: 'intact-old' }
  }

  // A previous recovery (or the move itself) already finished; only the marker
  // removal was interrupted. Recognize it from what the browser and the local
  // records actually show, never by comparing against `move.oldEndpoint`.
  if (existingSub) {
    const storedOld = readStoredSubscriptionForHost(storage, move.oldHostId)
    const oldObserved = Boolean(
      storedOld &&
        !storedOld.supersededByHostId &&
        storedOld.endpoint === existingSub.endpoint &&
        liveSubscriptionKeyMatches(existingSub, move.oldPublicKey ?? storedOld.publicKey) !== false
    )
    const storedNew = readStoredSubscriptionForHost(storage, move.newHostId)
    const newObserved = Boolean(
      storedNew &&
        !storedNew.supersededByHostId &&
        storedNew.endpoint === existingSub.endpoint &&
        liveSubscriptionKeyMatches(existingSub, move.newPublicKey ?? storedNew.publicKey) !== false
    )
    // A marker in `restoring` names the old host as the intended end state, so
    // it wins if a shared-key endpoint could be attributed to both hosts.
    if (storedOld && oldObserved && (move.phase === 'restoring' || !newObserved)) {
      clearPushMoveInProgress(storage)
      void logFrontendError({
        level: 'info',
        source: 'push',
        message: `Push move recovery found host ${move.oldHostId} already restored; cleared the marker`
      })
      return {
        kind: 'restored-old',
        subscriptionId: storedOld.id,
        endpoint: storedOld.endpoint
      }
    }
    if (storedNew && newObserved) {
      const superseded = markEndpointOwnersSuperseded(
        storage,
        move.newHostId,
        move.newHostName,
        move.oldEndpoint
      )
      if (superseded.writeFailed) {
        // The supersede bookkeeping is not durable: keep the marker so the
        // next boot retries it instead of dropping it and leaving the old
        // host record forever active.
        void logFrontendError({
          level: 'warn',
          source: 'push',
          message: `Push move recovery could not persist the superseded records for host ${move.newHostId}; keeping the marker for the next boot`
        })
        return { kind: 'moved' }
      }
      clearPushMoveInProgress(storage)
      void logFrontendError({
        level: 'info',
        source: 'push',
        message: `Push move recovery found host ${move.newHostId} already moved; cleared the marker`
      })
      return { kind: 'moved' }
    }
    // The previous recovery's restore registered with the old host and its
    // endpoint is still live, but the page died before the local record
    // write: finish the record now rather than re-registering a second row.
    // Only a `restoring` marker is adopted — a `restored-revoked` tombstone
    // names a row the old host already dropped and must never be revived, and
    // a `recoveryDisabled` tombstone must only finish bookkeeping.
    if (
      !move.recoveryDisabled &&
      move.phase === 'restoring' &&
      move.restoredSubscriptionId &&
      move.restoredEndpoint &&
      existingSub.endpoint === move.restoredEndpoint &&
      liveSubscriptionKeyMatches(existingSub, move.oldPublicKey) !== false
    ) {
      try {
        writeStoredSubscription(storage, {
          hostId: move.oldHostId,
          id: move.restoredSubscriptionId,
          endpoint: move.restoredEndpoint,
          hideContent: move.oldHideContent,
          publicKey: move.oldPublicKey,
          hostName: move.oldHostName
        })
        clearPushMoveInProgress(storage)
        void logFrontendError({
          level: 'info',
          source: 'push',
          message: `Push move recovery recorded the restored ${move.oldHostId} registration the previous boot registered but never persisted`
        })
      } catch (error: unknown) {
        // The record write still is not durable: keep the marker (it names
        // the registration id) so the next boot retries, and report the
        // pending write honestly — the stale record must not read as a
        // finished restore.
        void logFrontendError({
          level: 'warn',
          source: 'push',
          message: `Push move recovery could not record the restored ${move.oldHostId} registration: ${
            error instanceof Error ? error.message : String(error)
          }`
        })
        return {
          kind: 'restored-pending',
          subscriptionId: move.restoredSubscriptionId,
          endpoint: move.restoredEndpoint
        }
      }
      return {
        kind: 'restored-old',
        subscriptionId: move.restoredSubscriptionId,
        endpoint: move.restoredEndpoint
      }
    }
  }

  // An explicit disable tombstoned this marker: finish only the bookkeeping
  // (supersede the old record, revoke any new-host row and a stale restored
  // row) — never restore the old host's registration.
  if (move.recoveryDisabled) {
    const superseded = markEndpointOwnersSuperseded(
      storage,
      move.newHostId,
      move.newHostName,
      move.oldEndpoint
    )
    await revokeNewHostRegistration(unregisterForHost, move, input.revokedNewRegistrationId)
    if (move.restoredSubscriptionId) {
      try {
        await unregisterForHost(move.oldHostId, move.restoredSubscriptionId)
      } catch (error: unknown) {
        void logFrontendError({
          level: 'warn',
          source: 'push',
          message: `Push move recovery could not revoke the disabled move's restored registration on host ${move.oldHostId}: ${
            error instanceof Error ? error.message : String(error)
          }`
        })
      }
    }
    if (!superseded.writeFailed) clearPushMoveInProgress(storage)
    return { kind: 'disabled' }
  }

  // Neither observed state matched: this recovery owns the rollback.
  persistRecoveryPhase(storage, move)
  await revokeNewHostRegistration(unregisterForHost, move, input.revokedNewRegistrationId)

  // A previous recovery registered the restore with the old host but died
  // before recording it, and the browser has since moved off that endpoint:
  // revoke the unrecorded row so the old host does not keep a dead one.
  if (move.restoredSubscriptionId) {
    try {
      await unregisterForHost(move.oldHostId, move.restoredSubscriptionId)
    } catch (error: unknown) {
      void logFrontendError({
        level: 'warn',
        source: 'push',
        message: `Push move recovery could not revoke the unrecorded restore registration on host ${move.oldHostId}: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
    }
  }

  // Try to restore the previous host if we have its host id and VAPID key.
  if (pushManager && !move.oldWasUnattributedLegacy && move.oldHostId && move.oldPublicKey) {
    let restoredReply: PushSubscribeReply | null = null
    let restoredEndpoint: string | null = null
    try {
      if (existingSub) {
        await existingSub.unsubscribe()
        existingSub = null
      }
      const restoredBrowserSub = await pushManager.subscribe({
        userVisibleOnly: true,
        applicationServerKey: urlBase64ToUint8Array(move.oldPublicKey)
      })
      const restoredPayload = serializePushSubscription(restoredBrowserSub)
      restoredEndpoint = restoredPayload.endpoint
      restoredReply = await registerForHost(move.oldHostId, {
        subscription: restoredPayload,
        origin,
        hideContent: move.oldHideContent
      })
      // Persist the restore registration id in the marker BEFORE the record
      // write: a crash between the two would otherwise leak a row on the old
      // host that nothing can attribute or revoke.
      writePushMoveInProgress(storage, {
        ...move,
        phase: 'restoring',
        restoredSubscriptionId: restoredReply.id,
        restoredEndpoint: restoredPayload.endpoint
      })
      clearStoredSubscriptionForHost(storage, move.newHostId)
      writeStoredSubscription(storage, {
        hostId: move.oldHostId,
        id: restoredReply.id,
        endpoint: restoredPayload.endpoint,
        hideContent: move.oldHideContent,
        publicKey: move.oldPublicKey,
        hostName: move.oldHostName
      })
      clearPushMoveInProgress(storage)
      clearPushBothOffNotice(storage)
      void logFrontendError({
        level: 'warn',
        source: 'push',
        message: `Push move to host ${move.newHostId} did not complete; restored previous host ${move.oldHostId}`
      })
      return {
        kind: 'restored-old',
        subscriptionId: restoredReply.id,
        endpoint: restoredPayload.endpoint
      }
    } catch (restoreError: unknown) {
      // The restore row was registered but never made durable locally —
      // revoke it now so it cannot leak on the old host.
      if (restoredReply) {
        // Tombstone the marker BEFORE revoking: a crash between the two must
        // not let the next boot adopt (phase `restoring`) a row the old host
        // already dropped.
        try {
          writePushMoveInProgress(storage, {
            ...move,
            phase: 'restored-revoked',
            restoredSubscriptionId: restoredReply.id,
            ...(restoredEndpoint ? { restoredEndpoint } : {})
          })
        } catch {
          // Storage may itself be the failure source; the revoke still runs.
        }
        try {
          await unregisterForHost(move.oldHostId, restoredReply.id)
        } catch (revokeError: unknown) {
          void logFrontendError({
            level: 'warn',
            source: 'push',
            message: `Push move rollback could not revoke the unrecorded restore row on host ${move.oldHostId}: ${
              revokeError instanceof Error ? revokeError.message : String(revokeError)
            }`
          })
        }
      }
      void logFrontendError({
        level: 'warn',
        source: 'push',
        message: `Push move rollback to host ${move.oldHostId} failed: ${
          restoreError instanceof Error ? restoreError.message : String(restoreError)
        }`
      })
    }
  }

  // Restore also failed (or old host key was unknown): leave no orphaned
  // browser endpoint and mark both hosts honestly off.
  try {
    const dangling = (await pushManager?.getSubscription()) ?? null
    if (dangling) await dangling.unsubscribe()
  } catch {
    // Best-effort cleanup of orphaned browser subscription.
  }
  if (move.oldHostId) clearStoredSubscriptionForHost(storage, move.oldHostId)
  clearStoredSubscriptionForHost(storage, move.newHostId)
  clearUnattributedLegacyIfEndpoint(storage, move.oldEndpoint)
  clearPushMoveInProgress(storage)
  writePushBothOffNotice(storage, [move.oldHostId, move.newHostId])
  return { kind: 'both-off' }
}

const inFlightMoveRecoveries = new WeakMap<
  PushStorage,
  Promise<{ move: PushMoveInProgress; result: PushMoveRecoveryResult } | null>
>()

/** Deduplicate concurrent reload-recovery checks against the same storage instance. */
export async function runDeduplicatedMoveRecovery(input: {
  storage: PushStorage | null
  serviceWorker: PushServiceWorkerContainer | null
  origin: string
  getCurrentHostAndTransport: () => {
    currentHostId: string | null
    currentTransport: RecoverPushMoveTransport | null
  }
  registerSubscriptionForHost?: RegisterHostPushSubscription
  unregisterSubscriptionForHost?: UnregisterHostPushSubscription
}): Promise<{ move: PushMoveInProgress; result: PushMoveRecoveryResult } | null> {
  const { storage } = input
  if (!storage) return null
  const pending = readPushMoveInProgress(storage)
  if (!pending) return null

  const existing = inFlightMoveRecoveries.get(storage)
  if (existing) return existing

  const task = (async () => {
    // Re-read inside the origin-wide push lock: another tab may have finished
    // this recovery (and cleared the marker) while we queued for it.
    const current = readPushMoveInProgress(storage)
    if (!current) return null
    const registration = await getExistingPushRegistration(input.serviceWorker)
    const { currentHostId, currentTransport } = input.getCurrentHostAndTransport()
    const result = await recoverPushMove({
      move: current,
      pushManager: registration?.pushManager,
      storage,
      origin: input.origin,
      currentHostId,
      currentTransport,
      registerSubscriptionForHost: input.registerSubscriptionForHost,
      unregisterSubscriptionForHost: input.unregisterSubscriptionForHost
    })
    return { move: current, result }
  })().finally(() => {
    inFlightMoveRecoveries.delete(storage)
  })
  inFlightMoveRecoveries.set(storage, task)
  return task
}
