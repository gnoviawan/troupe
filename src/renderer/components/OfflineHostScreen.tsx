import { useCallback, useEffect, useState, useSyncExternalStore } from 'react'
import { HostSwitcher } from '@/components/HostSwitcher'
import { OfflineHostChats } from '@/components/OfflineHostChats'
import { switchHost } from '@/lib/host-context'
import { loadOfflineHostChats, type OfflineCachedChatSummary } from '@/lib/host-management'
import { useHostsNeedingPairing } from '@/lib/host-pairing-needed'
import { logFrontendError } from '@/lib/log-api'
import { offlineChatCache } from '@/lib/offline-chat-cache'
import {
  clearPendingOfflineCachedChat,
  getPendingOfflineCachedChat,
  subscribePendingOfflineCachedChat
} from '@/lib/push-deep-link'
import { type SavedHost, type SavedHostsStore, savedHostsStore } from '@/lib/saved-hosts'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { checkWebAuthGate } from '@/lib/web-auth-gate'
import { retryHostOffline, useShownConnectionStore } from '@/stores/connection-status-store'

export interface OfflineHostScreenProps {
  hostId: string
  hostsStore?: SavedHostsStore
  chatCache?: Pick<typeof offlineChatCache, 'listHost' | 'deleteHost'>
  onReconnect?: () => void
  onSwitchHost?: (hostId: string) => void
  /** Pair again with a computer on the signed-in Connect account (defaults to reopening it, which mints a fresh grant). */
  onPairAgainWithConnect?: (hostId: string) => void
  now?: number
}

/**
 * Full-page fallback rendered when the active saved host cannot be reached at
 * boot, so the user can read cached chats, retry connecting, archive locally,
 * or switch to another saved host instead of hanging on a loading screen.
 */
export function OfflineHostScreen({
  hostId,
  hostsStore: injectedHostsStore,
  chatCache: injectedChatCache,
  onReconnect,
  onSwitchHost,
  onPairAgainWithConnect,
  now
}: OfflineHostScreenProps): React.JSX.Element {
  const store = injectedHostsStore ?? savedHostsStore()
  const cache = injectedChatCache ?? offlineChatCache
  const controlChannel = useShownConnectionStore((state) => state.controlChannel)
  const reconnecting = controlChannel === 'reconnecting' || controlChannel === 'connecting'
  const needsPairing = useHostsNeedingPairing().includes(hostId)
  const inFleet = useTroupeConnectStore(
    (state) => Boolean(state.session) && state.fleetHosts.some((host) => host.hostId === hostId)
  )
  const [pairingRequest, setPairingRequest] = useState(0)

  const [host, setHost] = useState<SavedHost | null>(null)
  const [chats, setChats] = useState<OfflineCachedChatSummary[]>([])
  const [loading, setLoading] = useState(true)
  const [actionError, setActionError] = useState<string | null>(null)

  const loadData = useCallback(async () => {
    setLoading(true)
    try {
      const [saved, cachedChats] = await Promise.all([
        store.getHost(hostId, now),
        loadOfflineHostChats(hostId, cache)
      ])
      setHost(saved)
      setChats(cachedChats)
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'OfflineHostScreen',
        message: `Failed to load offline host data: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
    } finally {
      setLoading(false)
    }
  }, [store, cache, hostId, now])

  useEffect(() => {
    void loadData()
  }, [loadData])

  const pendingOfflineChat = useSyncExternalStore(
    subscribePendingOfflineCachedChat,
    getPendingOfflineCachedChat,
    getPendingOfflineCachedChat
  )
  const requestedChatId = pendingOfflineChat?.hostId === hostId ? pendingOfflineChat.chatId : null
  const handleRequestedChatConsumed = useCallback(() => {
    if (requestedChatId) clearPendingOfflineCachedChat(hostId, requestedChatId)
  }, [hostId, requestedChatId])

  const hostName = host?.displayName ?? hostId

  // A refused key is already dropped, so reconnecting has nothing to sign with: a computer on
  // the Connect account reopens with a fresh grant, any other needs a new pairing link.
  const handlePairAgain = (): void => {
    if (inFleet) {
      if (onPairAgainWithConnect) onPairAgainWithConnect(hostId)
      else switchHost(hostId)
      return
    }
    setPairingRequest((n) => n + 1)
  }

  const handleReconnect = (): void => {
    if (needsPairing) {
      handlePairAgain()
      return
    }
    if (onReconnect) {
      onReconnect()
      return
    }
    retryHostOffline()
    checkWebAuthGate()
  }

  const handleToggleArchive = async (): Promise<void> => {
    if (!host) return
    setActionError(null)
    try {
      const updated = await store.setArchived(host.id, !host.archived)
      if (updated) setHost(updated)
      else setActionError('Could not update archive state for this host.')
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'OfflineHostScreen',
        message: `Failed to update host archive state: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
      setActionError('Could not update archive state for this host.')
    }
  }

  return (
    <div
      data-testid="offline-host-screen"
      className="flex h-dvh flex-col overflow-y-auto bg-background px-6 py-8 text-foreground"
    >
      <div className="mx-auto flex w-full max-w-lg flex-col gap-4">
        <div className="flex items-center justify-between gap-2 border-b-[0.5px] border-border pb-3">
          <div className="min-w-0">
            <h1 className="truncate text-base font-semibold text-foreground">{hostName}</h1>
            <p className="text-xs text-muted-foreground">
              Switch to another host or read chats saved on this device.
            </p>
          </div>
          <div className="w-48 shrink-0">
            <HostSwitcher
              variant="row"
              hostsStore={store}
              chatCache={cache}
              activeHostId={hostId}
              isDesktop={false}
              onSwitchHost={onSwitchHost}
              onReconnect={() => handleReconnect()}
              pairingRequest={pairingRequest}
              now={now}
            />
          </div>
        </div>

        {actionError && (
          <p
            role="alert"
            className="rounded-md border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive"
          >
            {actionError}
          </p>
        )}

        <OfflineHostChats
          hostName={hostName}
          chats={chats}
          loading={loading}
          reconnecting={reconnecting && !needsPairing}
          needsPairing={needsPairing}
          archived={host?.archived}
          onReconnect={handleReconnect}
          onToggleArchive={host ? () => void handleToggleArchive() : undefined}
          requestedChatId={requestedChatId}
          onRequestedChatConsumed={handleRequestedChatConsumed}
          now={now}
        />
      </div>
    </div>
  )
}
