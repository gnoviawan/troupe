import { logFrontendError } from './log-api'
import {
  extractErrorCode,
  resolveCurrentHostId,
  resolveEnv,
  resolveHostDisplayName,
  resolveOtherActiveHostRef,
  runInterruptedMoveRecovery
} from './push-internal'
import type { PushMoveRecoveryResult } from './push-move'
import { readPushHideContent } from './push-prefs'
import {
  hasPushBothOffNotice,
  readPushMoveInProgress,
  readStoredSubscriptionForHost
} from './push-storage'
import {
  detectPushSupport,
  getExistingPushRegistration,
  moveFailedRestoredMessage,
  otherHostPushMessage,
  PUSH_BOTH_OFF_MESSAGE,
  pushErrorMessage,
  pushStateMessage,
  supersededPushMessage
} from './push-support'
import type { PushEnvironment, PushHostRef, PushStatus } from './push-types'

/** Resume recovery if a previous page session reloaded mid-move. */
export async function recoverInterruptedPushMoveUnlocked(
  env?: PushEnvironment
): Promise<PushMoveRecoveryResult | null> {
  const resolved = resolveEnv(env)
  if (!resolved.storage || !readPushMoveInProgress(resolved.storage)) return null
  const recovered = await runInterruptedMoveRecovery(resolved, resolved.transport)
  return recovered?.result ?? null
}

/** Read current push state without prompting for permission or hitting the network. */
export async function getPushStatusUnlocked(env?: PushEnvironment): Promise<PushStatus> {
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
      if (
        (recovered.result.kind === 'restored-old' ||
          recovered.result.kind === 'restored-pending') &&
        hostId === recovered.move.newHostId
      ) {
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
    // A restored-pending recovery: the old host's registration and the live
    // browser subscription exist but the local record write never landed —
    // the stale record cannot prove on, the subscription itself can.
    if (
      recovered?.result.kind === 'restored-pending' &&
      hostId === recovered.move.oldHostId &&
      browserSub &&
      browserSub.endpoint === recovered.result.endpoint
    ) {
      return {
        state: 'on',
        hideContent,
        subscriptionId: recovered.result.subscriptionId
      }
    }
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

    const activeOtherHost: PushHostRef | null = browserSub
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
