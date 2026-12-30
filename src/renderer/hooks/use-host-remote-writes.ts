import { useCallback, useEffect, useState, useSyncExternalStore } from 'react'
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

let desktopRemoteChain: Promise<unknown> = Promise.resolve()

/**
 * Run one desktop remote-access stop/start after every earlier one finished.
 * "Let my devices make changes" and the Remote access address and Same Wi-Fi
 * rows all restart the desktop host; serializing them means a restart reads
 * the write level the previous change left, never a stale one (#2852 review).
 */
export function withDesktopRemoteLock<T>(run: () => Promise<T>): Promise<T> {
  const next = desktopRemoteChain.then(run, run)
  desktopRemoteChain = next.catch(() => undefined)
  return next
}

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
  'Change this from Troupe on the host computer. Only Troupe running there can change it.'

/** Changes to the setting out from this window, from any control (Settings, setup). */
let changesOut = 0
const changeListeners = new Set<() => void>()

function countChange(delta: 1 | -1): void {
  changesOut += delta
  for (const listener of changeListeners) listener()
}

function subscribeChanges(listener: () => void): () => void {
  changeListeners.add(listener)
  return () => changeListeners.delete(listener)
}

const anyChangeOut = (): boolean => changesOut > 0

export interface HostRemoteWritesControl {
  /** A change is out from this window, from this control or another. */
  saving: boolean
  error: string | null
  /** Set when this client cannot change the setting; the switch is disabled with it. */
  unavailableReason: string | null
  /** Resolves `true` once the host has the new value, `false` when it failed (see `error`). */
  setAllowWrites: (allow: boolean) => Promise<boolean>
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

/** Named when a failed change also failed to bring the previous listener back. */
export const DESKTOP_WRITES_RESTORE_FAILED =
  "The change didn't start ({error}), and the previous settings couldn't start again ({restore}). Remote access is off."

/**
 * Desktop: apply "Let my devices make changes" to running remote access by
 * restarting it with the same bind (Same Wi-Fi stays on) and the saved web
 * address. When the new start fails, the previous level is started again; a
 * failed restore is named and remote access is reported off. While remote
 * access is stopped, only the level the next start asks for changes.
 */
export function applyDesktopRemoteWrites(allow: boolean): Promise<void> {
  return withDesktopRemoteLock(async () => {
    const store = useRemoteStatusStore.getState()
    store.setAllowWritesChoice(allow)
    const current = store.status
    if (!current?.running) return
    const bindMode = current.bindMode ?? undefined
    const stopped = await remoteServerApi.stop()
    if (!stopped.success) throw new Error(stopped.error)
    store.setStatus(stopped.data)
    const started = await remoteServerApi.start({ bindMode, allowWrites: allow })
    if (started.success) {
      store.setStatus(started.data)
      return
    }
    void logFrontendError({
      level: 'warn',
      source: 'HostRemoteWrites',
      message: 'new write level failed to start; restoring the previous listener'
    })
    store.setAllowWritesChoice(current.allowWrites)
    const restored = await remoteServerApi.start({ bindMode, allowWrites: current.allowWrites })
    if (restored.success) {
      store.setStatus(restored.data)
      throw new Error(started.error)
    }
    void logFrontendError({
      level: 'warn',
      source: 'HostRemoteWrites',
      message: 'restoring the previous remote access listener failed; remote access is off'
    })
    throw new Error(
      DESKTOP_WRITES_RESTORE_FAILED.replace('{error}', started.error).replace(
        '{restore}',
        restored.error
      )
    )
  })
}

/**
 * Change "Allow full control" in one step. Web asks the host to change it live
 * (`POST /server/remote-writes`). Desktop restarts running remote access at
 * the new level (stop, then start), or keeps it as the level the next start
 * asks for, the same choice the Remote access popover shows.
 */
export function useSetHostRemoteWrites(): HostRemoteWritesControl {
  const saving = useSyncExternalStore(subscribeChanges, anyChangeOut, anyChangeOut)
  const [error, setError] = useState<string | null>(null)
  const [credential] = useState(() => (isTauriContext() ? undefined : hostLocalCredential()))
  const unavailableReason = isTauriContext() || credential ? null : HOST_REMOTE_WRITES_HOST_ONLY
  const setAllowWrites = useCallback(
    async (allow: boolean): Promise<boolean> => {
      if (!isTauriContext() && !credential) {
        void logFrontendError({
          level: 'info',
          source: 'HostRemoteWrites',
          message: 'Allow full control not changed: this browser has no host-local credential'
        })
        return false
      }
      countChange(1)
      setError(null)
      void logFrontendError({
        level: 'info',
        source: 'HostRemoteWrites',
        message: `changing Allow full control (allow=${allow})`
      })
      try {
        if (isTauriContext()) {
          await applyDesktopRemoteWrites(allow)
        } else {
          const data = await postHostRemoteWrites(allow, credential ?? '')
          window.dispatchEvent(
            new CustomEvent(HOST_REMOTE_WRITES_CHANGED, {
              detail: data.remoteWrites === true
            })
          )
        }
        return true
      } catch (err) {
        const message = err instanceof Error ? err.message : String(err)
        setError(message)
        void logFrontendError({
          level: 'warn',
          source: 'HostRemoteWrites',
          message: 'changing Allow full control failed'
        })
        return false
      } finally {
        countChange(-1)
      }
    },
    [credential]
  )
  return { saving, error, unavailableReason, setAllowWrites }
}
