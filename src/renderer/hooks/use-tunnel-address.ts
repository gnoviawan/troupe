import type { ConnectTunnelChoice, TunnelMode } from '@shared/types/ipc.types'
import { useEffect, useState } from 'react'
import { deviceFetch } from '@/lib/device-session'
import { bodyToResult, postJson, serverBase } from '@/lib/ipc/http'
import { logFrontendError } from '@/lib/log-api'
import { remoteServerApi } from '@/lib/tauri-remote-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import { getWebAuthToken } from '@/lib/web-auth-token'
import { useRemoteStatusStore } from '@/stores/remote-status-store'

interface TunnelStatus {
  tunnelUrl?: string | null
  tunnelMode?: TunnelMode | null
  tunnelConfigError?: string | null
  tunnel?: string | null
  connectTunnel?: ConnectTunnelChoice | null
}

/**
 * Resolve the copyable share URL without requiring a secret in the read-only
 * status route. External ingress targets the server this client already talks
 * to, so its token is the browser's own web-auth token. A bare quick/named URL
 * keeps a tokenized URL obtained from the save/start response, but otherwise
 * uses the administrator-only share route when host-local proof is available;
 * other clients retain the ordinary LAN QR fallback.
 */
function shareUrlFromStatus(status: TunnelStatus, previous: string | null): string | null {
  const url = status.tunnel ?? status.tunnelUrl ?? null
  if (!url) return null
  if (url.includes('#token=')) return url
  if (previous?.startsWith(`${url}#token=`)) return previous
  if (status.tunnelMode?.mode === 'external') {
    const token = getWebAuthToken()
    return token ? `${url}#token=${encodeURIComponent(token)}` : url
  }
  return null
}
// A host launcher may bootstrap its private credential in the fragment.
// Keep it tab-local; ordinary bearer-authenticated browsers never receive it.
function hostLocalCredential(): string | undefined {
  try {
    const fragment = new URLSearchParams(window.location.hash.slice(1))
    const supplied = fragment.get('hostLocalToken')
    if (supplied) {
      window.sessionStorage.setItem('troupe.hostLocalToken', supplied)
      fragment.delete('hostLocalToken')
      window.history.replaceState(
        null,
        '',
        window.location.pathname +
          window.location.search +
          (fragment.size ? '#' + fragment.toString() : '')
      )
    }
    return supplied ?? window.sessionStorage.getItem('troupe.hostLocalToken') ?? undefined
  } catch {
    return undefined
  }
}
export function useTunnelAddress(enabled = true, hostLocalProof = hostLocalCredential()) {
  const [saved, setSaved] = useState<TunnelMode>({ mode: 'quick' })
  const [shareUrl, setShareUrl] = useState<string | null>(null)
  const [connectTunnel, setConnectTunnel] = useState<ConnectTunnelChoice | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [attempt, setAttempt] = useState(0)
  useEffect(() => {
    const refresh = () => setAttempt((n) => n + 1)
    window.addEventListener('troupe:tunnel-address-changed', refresh)
    return () => window.removeEventListener('troupe:tunnel-address-changed', refresh)
  }, [])
  // biome-ignore lint/correctness/useExhaustiveDependencies: retry reloads the host selection
  useEffect(() => {
    if (!enabled) return
    let cancelled = false
    setLoading(true)
    setError(null)
    let inFlight = false
    const load = async () => {
      if (inFlight) return
      inFlight = true
      try {
        let status: TunnelStatus
        if (isTauriContext()) {
          const result = await remoteServerApi.status()
          if (!result.success) throw new Error(result.error)
          status = result.data
        } else {
          const result = await postJson<TunnelStatus>('/server/tunnel/status', {})
          if (!result.success) throw new Error(result.error)
          status = result.data
          if (hostLocalProof && status.tunnel && status.tunnelMode?.mode !== 'external') {
            const response = await deviceFetch(`${serverBase()}/server/tunnel/share`, (auth) => ({
              method: 'POST',
              headers: { ...auth, 'x-troupe-host-local': hostLocalProof }
            }))
            const shared = bodyToResult<TunnelStatus>(await response.json())
            if (shared?.success) status = shared.data
          }
        }
        if (status.tunnelConfigError) {
          if (!cancelled) {
            setError('Could not load the tunnel address.')
            setShareUrl(null)
          }
          return
        }
        if (!cancelled) {
          setError(null)
          const mode = status.tunnelMode ?? { mode: 'quick' as const }
          setSaved((previous) =>
            JSON.stringify(previous) === JSON.stringify(mode) ? previous : mode
          )
          setShareUrl((previous) => shareUrlFromStatus(status, previous))
          const connect = status.connectTunnel ?? null
          setConnectTunnel((previous) =>
            JSON.stringify(previous) === JSON.stringify(connect) ? previous : connect
          )
        }
      } catch {
        if (!cancelled) {
          setError(isTauriContext() ? 'Could not load the tunnel address.' : null)
          setShareUrl(null)
        }
      } finally {
        inFlight = false
        if (!cancelled) setLoading(false)
      }
    }
    void load()
    const poll = window.setInterval(() => void load(), 3000)
    return () => {
      window.clearInterval(poll)
      cancelled = true
    }
  }, [attempt, enabled, hostLocalProof])
  const save = async (mode: TunnelMode, allowWrites = false) => {
    void logFrontendError({
      level: 'info',
      source: 'TunnelAddress',
      message: 'Saving tunnel address'
    })
    try {
      if (isTauriContext()) {
        const result = await remoteServerApi.start({
          tunnelMode: mode,
          allowWrites
        })
        if (!result.success) throw new Error(result.error)
        useRemoteStatusStore.getState().setStatus(result.data)
        setShareUrl(shareUrlFromStatus(result.data, null))
      } else {
        const result = await postJson<TunnelStatus>('/server/tunnel', mode)
        if (!result.success) throw new Error(result.error)
        setShareUrl(shareUrlFromStatus(result.data, null))
      }
      setSaved(mode)
      window.dispatchEvent(new Event('troupe:tunnel-address-changed'))
    } catch (error) {
      window.dispatchEvent(new Event('troupe:tunnel-address-changed'))
      void logFrontendError({
        level: 'warn',
        source: 'TunnelAddress',
        message: 'Saving tunnel address failed'
      })
      throw error
    }
  }
  return {
    saved,
    shareUrl,
    connectTunnel,
    loading,
    error,
    save,
    retry: () => setAttempt((n) => n + 1)
  }
}
