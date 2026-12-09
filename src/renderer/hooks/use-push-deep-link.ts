import { useEffect, useRef } from 'react'
import { getAcpTransport } from '@/lib/acp-transport'
import { recordPushNotificationEventId } from '@/lib/chat-notify'
import {
  createBrowserPushDeepLinkDeps,
  handlePushDeepLink,
  type PushDeepLinkTarget,
  parsePushDeepLinkFromSearch,
  parsePushDeepLinkMessage,
  rememberLastHostId,
  stripPushDeepLinkParamsFromUrl
} from '@/lib/push-deep-link'
import { isTauriContext } from '@/lib/tauri-runtime'
import { useAcpStore } from '@/stores/acp-store'

/**
 * Handle Web Push deep links (`?host=<hostId>&chat=<chatId>`) on initial page
 * load and on service-worker `troupe:push-navigate` postMessage events.
 * Web-only: Tauri desktop uses native local notifications.
 */
export function usePushDeepLink(): void {
  const pendingTargetRef = useRef<{ target: PushDeepLinkTarget; fromInitialUrl: boolean } | null>(
    null
  )

  useEffect(() => {
    if (isTauriContext()) return
    let cancelled = false
    let unsubscribeHost: (() => void) | null = null
    let dispatchSeq = 0

    const deps = createBrowserPushDeepLinkDeps((chatId) =>
      Boolean(useAcpStore.getState().sessions[chatId])
    )

    const clearHostListener = (): void => {
      if (unsubscribeHost) {
        unsubscribeHost()
        unsubscribeHost = null
      }
    }

    const flushPending = (hostId: string): void => {
      rememberLastHostId(hostId)
      const queued = pendingTargetRef.current
      if (!queued) return
      pendingTargetRef.current = null
      clearHostListener()
      void dispatch(queued.target, queued.fromInitialUrl)
    }

    const dispatch = async (target: PushDeepLinkTarget, fromInitialUrl = false): Promise<void> => {
      const seq = ++dispatchSeq
      const outcome = await handlePushDeepLink(target, deps)
      if (cancelled || seq !== dispatchSeq) return
      if (outcome === 'pending-host') {
        pendingTargetRef.current = { target, fromInitialUrl }
        if (!unsubscribeHost) {
          const transport = getAcpTransport()
          if (transport.onAuthenticatedHostChange) {
            unsubscribeHost = transport.onAuthenticatedHostChange((hostId) => {
              if (!hostId) return
              flushPending(hostId)
            })
          }
        }
        // Re-check in case authentication completed while awaiting saved hosts.
        const liveHostId = deps.getAuthenticatedHostId()
        if (liveHostId && pendingTargetRef.current) {
          flushPending(liveHostId)
        }
      } else {
        if (fromInitialUrl && outcome !== 'switched-host') stripPushDeepLinkParamsFromUrl()
        const liveHostId = deps.getAuthenticatedHostId()
        if (liveHostId) rememberLastHostId(liveHostId)
        pendingTargetRef.current = null
        clearHostListener()
      }
    }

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
      clearHostListener()
      sw?.removeEventListener?.('message', handleSwMessage)
    }
  }, [])
}
