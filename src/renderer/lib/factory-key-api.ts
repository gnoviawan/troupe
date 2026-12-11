import { invoke } from '@tauri-apps/api/core'
import type { AgentConfig } from '@/lib/acp-api'
import { getActiveRemoteHttpBase } from '@/lib/active-remote-route'
import { hasHttpAuth } from '@/lib/device-session'
import {
  fetchServerWithAuth,
  InsecureTransportError,
  isSecureOrLoopbackUrl,
  resolveRemoteOrLocalAuthHeaders,
  serverBase
} from '@/lib/ipc/http'
import { isTauriContext } from '@/lib/tauri-runtime'

function saveError(reason: unknown): Error {
  if (
    reason === 'OS keychain unavailable' ||
    reason === 'Could not save Factory key in OS keychain' ||
    reason === 'Could not verify Factory key in OS keychain'
  ) {
    return new Error(
      'A persistent OS secret store is unavailable. Set up macOS Keychain, Windows Credential Manager, or Linux Secret Service on the Troupe host and try again.'
    )
  }
  // No arbitrary agent or backend text can be displayed: it might echo a key.
  return new Error(
    'Factory API key could not be validated or stored. Check the key and the host secret store.'
  )
}

/** The key is sent only to the host; it is never persisted in renderer storage. */
export const factoryKeyApi = {
  async status(): Promise<boolean> {
    if (isTauriContext()) {
      return invoke<boolean>('acp_factory_key_status')
    }
    const isRemote = Boolean(getActiveRemoteHttpBase())
    const authed = isRemote
      ? Boolean(await resolveRemoteOrLocalAuthHeaders(true))
      : await hasHttpAuth()
    if (!authed) return false
    const response = await fetchServerWithAuth('/acp/factory-key', (auth) => ({
      headers: auth
    }))
    if (!response.ok) {
      if (isRemote && (response.status === 401 || response.status === 403)) return false
      throw new Error(`Could not check Factory API key status (HTTP ${response.status})`)
    }
    const body = (await response.json()) as { configured: boolean }
    return body.configured === true
  },

  async save(config: AgentConfig, key: string): Promise<void> {
    if (!key.trim()) throw new Error('Enter a Factory API key.')
    if (isTauriContext()) {
      try {
        await invoke('acp_factory_key_save', { config, key: key.trim() })
      } catch (err) {
        throw saveError(err)
      }
      return
    }
    // Never send a credential to an unsecured or unauthenticated web host.
    // Checked early for a quick answer, and again by the dispatch itself on
    // the base it sends to, since the active route can change in between.
    const insecure = new Error('Connect to Troupe over HTTPS to send a Factory API key.')
    if (!isSecureOrLoopbackUrl(`${serverBase()}/acp/factory-key`)) throw insecure
    const isRemote = Boolean(getActiveRemoteHttpBase())
    const authed = isRemote
      ? Boolean(await resolveRemoteOrLocalAuthHeaders(true))
      : await hasHttpAuth()
    if (!authed) {
      throw new Error('Sign in to the Troupe server before entering an API key.')
    }
    let response: Response
    try {
      response = await fetchServerWithAuth(
        '/acp/factory-key',
        (auth) => ({
          method: 'POST',
          headers: { ...auth, 'content-type': 'application/json' },
          body: JSON.stringify({ config, key: key.trim() })
        }),
        null,
        { requireSecureTransport: true }
      )
    } catch (err) {
      if (err instanceof InsecureTransportError) throw insecure
      throw err
    }
    if (!response.ok) {
      if (response.status === 401 || response.status === 403) {
        throw new Error('Sign in to the Troupe server before entering an API key.')
      }
      const body = (await response.json().catch(() => null)) as { error?: string } | null
      throw saveError(body?.error)
    }
    const body = (await response.json()) as { success?: boolean }
    if (body.success === false) {
      throw saveError(undefined)
    }
  }
}
