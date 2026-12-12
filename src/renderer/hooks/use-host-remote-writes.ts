import { useCallback, useEffect, useState } from 'react'
import { deviceFetch } from '@/lib/device-session'
import { HOST_LOCAL_HEADER, hostLocalCredential } from '@/lib/host-local-credential'
import { bodyToResult, postJson, serverBase } from '@/lib/ipc/http'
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

/** Why this browser cannot change "Allow full control" (no host-local credential). */
export const HOST_REMOTE_WRITES_HOST_ONLY =
  'Change this from Troupe on the host computer. This browser cannot change host settings.'

export interface HostRemoteWritesControl {
  saving: boolean
  error: string | null
  /** Set when this client cannot change the setting; the switch is disabled with it. */
  unavailableReason: string | null
  setAllowWrites: (allow: boolean) => Promise<void>
}

/**
 * Web: `POST /server/remote-writes` with the host-local credential, the proof
 * the host requires for this route (a browser without it is refused).
 */
async function postHostRemoteWrites(
  allow: boolean,
  credential: string
): Promise<{ remoteWrites?: unknown }> {
  const response = await deviceFetch(`${serverBase()}${HOST_REMOTE_WRITES_PATH}`, (auth) => ({
    method: 'POST',
    headers: {
      'content-type': 'application/json',
      ...auth,
      [HOST_LOCAL_HEADER]: credential
    },
    body: JSON.stringify({ allowWrites: allow })
  }))
  const result = bodyToResult<{ remoteWrites?: unknown }>(await response.json())
  if (!result) throw new Error(`The host answered ${response.status}`)
  if (!result.success) throw new Error(result.error)
  return result.data ?? {}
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
  const [credential] = useState(() => (isTauriContext() ? undefined : hostLocalCredential()))
  const unavailableReason = isTauriContext() || credential ? null : HOST_REMOTE_WRITES_HOST_ONLY
  const setAllowWrites = useCallback(
    async (allow: boolean): Promise<void> => {
      if (!isTauriContext() && !credential) {
        void logFrontendError({
          level: 'info',
          source: 'HostRemoteWrites',
          message: 'Allow full control not changed: this browser has no host-local credential'
        })
        return
      }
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
          const data = await postHostRemoteWrites(allow, credential ?? '')
          window.dispatchEvent(
            new CustomEvent(HOST_REMOTE_WRITES_CHANGED, {
              detail: data.remoteWrites === true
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
    },
    [credential]
  )
  return { saving, error, unavailableReason, setAllowWrites }
}
