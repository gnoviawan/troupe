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
  const pendingTargetRef = useRef<PushDeepLinkTarget | null>(null)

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

    const dispatch = async (target: PushDeepLinkTarget, fromInitialUrl = false): Promise<void> => {
      const seq = ++dispatchSeq
      const outcome = await handlePushDeepLink(target, deps)
      if (cancelled || seq !== dispatchSeq) return
      if (outcome === 'pending-host') {
        pendingTargetRef.current = target
        if (!unsubscribeHost) {
          const transport = getAcpTransport()
          if (transport.onAuthenticatedHostChange) {
            unsubscribeHost = transport.onAuthenticatedHostChange((hostId) => {
              if (!hostId) return
              rememberLastHostId(hostId)
              if (!pendingTargetRef.current) return
              const queued = pendingTargetRef.current
              pendingTargetRef.current = null
              clearHostListener()
              void dispatch(queued, fromInitialUrl)
            })
          }
        }
        // Re-check in case authentication completed while checking saved hosts.
        const liveHostId = deps.getAuthenticatedHostId()
        if (liveHostId && pendingTargetRef.current) {
          rememberLastHostId(liveHostId)
          const queued = pendingTargetRef.current
          pendingTargetRef.current = null
          clearHostListener()
          void dispatch(queued, fromInitialUrl)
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
