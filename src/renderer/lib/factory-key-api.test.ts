import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { invoke, authHeader, isTauriContext } = vi.hoisted(() => ({
  invoke: vi.fn(),
  authHeader: vi.fn(() => ({ Authorization: 'Bearer test-host-token' })),
  isTauriContext: vi.fn(() => true)
}))
vi.mock('@tauri-apps/api/core', () => ({ invoke }))
vi.mock('@/lib/web-auth-token', () => ({ authHeader }))
vi.mock('@/lib/tauri-runtime', () => ({ isTauriContext }))

import { __resetActiveHostRouteForTesting, setActiveHostBaseUrl } from './active-host-base'
import {
  __resetActiveRemoteRouteForTesting,
  setActiveRemoteDeviceSession,
  setActiveRemoteRoute
} from './active-remote-route'
import { factoryKeyApi } from './factory-key-api'
import { __resetHostAuthenticationForTesting, setActiveHostId } from './host-context'

const config = {
  name: 'Factory Droid',
  command: 'npx',
  args: ['-y', 'droid@0.218.1', 'exec', '--output-format', 'acp-daemon'],
  env: {}
}

describe('factoryKeyApi', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    isTauriContext.mockReturnValue(true)
  })

  it('uses Tauri commands for both status and validated save', async () => {
    invoke.mockResolvedValueOnce(true).mockResolvedValueOnce(undefined)
    expect(await factoryKeyApi.status()).toBe(true)
    await factoryKeyApi.save(config, ' fk-example ')
    expect(invoke).toHaveBeenNthCalledWith(1, 'acp_factory_key_status')
    expect(invoke).toHaveBeenNthCalledWith(2, 'acp_factory_key_save', {
      config,
      key: 'fk-example'
    })
  })

  it('never echoes a key returned in a backend error', async () => {
    invoke.mockRejectedValue('fk-example is invalid')
    await expect(factoryKeyApi.save(config, 'fk-example')).rejects.toThrow(
      'Factory API key could not be validated or stored'
    )
  })

  it('explains when the host has no persistent secret store', async () => {
    invoke.mockRejectedValue('OS keychain unavailable')
    await expect(factoryKeyApi.save(config, 'fk-example')).rejects.toThrow(
      'Set up macOS Keychain, Windows Credential Manager, or Linux Secret Service'
    )
  })

  it('requires a host auth token before sending a key from the browser', async () => {
    isTauriContext.mockReturnValue(false)
    authHeader.mockReturnValueOnce(undefined as never)
    const fetchSpy = vi.spyOn(globalThis, 'fetch')
    await expect(factoryKeyApi.save(config, 'fk-example')).rejects.toThrow(
      'Sign in to the Troupe server'
    )
    expect(fetchSpy).not.toHaveBeenCalled()
    fetchSpy.mockRestore()
  })

  it('passes a key only in an authenticated web request body', async () => {
    isTauriContext.mockReturnValue(false)
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: true,
      json: async () => ({ success: true })
    } as Response)
    await factoryKeyApi.save(config, 'fk-example')
    expect(fetchSpy).toHaveBeenCalledWith(
      `${window.location.origin}/acp/factory-key`,
      expect.objectContaining({
        method: 'POST',
        headers: { Authorization: 'Bearer test-host-token', 'content-type': 'application/json' },
        body: JSON.stringify({ config, key: 'fk-example' })
      })
    )
    fetchSpy.mockRestore()
  })

  it('reads only the configured flag from the authenticated web route', async () => {
    isTauriContext.mockReturnValue(false)
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: true,
      json: async () => ({ configured: true })
    } as Response)
    expect(await factoryKeyApi.status()).toBe(true)
    expect(fetchSpy).toHaveBeenCalledWith(`${window.location.origin}/acp/factory-key`, {
      headers: { Authorization: 'Bearer test-host-token' }
    })
    fetchSpy.mockRestore()
  })

  it('surfaces web status request failures', async () => {
    isTauriContext.mockReturnValue(false)
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: false,
      status: 503
    } as Response)
    await expect(factoryKeyApi.status()).rejects.toThrow(
      'Could not check Factory API key status (HTTP 503)'
    )
    fetchSpy.mockRestore()
  })

  it('refuses to send the key when the route moves to plaintext HTTP after the early check', async () => {
    isTauriContext.mockReturnValue(false)
    setActiveHostId('host-b')
    // The early check passes on the loopback page origin; the route then
    // moves to a plaintext LAN address while auth is resolved.
    authHeader.mockImplementationOnce(() => {
      setActiveHostBaseUrl('host-b', 'http://192.168.1.5:8080')
      return { Authorization: 'Bearer test-host-token' }
    })
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: true,
      json: async () => ({ success: true })
    } as Response)
    try {
      await expect(factoryKeyApi.save(config, 'fk-example')).rejects.toThrow(
        'Connect to Troupe over HTTPS to send a Factory API key.'
      )
      expect(fetchSpy).not.toHaveBeenCalled()
    } finally {
      __resetActiveHostRouteForTesting()
      __resetHostAuthenticationForTesting()
      fetchSpy.mockRestore()
    }
  })

  it('targets the active saved host route instead of window.location.origin when switched to host B', async () => {
    isTauriContext.mockReturnValue(false)
    setActiveHostId('host-b')
    setActiveHostBaseUrl('host-b', 'https://host-b.example')
    const fetchSpy = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce({
        ok: true,
        json: async () => ({ configured: true })
      } as Response)
      .mockResolvedValueOnce({
        ok: true,
        json: async () => ({ success: true })
      } as Response)
    try {
      expect(await factoryKeyApi.status()).toBe(true)
      await factoryKeyApi.save(config, 'fk-host-b')
      expect(fetchSpy.mock.calls[0]?.[0]).toBe('https://host-b.example/acp/factory-key')
      expect(fetchSpy.mock.calls[1]?.[0]).toBe('https://host-b.example/acp/factory-key')
    } finally {
      __resetActiveHostRouteForTesting()
      __resetHostAuthenticationForTesting()
      fetchSpy.mockRestore()
    }
  })

  describe('through a Troupe Connect relay', () => {
    function adoptRelay(health: () => Response): ReturnType<typeof vi.spyOn> {
      isTauriContext.mockReturnValue(false)
      setActiveRemoteRoute({
        hostId: 'host-1',
        hostPublicSpki: 'spki',
        route: { url: 'https://connect.example', kind: 'relay' }
      })
      setActiveRemoteDeviceSession('host-1', 'device-session', Date.now() + 600_000)
      return vi
        .spyOn(globalThis, 'fetch')
        .mockImplementation(async (input) =>
          String(input).endsWith('/health')
            ? health()
            : new Response(JSON.stringify({ configured: true }), { status: 200 })
        )
    }

    afterEach(() => {
      __resetActiveRemoteRouteForTesting()
      vi.restoreAllMocks()
    })

    const e2eeOnly = () =>
      new Response(JSON.stringify({ success: false, code: 'E2EE_ONLY', error: 'E2EE only' }), {
        status: 403
      })

    it('explains an E2EE-only computer instead of asking to sign in, and sends no key', async () => {
      const fetchSpy = adoptRelay(e2eeOnly)
      await expect(factoryKeyApi.save(config, 'fk-example')).rejects.toThrow(
        'only accepts end-to-end encrypted connections'
      )
      expect(
        fetchSpy.mock.calls.filter(([input]) => String(input).includes('/acp/factory-key'))
      ).toHaveLength(0)
    })

    it('does not report an E2EE-only computer as having no key configured', async () => {
      adoptRelay(e2eeOnly)
      await expect(factoryKeyApi.status()).rejects.toThrow(
        'only accepts end-to-end encrypted connections'
      )
    })

    it('asks to try again while relay admission is not confirmed', async () => {
      adoptRelay(() => new Response('{}', { status: 502 }))
      await expect(factoryKeyApi.save(config, 'fk-example')).rejects.toThrow(
        'Could not confirm that the Troupe Connect relay accepts this request yet'
      )
    })
  })
})
