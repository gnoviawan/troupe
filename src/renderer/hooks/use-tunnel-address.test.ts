import { act, renderHook, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useTunnelAddress } from './use-tunnel-address'

const { invoke, request, setStatus, runtime } = vi.hoisted(() => ({
  runtime: { desktop: true },
  invoke: vi.fn(),
  request: vi.fn(),
  setStatus: vi.fn()
}))
vi.mock('@/lib/ipc/tauri', () => ({ invokeIpc: invoke }))
vi.mock('@/lib/tauri-runtime', () => ({ isTauriContext: () => runtime.desktop }))
vi.mock('@/lib/ipc/http', () => ({
  postJson: request,
  serverBase: () => '',
  bodyToResult: (value: unknown) => value
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))
vi.mock('@/stores/remote-status-store', () => ({
  useRemoteStatusStore: { getState: () => ({ setStatus }) }
}))

beforeEach(() => {
  vi.clearAllMocks()
  runtime.desktop = true
  window.localStorage.clear()
})

describe('host-backed tunnel selection', () => {
  it('loads the persisted selection and sends the exact named IPC payload', async () => {
    invoke.mockResolvedValueOnce({
      success: true,
      data: { tunnelMode: { mode: 'external', url: 'https://saved.example' } }
    })
    const { result } = renderHook(() => useTunnelAddress())
    await waitFor(() => expect(result.current.loading).toBe(false))
    expect(result.current.saved).toEqual({ mode: 'external', url: 'https://saved.example' })
    invoke.mockResolvedValueOnce({
      success: true,
      data: { running: true, tunnelUrl: 'https://troupe.example.com#token=private' }
    })
    invoke.mockResolvedValueOnce({
      success: true,
      data: {
        tunnelMode: {
          mode: 'named',
          tunnelId: 'abc',
          credentialsFile: '/host/credentials.json',
          hostname: 'troupe.example.com'
        },
        tunnelUrl: 'https://troupe.example.com#token=private'
      }
    })
    await act(async () => {
      await result.current.save({
        mode: 'named',
        tunnelId: 'abc',
        credentialsFile: '/host/credentials.json',
        hostname: 'troupe.example.com'
      })
    })
    expect(invoke).toHaveBeenCalledWith('remote_server_start', {
      tunnelMode: {
        mode: 'named',
        tunnelId: 'abc',
        credentialsFile: '/host/credentials.json',
        hostname: 'troupe.example.com'
      },
      allowWrites: false
    })
    expect(result.current.shareUrl).toBe('https://troupe.example.com#token=private')
    expect(setStatus).toHaveBeenCalledOnce()
  })
  it('fails closed on a load error', async () => {
    invoke.mockResolvedValueOnce({ success: false, error: 'corrupt saved routes' })
    const { result } = renderHook(() => useTunnelAddress())
    await waitFor(() => expect(result.current.loading).toBe(false))
    expect(result.current.error).toBe('Could not load the tunnel address.')
  })
})

describe('standalone HTTP tunnel controls', () => {
  it('loads and saves through the guarded standalone endpoints', async () => {
    runtime.desktop = false
    window.localStorage.setItem('termul.webAuthToken', 'browser-token')
    request.mockResolvedValue({
      success: true,
      data: {
        tunnelMode: { mode: 'external', url: 'https://x.example' },
        tunnel: 'https://x.example'
      }
    })
    const { result } = renderHook(() => useTunnelAddress())
    await waitFor(() => expect(result.current.loading).toBe(false))
    expect(request).toHaveBeenCalledWith('/server/tunnel/status', {})
    await act(async () => {
      await result.current.save({ mode: 'external', url: 'https://x.example' })
    })
    expect(request).toHaveBeenCalledWith('/server/tunnel', {
      mode: 'external',
      url: 'https://x.example'
    })
    expect(result.current.shareUrl).toBe('https://x.example#token=browser-token')
  })

  it('exposes the Connect address choice and requests it without a token', async () => {
    runtime.desktop = false
    const connectTunnel = {
      available: true,
      hostname: '0123456789abcdef.usetroupe.dev',
      unavailableReason: null
    }
    request.mockResolvedValue({
      success: true,
      data: { tunnelMode: { mode: 'quick' }, tunnel: null, connectTunnel }
    })
    const { result } = renderHook(() => useTunnelAddress())
    await waitFor(() => expect(result.current.connectTunnel).toEqual(connectTunnel))
    await act(async () => {
      await result.current.save({ mode: 'managed' })
    })
    expect(request).toHaveBeenCalledWith('/server/tunnel', { mode: 'managed' })
  })

  it('keeps the ordinary QR fallback when the standalone status read fails', async () => {
    runtime.desktop = false
    request.mockResolvedValue({ success: false, error: 'read-only client' })
    const { result } = renderHook(() => useTunnelAddress())
    await waitFor(() => expect(result.current.loading).toBe(false))
    expect(result.current.error).toBeNull()
    expect(result.current.shareUrl).toBeNull()
  })
  it('does not load while its popover is closed', () => {
    const previous = invoke.mock.calls.length
    renderHook(() => useTunnelAddress(false))
    expect(invoke.mock.calls.length).toBe(previous)
  })
})

it('clears a stopped tunnel URL in a mounted panel', async () => {
  runtime.desktop = false
  window.localStorage.setItem('termul.webAuthToken', 'browser-token')
  request.mockResolvedValueOnce({
    success: true,
    data: {
      tunnelMode: { mode: 'external', url: 'https://x.example' },
      tunnel: 'https://x.example'
    }
  })
  request.mockResolvedValue({
    success: true,
    data: { tunnelMode: { mode: 'external', url: 'https://x.example' }, tunnel: null }
  })
  const { result } = renderHook(() => useTunnelAddress())
  await waitFor(() => expect(result.current.shareUrl).toBe('https://x.example#token=browser-token'))
  await waitFor(() => expect(result.current.shareUrl).toBeNull(), { timeout: 4500 })
})

it('resolves a persisted Named auxiliary listener on a fresh administrator mount', async () => {
  runtime.desktop = false
  request.mockResolvedValue({
    success: true,
    data: {
      tunnelMode: {
        mode: 'named',
        tunnelId: 'abc',
        credentialsFile: '/host/c.json',
        hostname: 'troupe.example.com'
      },
      tunnel: 'https://troupe.example.com'
    }
  })
  const fetchMock = vi.fn().mockResolvedValue({
    json: async () => ({
      success: true,
      data: { tunnel: 'https://troupe.example.com#token=auxiliary-token' }
    })
  })
  vi.stubGlobal('fetch', fetchMock)
  const { result } = renderHook(() => useTunnelAddress(true, 'host-proof'))
  await waitFor(() =>
    expect(result.current.shareUrl).toBe('https://troupe.example.com#token=auxiliary-token')
  )
  expect(fetchMock).toHaveBeenCalledWith('/server/tunnel/share', {
    method: 'POST',
    headers: expect.objectContaining({ 'x-troupe-host-local': 'host-proof' })
  })
  vi.unstubAllGlobals()
})
