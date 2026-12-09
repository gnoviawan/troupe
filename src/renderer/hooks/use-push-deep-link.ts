import { useEffect, useRef } from 'react'
import { type AcpConnectionState, getAcpTransport } from '@/lib/acp-transport'
import { recordPushNotificationEventId } from '@/lib/chat-notify'
import {
  createBrowserPushDeepLinkDeps,
  HOST_AUTH_OFFLINE_FALLBACK_MS,
  handleOfflineCachedDeepLinkFallback,
  handlePushDeepLink,
  type PushDeepLinkTarget,
  parsePushDeepLinkFromSearch,
  parsePushDeepLinkMessage,
  rememberLastHostId,
  stripPushDeepLinkParamsFromUrl
} from '@/lib/push-deep-link'
import { isTauriContext } from '@/lib/tauri-runtime'
import { useAcpStore } from '@/stores/acp-store'
import { useConnectionStatusStore } from '@/stores/connection-status-store'

function isHostUnreachableState(state: AcpConnectionState | undefined): boolean {
  return state === 'reconnecting' || state === 'disconnected' || state === 'host-offline'
}

interface PendingDeepLink {
  target: PushDeepLinkTarget
  fromInitialUrl: boolean
  offlineFallbackApplied: boolean
}

export interface UsePushDeepLinkOptions {
  /** Override the bounded wait before falling back to a cached offline chat. */
  authFallbackTimeoutMs?: number
}

/**
 * Handle Web Push deep links (`?host=<hostId>&chat=<chatId>`) on initial page
 * load and on service-worker `troupe:push-navigate` postMessage events.
 * Also persists the authenticated host id on every successful handshake so
 * cold-restart offline deep links know which host owns cached data.
 * Web-only: Tauri desktop uses native local notifications.
 */
export function usePushDeepLink(options?: UsePushDeepLinkOptions): void {
  const pendingTargetRef = useRef<PendingDeepLink | null>(null)
  const fallbackTimeoutMs = options?.authFallbackTimeoutMs ?? HOST_AUTH_OFFLINE_FALLBACK_MS

  useEffect(() => {
    if (isTauriContext()) return
    let cancelled = false
    let fallbackTimer: ReturnType<typeof setTimeout> | null = null
    let unsubscribeConnection: (() => void) | null = null
    let dispatchSeq = 0

    const transport = getAcpTransport()
    const deps = createBrowserPushDeepLinkDeps((chatId) =>
      Boolean(useAcpStore.getState().sessions[chatId])
    )

    const clearOfflineFallbackWatchers = (): void => {
      if (fallbackTimer !== null) {
        clearTimeout(fallbackTimer)
        fallbackTimer = null
      }
      if (unsubscribeConnection) {
        unsubscribeConnection()
        unsubscribeConnection = null
      }
    }

    const tryOfflineFallback = async (): Promise<void> => {
      const pending = pendingTargetRef.current
      if (
        cancelled ||
        !pending ||
        pending.offlineFallbackApplied ||
        deps.getAuthenticatedHostId()
      ) {
        return
      }
      clearOfflineFallbackWatchers()
      const outcome = await handleOfflineCachedDeepLinkFallback(pending.target, deps)
      if (!cancelled && pendingTargetRef.current === pending && outcome === 'opened-cached') {
        pending.offlineFallbackApplied = true
      }
    }

    const armOfflineFallback = (): void => {
      clearOfflineFallbackWatchers()
      const currentState =
        transport.getConnectionState?.() ?? useConnectionStatusStore.getState().controlChannel
      if (isHostUnreachableState(currentState)) {
        void tryOfflineFallback()
        return
      }
      unsubscribeConnection = useConnectionStatusStore.subscribe((state) => {
        if (isHostUnreachableState(state.controlChannel)) {
          void tryOfflineFallback()
        }
      })
      fallbackTimer = setTimeout(() => {
        fallbackTimer = null
        void tryOfflineFallback()
      }, fallbackTimeoutMs)
    }

    const dispatch = async (target: PushDeepLinkTarget, fromInitialUrl = false): Promise<void> => {
      const seq = ++dispatchSeq
      const outcome = await handlePushDeepLink(target, deps)
      if (cancelled || seq !== dispatchSeq) return
      if (outcome === 'pending-host') {
        pendingTargetRef.current = {
          target,
          fromInitialUrl,
          offlineFallbackApplied: false
        }
        // Re-check in case authentication completed while awaiting saved hosts.
        const liveHostId = deps.getAuthenticatedHostId()
        if (liveHostId) {
          handleAuthenticatedHost(liveHostId)
          return
        }
        armOfflineFallback()
      } else {
        if (fromInitialUrl && outcome !== 'switched-host') stripPushDeepLinkParamsFromUrl()
        const liveHostId = deps.getAuthenticatedHostId()
        if (liveHostId) rememberLastHostId(liveHostId)
        pendingTargetRef.current = null
        clearOfflineFallbackWatchers()
      }
    }

    const handleAuthenticatedHost = (hostId: string | null): void => {
      if (!hostId || cancelled) return
      rememberLastHostId(hostId)
      const queued = pendingTargetRef.current
      if (!queued) return
      pendingTargetRef.current = null
      clearOfflineFallbackWatchers()
      // If we already opened the cached chat for this exact host while it was
      // unreachable, only finish cleaning up the consumed URL query params.
      if (queued.offlineFallbackApplied && queued.target.hostId === hostId) {
        if (queued.fromInitialUrl) stripPushDeepLinkParamsFromUrl()
        return
      }
      void dispatch(queued.target, queued.fromInitialUrl)
    }

    const initialLiveHostId = deps.getAuthenticatedHostId()
    if (initialLiveHostId) {
      rememberLastHostId(initialLiveHostId)
    }
    const unsubscribeHost = transport.onAuthenticatedHostChange?.(handleAuthenticatedHost) ?? null

    const initialTarget = parsePushDeepLinkFromSearch(window.location.search)
    if (initialTarget) {
      void dispatch(initialTarget, true)
    }

    const sw = typeof navigator !== 'undefined' ? navigator.serviceWorker : undefined
    const handleSwMessage = (event: MessageEvent): void => {
      const data = event.data as { type?: unknown; eventId?: unknown } | null
      if (data?.type === 'troupe:push-received' && typeof data.eventId === 'string') {
        recordPushNotificationEventId(data.eventId)
        return
      }
      const target = parsePushDeepLinkMessage(event.data)
      if (target) {
        const replyPort = event.ports?.[0]
        if (replyPort && typeof replyPort.postMessage === 'function') {
          try {
            replyPort.postMessage({ type: 'troupe:push-navigate-ack' })
          } catch {
            // Port already closed; navigation still proceeds locally.
          }
        }
        void dispatch(target)
      }
    }
    sw?.addEventListener?.('message', handleSwMessage)

    return () => {
      cancelled = true
      pendingTargetRef.current = null
      clearOfflineFallbackWatchers()
      unsubscribeHost?.()
      sw?.removeEventListener?.('message', handleSwMessage)
    }
  }, [fallbackTimeoutMs])
}
