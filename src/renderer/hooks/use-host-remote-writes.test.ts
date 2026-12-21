import type { RemoteStatus } from '@shared/types/ipc.types'
import { act, renderHook, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useRemoteStatusStore } from '@/stores/remote-status-store'
import {
  applyDesktopRemoteWrites,
  HOST_REMOTE_WRITES_HOST_ONLY,
  useHostRemoteWrites,
  useSetHostRemoteWrites
} from './use-host-remote-writes'

// Moved from the deleted TroupeConnectSettings test (#2842): the page's
// "Let my devices make changes" switch writes through this hook.
const { postJson } = vi.hoisted(() => ({ postJson: vi.fn() }))
vi.mock('@/lib/tauri-runtime', async () => {
  const actual = await vi.importActual<typeof import('@/lib/tauri-runtime')>('@/lib/tauri-runtime')
  return { ...actual, isTauriContext: () => false }
})
vi.mock('@/lib/ipc/http', async () => {
  const actual = await vi.importActual<typeof import('@/lib/ipc/http')>('@/lib/ipc/http')
  return { ...actual, postJson, serverBase: () => '' }
})
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
const { remoteServerApi } = vi.hoisted(() => ({
  remoteServerApi: { start: vi.fn(), stop: vi.fn(), status: vi.fn() }
}))
vi.mock('@/lib/tauri-remote-api', () => ({ remoteServerApi }))

describe('host remote writes (web)', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    postJson.mockResolvedValue({ success: true, data: { remoteWrites: false } })
  })
  afterEach(() => {
    window.sessionStorage.removeItem('troupe.hostLocalToken')
    vi.restoreAllMocks()
  })

  it('sends the host-local credential to /server/remote-writes and every reader sees the new value', async () => {
    window.sessionStorage.setItem('troupe.hostLocalToken', 'host-local-proof')
    const sent: Array<{ url: string; headers: Record<string, string>; body: unknown }> = []
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input)
      const body = JSON.parse(String(init?.body)) as { allowWrites: boolean }
      sent.push({ url, headers: init?.headers as Record<string, string>, body })
      return new Response(
        JSON.stringify({ success: true, data: { remoteWrites: body.allowWrites } }),
        { headers: { 'content-type': 'application/json' } }
      )
    })
    const reader = renderHook(() => useHostRemoteWrites(true))
    await waitFor(() => expect(reader.result.current).toBe(false))
    const { result } = renderHook(() => useSetHostRemoteWrites())
    expect(result.current.unavailableReason).toBeNull()
    await act(async () => {
      await result.current.setAllowWrites(true)
    })
    expect(sent).toHaveLength(1)
    expect(sent[0].url.endsWith('/server/remote-writes')).toBe(true)
    expect(sent[0].body).toEqual({ allowWrites: true })
    expect(sent[0].headers['x-troupe-host-local']).toBe('host-local-proof')
    expect(postJson).not.toHaveBeenCalledWith('/server/remote-writes', expect.anything())
    expect(reader.result.current).toBe(true)
    expect(result.current.error).toBeNull()
  })

  it('is unavailable, with the reason, in a browser without the host-local credential', async () => {
    const fetchSpy = vi.spyOn(globalThis, 'fetch')
    const { result } = renderHook(() => useSetHostRemoteWrites())
    expect(result.current.unavailableReason).toBe(HOST_REMOTE_WRITES_HOST_ONLY)
    let ok = true
    await act(async () => {
      ok = await result.current.setAllowWrites(true)
    })
    expect(ok).toBe(false)
    expect(fetchSpy).not.toHaveBeenCalled()
  })

  it('resolves true once the host has the new value, false when the host refuses', async () => {
    window.sessionStorage.setItem('troupe.hostLocalToken', 'host-local-proof')
    vi.spyOn(globalThis, 'fetch').mockResolvedValueOnce(
      new Response(JSON.stringify({ success: false, error: 'refused', code: 'FORBIDDEN' }), {
        headers: { 'content-type': 'application/json' }
      })
    )
    const { result } = renderHook(() => useSetHostRemoteWrites())
    let ok = true
    await act(async () => {
      ok = await result.current.setAllowWrites(false)
    })
    expect(ok).toBe(false)
    expect(result.current.error).toBe('refused')
  })

  it('a change out from one control shows as saving in every other, until the host answers', async () => {
    window.sessionStorage.setItem('troupe.hostLocalToken', 'host-local-proof')
    let answer = (): void => {}
    vi.spyOn(globalThis, 'fetch').mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          answer = () =>
            resolve(
              new Response(JSON.stringify({ success: true, data: { remoteWrites: false } }), {
                headers: { 'content-type': 'application/json' }
              })
            )
        })
    )
    // Settings' switch, and setup's own control.
    const settings = renderHook(() => useSetHostRemoteWrites())
    const setup = renderHook(() => useSetHostRemoteWrites())
    let done: Promise<boolean> = Promise.resolve(false)
    act(() => {
      done = settings.result.current.setAllowWrites(false)
    })
    await waitFor(() => expect(setup.result.current.saving).toBe(true))
    expect(settings.result.current.saving).toBe(true)
    await act(async () => {
      answer()
      await done
    })
    expect(setup.result.current.saving).toBe(false)
    expect(settings.result.current.saving).toBe(false)
  })
})

