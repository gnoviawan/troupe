import { useCallback, useEffect, useState } from 'react'
import { postJson } from '@/lib/ipc/http'
import { logFrontendError } from '@/lib/log-api'
import { remoteServerApi } from '@/lib/tauri-remote-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import { useRemoteStatus, useRemoteStatusStore } from '@/stores/remote-status-store'

/** How often the web client re-reads the host's remote-writes setting while asked to. */
export const HOST_REMOTE_WRITES_POLL_MS = 5_000

/** Host route that changes "Allow full control" while the server runs (#2840). */
export const HOST_REMOTE_WRITES_PATH = '/server/remote-writes'

/** Fired after this window changed the host setting, so every reader re-reads it. */
const HOST_REMOTE_WRITES_CHANGED = 'troupe:host-remote-writes-changed'

/**
 * The host's remote-writes setting ("Allow full control"): whether remote and
 * Troupe Connect devices may make changes. `null` while unresolved.
 *
 * Desktop reads its own remote status: the running host's level, or the level
 * the next start asks for while remote access is off. Web reads `remoteWrites`
 * from the host's `/server/tunnel/status`, never this browser's write admission
 * (`/health`), which is always true for a localhost owner even when remote
 * writes are off. A failed or missing read stays unresolved.
 */
export function useHostRemoteWrites(enabled: boolean): boolean | null {
  const isDesktop = isTauriContext()
  const remoteStatus = useRemoteStatus()
  const nextStartWrites = useRemoteStatusStore((s) => s.allowWritesChoice)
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
    const onChanged = (event: Event): void => {
      const detail = (event as CustomEvent<boolean>).detail
      if (typeof detail === 'boolean') setWebWrites(detail)
    }
    void load()
    window.addEventListener(HOST_REMOTE_WRITES_CHANGED, onChanged)
    const poll = window.setInterval(() => void load(), HOST_REMOTE_WRITES_POLL_MS)
    return () => {
      cancelled = true
      window.removeEventListener(HOST_REMOTE_WRITES_CHANGED, onChanged)
      window.clearInterval(poll)
    }
  }, [isDesktop, enabled])

  if (isDesktop) {
    if (!remoteStatus) return null
    return remoteStatus.allowWrites || (!remoteStatus.running && nextStartWrites)
  }
  return enabled ? webWrites : null
}

export interface HostRemoteWritesControl {
  saving: boolean
  error: string | null
  setAllowWrites: (allow: boolean) => Promise<void>
}

/**
 * Change "Allow full control" in one step. Web asks the host to change it live
 * (`POST /server/remote-writes`). Desktop restarts running remote access at
 * the new level (stop, then start), or keeps it as the level the next start
 * asks for, the same choice the Remote access popover shows.
 */
export function useSetHostRemoteWrites(): HostRemoteWritesControl {
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const setAllowWrites = useCallback(async (allow: boolean): Promise<void> => {
    setSaving(true)
    setError(null)
    void logFrontendError({
      level: 'info',
      source: 'HostRemoteWrites',
      message: `changing Allow full control (allow=${allow})`
    })
    try {
      if (isTauriContext()) {
        const store = useRemoteStatusStore.getState()
        store.setAllowWritesChoice(allow)
        if (store.status?.running) {
          const stopped = await remoteServerApi.stop()
          if (!stopped.success) throw new Error(stopped.error)
          const started = await remoteServerApi.start({ allowWrites: allow })
          if (!started.success) {
            store.setStatus(stopped.data)
            throw new Error(started.error)
          }
          store.setStatus(started.data)
        }
      } else {
        const result = await postJson<{ remoteWrites?: unknown }>(HOST_REMOTE_WRITES_PATH, {
          allowWrites: allow
        })
        if (!result.success) throw new Error(result.error)
        window.dispatchEvent(
          new CustomEvent(HOST_REMOTE_WRITES_CHANGED, {
            detail: result.data?.remoteWrites === true
          })
        )
      }
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err)
      setError(message)
      void logFrontendError({
        level: 'warn',
        source: 'HostRemoteWrites',
        message: 'changing Allow full control failed'
      })
    } finally {
      setSaving(false)
    }
  }, [])
  return { saving, error, setAllowWrites }
}
