import type { PersistedSessionSummary } from '@shared/types/web-protocol.types'
import { useEffect, useRef } from 'react'
import { fromPersistedSessionSummary, runHistoryWipeMigration } from '@/lib/acp-history-persistence'
import { getAcpTransport } from '@/lib/acp-transport'
import { logFrontendError } from '@/lib/log-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import { useAcpStore } from '@/stores/acp-store'

/**
 * Load the persisted chat-history index once at app mount. Payloads load lazily
 * when a chat is opened. The v2 wipe migration runs first (idempotent) so the
 * pre-`projectId` records are cleared before the index is read (ADR 0002).
 *
 * `onInitialLoad` runs once the first read settles (it ran, or it failed and
 * was logged): a thread window waits for it before deciding its chat is gone.
 */
export function useAcpHistory(options: { onInitialLoad?: () => void } = {}): void {
  const onInitialLoadRef = useRef(options.onInitialLoad)
  onInitialLoadRef.current = options.onInitialLoad
  const loadSessionIndex = useAcpStore((s) => s.loadSessionIndex)
  const applySessionIndexSnapshot = useAcpStore((s) => s.applySessionIndexSnapshot)
  useEffect(() => {
    void (async () => {
      try {
        // Desktop Tauri Store migration is a no-op for server/live-only providers.
        await runHistoryWipeMigration()
      } catch (err) {
        void logFrontendError({
          level: 'warn',
          source: 'useAcpHistory.migration',
          message: `ACP history wipe migration failed: ${String(err)}`
        })
      }
      await loadSessionIndex().catch((err) => {
        void logFrontendError({
          level: 'warn',
          source: 'useAcpHistory.initialLoad',
          message: `ACP history index refresh failed: ${String(err)}`
        })
      })
      onInitialLoadRef.current?.()
    })()

    const refetch = (source: string): void => {
      void loadSessionIndex().catch((err) => {
        void logFrontendError({
          level: 'warn',
          source,
          message: `ACP history index refresh failed: ${String(err)}`
        })
      })
    }
    const refetchOnly = isTauriContext()
    const unsubscribe = getAcpTransport().watches?.subscribe<PersistedSessionSummary[], unknown>(
      'chat_history',
      {
        onState: (summaries) => {
          // Desktop reads its index from its own store, so a full state (first
          // subscribe, a reconnect, a missed delta) is a cue to read it again.
          if (refetchOnly) return refetch('useAcpHistory.chatHistoryState')
          if (!Array.isArray(summaries)) return
          void applySessionIndexSnapshot(summaries.map(fromPersistedSessionSummary)).catch(
            (err) => {
              void logFrontendError({
                level: 'warn',
                source: 'useAcpHistory.chatHistoryState',
                message: `ACP history index install failed: ${String(err)}`
              })
            }
          )
        },
        onDelta: () => refetch('useAcpHistory.chatHistoryChanged')
      }
    )
    return () => {
      unsubscribe?.()
    }
  }, [loadSessionIndex, applySessionIndexSnapshot])
}