describe('applyDesktopRemoteWrites (desktop, #2859 review)', () => {
  const RUNNING: RemoteStatus = {
    running: true,
    url: 'http://0.0.0.0:5123',
    port: 5123,
    bindMode: 'all',
    bindHost: '0.0.0.0',
    tunnelUrl: 'https://a.trycloudflare.com',
    allowWrites: false,
    remotePolicy: 'unrestricted'
  }
  const ok = (data: RemoteStatus) => ({ success: true as const, data })
  const fail = (error: string) => ({ success: false as const, error, code: 'X' })

  beforeEach(() => {
    vi.clearAllMocks()
    useRemoteStatusStore.setState({ status: RUNNING, allowWritesChoice: false })
    remoteServerApi.stop.mockResolvedValue(ok({ ...RUNNING, running: false }))
  })

  it('keeps Same Wi-Fi: the restart passes the running bind mode', async () => {
    remoteServerApi.start.mockResolvedValueOnce(ok({ ...RUNNING, allowWrites: true }))
    await applyDesktopRemoteWrites(true)
    expect(remoteServerApi.start).toHaveBeenCalledWith({ bindMode: 'all', allowWrites: true })
    expect(useRemoteStatusStore.getState().status?.allowWrites).toBe(true)
  })

  it('a failed start brings the previous listener back and reports the failure', async () => {
    remoteServerApi.start
      .mockResolvedValueOnce(fail('port busy'))
      .mockResolvedValueOnce(ok(RUNNING))
    await expect(applyDesktopRemoteWrites(true)).rejects.toThrow('port busy')
    expect(remoteServerApi.start).toHaveBeenNthCalledWith(2, {
      bindMode: 'all',
      allowWrites: false
    })
    expect(useRemoteStatusStore.getState().status?.running).toBe(true)
    expect(useRemoteStatusStore.getState().allowWritesChoice).toBe(false)
  })

  it('names a failed restore and says remote access is off', async () => {
    remoteServerApi.start
      .mockResolvedValueOnce(fail('port busy'))
      .mockResolvedValueOnce(fail('still busy'))
    await expect(applyDesktopRemoteWrites(true)).rejects.toThrow(
      "The change didn't start (port busy), and the previous settings couldn't start again (still busy). Remote access is off."
    )
    expect(useRemoteStatusStore.getState().status?.running).toBe(false)
  })

  it('stopped: only the next start level changes', async () => {
    useRemoteStatusStore.setState({ status: { ...RUNNING, running: false } })
    await applyDesktopRemoteWrites(true)
    expect(remoteServerApi.stop).not.toHaveBeenCalled()
    expect(remoteServerApi.start).not.toHaveBeenCalled()
    expect(useRemoteStatusStore.getState().allowWritesChoice).toBe(true)
  })
})
