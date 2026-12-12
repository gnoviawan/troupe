import { useEffect, useState } from 'react'
import { postJson } from '@/lib/ipc/http'
import { logFrontendError } from '@/lib/log-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import { useRemoteStatus } from '@/stores/remote-status-store'

/** How often the web client re-reads the host's remote-writes setting while asked to. */
export const HOST_REMOTE_WRITES_POLL_MS = 5_000

/**
 * The host's remote-writes setting ("Allow full control"): whether remote and
 * Troupe Connect devices may make changes. `null` while unresolved.
 *
 * Desktop reads its own remote status. Web reads `remoteWrites` from the
 * host's `/server/tunnel/status`, never this browser's write admission
 * (`/health`), which is always true for a localhost owner even when remote
 * writes are off. A failed or missing read stays unresolved.
 */
export function useHostRemoteWrites(enabled: boolean): boolean | null {
  const isDesktop = isTauriContext()
  const remoteStatus = useRemoteStatus()
  const [webWrites, setWebWrites] = useState<boolean | null>(null)

  useEffect(() => {
    if (isDesktop || !enabled) return
    let cancelled = false
    let warned = false
    const load = async (): Promise<void> => {
      const result = await postJson<{ remoteWrites?: unknown }>('/server/tunnel/status', {})
      if (cancelled) return
      const writes =
        result.success && typeof result.data?.remoteWrites === 'boolean'
          ? result.data.remoteWrites
          : null
      if (writes === null && !warned) {
        warned = true
        void logFrontendError({
          level: 'warn',
          source: 'useHostRemoteWrites',
          message: 'host remote-writes setting unreadable'
        })
      }
      setWebWrites(writes)
    }
    void load()
    const poll = window.setInterval(() => void load(), HOST_REMOTE_WRITES_POLL_MS)
    return () => {
      cancelled = true
      window.clearInterval(poll)
    }
  }, [isDesktop, enabled])

  if (isDesktop) return remoteStatus ? remoteStatus.allowWrites : null
  return enabled ? webWrites : null
}
