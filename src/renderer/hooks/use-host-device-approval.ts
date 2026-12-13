import { useCallback, useEffect, useState } from 'react'
import { deviceFetch } from '@/lib/device-session'
import { HOST_LOCAL_HEADER, hostLocalCredential } from '@/lib/host-local-credential'
import { bodyToResult, getJson, serverBase } from '@/lib/ipc/http'
import { logFrontendError } from '@/lib/log-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import { HOST_REMOTE_WRITES_HOST_ONLY, HOST_REMOTE_WRITES_POLL_MS } from './use-host-remote-writes'

/** Host route that changes "Require approval for new devices" while the server runs. */
export const HOST_DEVICE_APPROVAL_PATH = '/server/device-approval'

/** Fired after this window changed the host setting, so every reader re-reads it. */
const HOST_DEVICE_APPROVAL_CHANGED = 'troupe:host-device-approval-changed'

/**
 * The host's "Require approval for new devices" setting, read from
 * `requireDeviceApproval` in `GET /server/config`. `null` while unresolved,
 * after a failed read, and on the desktop app: the desktop shared-live host
 * registers no `/server/*` routes and the Tauri renderer makes no HTTP calls,
 * so the setting is unreachable there until it rides the socket.
 */
export function useHostDeviceApproval(enabled: boolean): boolean | null {
  const supported = !isTauriContext()
  const [value, setValue] = useState<boolean | null>(null)

  useEffect(() => {
    if (!supported || !enabled) return
    let cancelled = false
    let warned = false
    const load = async (): Promise<void> => {
      const result = await getJson<{ requireDeviceApproval?: unknown }>('/server/config')
      if (cancelled) return
      const next =
        result.success && typeof result.data?.requireDeviceApproval === 'boolean'
          ? result.data.requireDeviceApproval
          : null
      if (next === null && !warned) {
        warned = true
        void logFrontendError({
          level: 'warn',
          source: 'useHostDeviceApproval',
          message: 'host device-approval setting unreadable'
        })
      }
      setValue(next)
    }
    const onChanged = (event: Event): void => {
      const detail = (event as CustomEvent<boolean>).detail
      if (typeof detail === 'boolean') setValue(detail)
    }
    void load()
    window.addEventListener(HOST_DEVICE_APPROVAL_CHANGED, onChanged)
    const poll = window.setInterval(() => void load(), HOST_REMOTE_WRITES_POLL_MS)
    return () => {
      cancelled = true
      window.removeEventListener(HOST_DEVICE_APPROVAL_CHANGED, onChanged)
      window.clearInterval(poll)
    }
  }, [supported, enabled])

  return supported && enabled ? value : null
}

export interface HostDeviceApprovalControl {
  /** `false` on the desktop app, where the row is hidden (see {@link useHostDeviceApproval}). */
  supported: boolean
  saving: boolean
  error: string | null
  /** Set when this client cannot change the setting; the switch is disabled with it. */
  unavailableReason: string | null
  /** Resolves `true` once the host has the new value, `false` when it failed (see `error`). */
  setRequireApproval: (require: boolean) => Promise<boolean>
}

async function postHostDeviceApproval(
  require: boolean,
  credential: string
): Promise<{ requireApproval?: unknown }> {
  const response = await deviceFetch(`${serverBase()}${HOST_DEVICE_APPROVAL_PATH}`, (auth) => ({
    method: 'POST',
    headers: {
      'content-type': 'application/json',
      ...auth,
      [HOST_LOCAL_HEADER]: credential
    },
    body: JSON.stringify({ requireApproval: require })
  }))
  const result = bodyToResult<{ requireApproval?: unknown }>(await response.json())
  if (!result) throw new Error(`The host answered ${response.status}`)
  if (!result.success) throw new Error(result.error)
  return result.data ?? {}
}

/**
 * Change "Require approval for new devices" live with
 * `POST /server/device-approval`. The host gates it like
 * `POST /server/remote-writes`, so a browser without the host-local
 * credential is told to change it on the host computer instead.
 */
export function useSetHostDeviceApproval(): HostDeviceApprovalControl {
  const supported = !isTauriContext()
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [credential] = useState(() => (supported ? hostLocalCredential() : undefined))
  const unavailableReason = !supported || credential ? null : HOST_REMOTE_WRITES_HOST_ONLY
  const setRequireApproval = useCallback(
    async (require: boolean): Promise<boolean> => {
      if (!supported || !credential) return false
      setSaving(true)
      setError(null)
      void logFrontendError({
        level: 'info',
        source: 'HostDeviceApproval',
        message: `changing Require approval for new devices (require=${require})`
      })
      try {
        const data = await postHostDeviceApproval(require, credential)
        window.dispatchEvent(
          new CustomEvent(HOST_DEVICE_APPROVAL_CHANGED, { detail: data.requireApproval === true })
        )
        return true
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err))
        void logFrontendError({
          level: 'warn',
          source: 'HostDeviceApproval',
          message: 'changing Require approval for new devices failed'
        })
        return false
      } finally {
        setSaving(false)
      }
    },
    [supported, credential]
  )
  return { supported, saving, error, unavailableReason, setRequireApproval }
}
