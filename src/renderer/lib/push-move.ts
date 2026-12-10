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
  type PushMoveInProgress,
  type PushStorage,
  readPushMoveInProgress,
  writePushBothOffNotice,
  writeStoredSubscription
} from './push-storage'
import {
  getExistingPushRegistration,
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

export interface RecoverPushMoveTransport {
  pushSubscribe(payload: PushSubscribePayload): Promise<PushSubscribeReply>
}

export type PushMoveRecoveryResult =
  | { kind: 'intact-old' }
  | { kind: 'restored-old'; subscriptionId: string; endpoint: string }
  | { kind: 'both-off' }

function sendPushSubscribeOverSocket(
  ws: WebSocket,
  payload: PushSubscribePayload
): Promise<PushSubscribeReply> {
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
      fail(new Error('Timed out re-registering push subscription on previous host'))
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
        const reply = frame.payload as Partial<PushSubscribeReply> | undefined
        if (typeof reply?.id === 'string' && reply.id.length > 0) {
          settled = true
          cleanup()
          resolve({ id: reply.id })
        } else {
          fail(new Error('Previous host returned an invalid push.subscribe reply'))
        }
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
      ws.send(JSON.stringify({ id: reqId, type: 'push.subscribe', payload }))
    } catch (error) {
      fail(error instanceof Error ? error : new Error(String(error)))
    }
  })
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
  try {
    return await sendPushSubscribeOverSocket(winner.connection, payload)
  } finally {
    try {
      winner.connection.close()
    } catch {
      // Already closed.
    }
  }
}

/**
 * Recover from a failed or reload-interrupted cross-host push move:
 * 1. If the old browser endpoint is still active, clear the marker and leave the old host on.
 * 2. Otherwise try to restore the old host by cleaning up any orphaned new-key
 *    browser subscription, re-subscribing with the old VAPID key, and
 *    re-registering with the old host.
 * 3. If restore also fails, clean up any browser subscription, clear both host
 *    records, and persist the both-off notice so neither host ever claims On for
 *    a dead endpoint.
 */
export async function recoverPushMove(input: {
  move: PushMoveInProgress
  pushManager: PushServiceWorkerRegistration['pushManager']
  storage: PushStorage | null
  origin: string
  currentHostId: string | null
  currentTransport: RecoverPushMoveTransport | null
  registerSubscriptionForHost?: RegisterHostPushSubscription
}): Promise<PushMoveRecoveryResult> {
  const { move, pushManager, storage, origin, currentHostId, currentTransport } = input
  const registerForHost: RegisterHostPushSubscription =
    input.registerSubscriptionForHost ??
    ((hostId, payload) =>
      defaultRegisterSubscriptionForHost(hostId, payload, currentHostId, currentTransport))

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

  // Try to restore the previous host if we have its host id and VAPID key.
  if (pushManager && !move.oldWasUnattributedLegacy && move.oldHostId && move.oldPublicKey) {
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
      const restoredReply = await registerForHost(move.oldHostId, {
        subscription: restoredPayload,
        origin,
        hideContent: move.oldHideContent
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
  Promise<{ move: PushMoveInProgress; result: PushMoveRecoveryResult }>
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
}): Promise<{ move: PushMoveInProgress; result: PushMoveRecoveryResult } | null> {
  const { storage } = input
  if (!storage) return null
  const pending = readPushMoveInProgress(storage)
  if (!pending) return null

  const existing = inFlightMoveRecoveries.get(storage)
  if (existing) return existing

  const task = (async () => {
    const registration = await getExistingPushRegistration(input.serviceWorker)
    const { currentHostId, currentTransport } = input.getCurrentHostAndTransport()
    const result = await recoverPushMove({
      move: pending,
      pushManager: registration?.pushManager,
      storage,
      origin: input.origin,
      currentHostId,
      currentTransport,
      registerSubscriptionForHost: input.registerSubscriptionForHost
    })
    return { move: pending, result }
  })().finally(() => {
    inFlightMoveRecoveries.delete(storage)
  })
  inFlightMoveRecoveries.set(storage, task)
  return task
}
