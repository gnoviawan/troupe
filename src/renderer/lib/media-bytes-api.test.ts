import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  isTauriContext: vi.fn(() => false),
  logFrontendError: vi.fn(() => Promise.resolve()),
  callHostWs: vi.fn()
}))

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))
vi.mock('./tauri-runtime', () => ({ isTauriContext: () => mocks.isTauriContext() }))
vi.mock('./log-api', () => ({ logFrontendError: mocks.logFrontendError }))
vi.mock('./web-auth-token', () => ({ authHeader: () => ({ Authorization: 'Bearer t0ken' }) }))
vi.mock('./acp-transport', () => ({ getAcpTransport: () => ({ callHostWs: mocks.callHostWs }) }))

import { setActiveHostBaseUrl } from './active-host-base'
import {
  __resetActiveRemoteRouteForTesting,
  setActiveRemoteDeviceSession,
  setActiveRemoteRoute
} from './active-remote-route'
import { __resetHostAuthenticationForTesting, setActiveHostId } from './host-context'
import { MEDIA_WINDOW_BYTES, readMediaBytes } from './media-bytes-api'

/** jsdom's Blob lacks `arrayBuffer()`; a fetch Response's Blob is Node's and has it. */
function blobText(blob: Blob): Promise<string> {
  if (typeof blob.arrayBuffer === 'function') {
    return blob.arrayBuffer().then((buffer) => new TextDecoder().decode(buffer))
  }
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result))
    reader.onerror = () => reject(reader.error)
    reader.readAsText(blob)
  })
}

describe('readMediaBytes on desktop', () => {
  beforeEach(() => {
    mocks.isTauriContext.mockReturnValue(true)
    mocks.invoke.mockReset()
    mocks.logFrontendError.mockClear()
  })

  it('wraps the command bytes in a Blob typed by the extension', async () => {
    mocks.invoke.mockResolvedValueOnce(new Uint8Array([65, 66, 67]).buffer)

    const result = await readMediaBytes('/proj/out/clip.webm')

    expect(mocks.invoke).toHaveBeenCalledWith('read_media_bytes', { path: '/proj/out/clip.webm' })
    if (!result.success) throw new Error(result.error)
    expect(result.data.type).toBe('video/webm')
    expect(await blobText(result.data)).toBe('ABC')
    expect(mocks.logFrontendError).not.toHaveBeenCalled()
  })

  it('maps the rejected error object to its code and logs the basename', async () => {
    mocks.invoke.mockRejectedValueOnce({ code: 'FILE_TOO_LARGE', message: 'file too large' })

    const result = await readMediaBytes('/home/u/secret-dir/huge.png')

    expect(result).toEqual({ success: false, error: 'file too large', code: 'FILE_TOO_LARGE' })
    expect(mocks.logFrontendError).toHaveBeenCalledWith({
      level: 'warn',
      source: 'mediaBytes.read',
      message: "Failed to read media 'huge.png' (FILE_TOO_LARGE)"
    })
  })

  it('surfaces the size and limit of a FILE_TOO_LARGE rejection', async () => {
    mocks.invoke.mockRejectedValueOnce({
      code: 'FILE_TOO_LARGE',
      message: 'file too large (31457280 bytes, max 26214400)',
      size: 31457280,
      limit: 26214400
    })

    expect(await readMediaBytes('/proj/big.png')).toEqual({
      success: false,
      error: 'file too large (31457280 bytes, max 26214400)',
      code: 'FILE_TOO_LARGE',
      size: 31457280,
      limit: 26214400
    })
  })

  it('maps a code this client does not know to READ_ERROR and keeps the message', async () => {
    mocks.invoke.mockRejectedValueOnce({ code: 'QUOTA_EXCEEDED', message: 'disk quota hit' })

    expect(await readMediaBytes('/proj/a.png')).toEqual({
      success: false,
      error: 'disk quota hit',
      code: 'READ_ERROR'
    })
  })

  it('maps an IPC fault without a code to INVOKE_ERROR', async () => {
    mocks.invoke.mockRejectedValueOnce(new Error('command read_media_bytes not found'))

    expect(await readMediaBytes('/a.png')).toEqual({
      success: false,
      error: 'command read_media_bytes not found',
      code: 'INVOKE_ERROR'
    })
  })
})

describe('readMediaBytes on web', () => {
  const fetchMock = vi.fn()

  beforeEach(() => {
    mocks.isTauriContext.mockReturnValue(false)
    mocks.logFrontendError.mockClear()
    fetchMock.mockReset()
    vi.stubGlobal('fetch', fetchMock)
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.useRealTimers()
  })

  it('fetches /fs/raw with the bearer header and returns the body blob', async () => {
    fetchMock.mockResolvedValueOnce(
      new Response(new Uint8Array([80, 78, 71]), { headers: { 'content-type': 'image/png' } })
    )

    const result = await readMediaBytes('/proj/my chart.png')

    const [url, init] = fetchMock.mock.calls[0]
    expect(url).toBe(
      `${window.location.origin}/fs/raw?path=%2Fproj%2Fmy%20chart.png&offset=0&length=${MEDIA_WINDOW_BYTES}`
    )
    expect(init.headers).toEqual({ Authorization: 'Bearer t0ken' })
    if (!result.success) throw new Error(result.error)
    expect(result.data.type).toBe('image/png')
    expect(await blobText(result.data)).toBe('PNG')
  })

  it('keeps the server code from a non-2xx failure body', async () => {
    fetchMock.mockResolvedValueOnce(
      new Response(
        JSON.stringify({
          success: false,
          error: 'not a supported image',
          code: 'UNSUPPORTED_MEDIA'
        }),
        { status: 415, headers: { 'content-type': 'application/json' } }
      )
    )

    expect(await readMediaBytes('/proj/notes.txt')).toEqual({
      success: false,
      error: 'not a supported image',
      code: 'UNSUPPORTED_MEDIA'
    })
    expect(mocks.logFrontendError).toHaveBeenCalledWith({
      level: 'warn',
      source: 'mediaBytes.read',
      message: "Failed to read media 'notes.txt' (UNSUPPORTED_MEDIA)"
    })
  })

  it('surfaces the size and limit from a 413 body', async () => {
    fetchMock.mockResolvedValueOnce(
      new Response(
        JSON.stringify({
          success: false,
          error: 'file too large (26214401 bytes, max 26214400)',
          code: 'FILE_TOO_LARGE',
          size: 26214401,
          limit: 26214400
        }),
        { status: 413, headers: { 'content-type': 'application/json' } }
      )
    )

    expect(await readMediaBytes('/proj/huge.png')).toEqual({
      success: false,
      error: 'file too large (26214401 bytes, max 26214400)',
      code: 'FILE_TOO_LARGE',
      size: 26214401,
      limit: 26214400
    })
  })

  it('maps an unknown wire code to READ_ERROR and keeps the message', async () => {
    fetchMock.mockResolvedValueOnce(
      new Response(JSON.stringify({ success: false, error: 'teapot', code: 'I_AM_A_TEAPOT' }), {
        status: 418,
        headers: { 'content-type': 'application/json' }
      })
    )

    expect(await readMediaBytes('/proj/a.png')).toEqual({
      success: false,
      error: 'teapot',
      code: 'READ_ERROR'
    })
  })

  it('maps a non-2xx response without a failure body to NETWORK_ERROR', async () => {
    fetchMock.mockResolvedValueOnce(
      new Response('<html>bad gateway</html>', { status: 502, statusText: 'Bad Gateway' })
    )

    expect(await readMediaBytes('/proj/a.png')).toEqual({
      success: false,
      error: 'HTTP 502 Bad Gateway',
      code: 'NETWORK_ERROR'
    })
  })

  function partial(bytes: Uint8Array): Response {
    return new Response(bytes, { status: 206, headers: { 'content-type': 'video/mp4' } })
  }

  function windowOffsets(): number[] {
    return fetchMock.mock.calls.map(([url]) =>
      Number(new URL(String(url)).searchParams.get('offset'))
    )
  }

  it('reads a large file window by window and joins the pieces', async () => {
    fetchMock
      .mockResolvedValueOnce(partial(new Uint8Array(MEDIA_WINDOW_BYTES).fill(65)))
      .mockResolvedValueOnce(partial(new Uint8Array(MEDIA_WINDOW_BYTES).fill(66)))
      .mockResolvedValueOnce(partial(new Uint8Array([67, 67, 67])))

    const result = await readMediaBytes('/proj/clip.mp4')

    expect(windowOffsets()).toEqual([0, MEDIA_WINDOW_BYTES, 2 * MEDIA_WINDOW_BYTES])
    if (!result.success) throw new Error(result.error)
    expect(result.data.size).toBe(2 * MEDIA_WINDOW_BYTES + 3)
    expect(result.data.type).toBe('video/mp4')
    expect(
      (await blobText(result.data)).slice(MEDIA_WINDOW_BYTES - 1, MEDIA_WINDOW_BYTES + 1)
    ).toBe('AB')
  })

  it('stops at 416 when the file ends exactly on a window boundary', async () => {
    fetchMock
      .mockResolvedValueOnce(partial(new Uint8Array(MEDIA_WINDOW_BYTES).fill(65)))
      .mockResolvedValueOnce(new Response(null, { status: 416 }))

    const result = await readMediaBytes('/proj/clip.mp4')

    expect(windowOffsets()).toEqual([0, MEDIA_WINDOW_BYTES])
    if (!result.success) throw new Error(result.error)
    expect(result.data.size).toBe(MEDIA_WINDOW_BYTES)
  })

  it('takes a 200 as the whole file, as a host without windows answers', async () => {
    fetchMock.mockResolvedValueOnce(
      new Response(new Uint8Array(MEDIA_WINDOW_BYTES + 5).fill(65), {
        headers: { 'content-type': 'video/mp4' }
      })
    )

    const result = await readMediaBytes('/proj/clip.mp4')

    expect(fetchMock).toHaveBeenCalledTimes(1)
    if (!result.success) throw new Error(result.error)
    expect(result.data.size).toBe(MEDIA_WINDOW_BYTES + 5)
  })

  it('fails the read when a later window fails', async () => {
    fetchMock
      .mockResolvedValueOnce(partial(new Uint8Array(MEDIA_WINDOW_BYTES).fill(65)))
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({ success: false, error: 'file not found', code: 'NOT_FOUND' }),
          {
            status: 404
          }
        )
      )

    expect(await readMediaBytes('/proj/clip.mp4')).toEqual({
      success: false,
      error: 'file not found',
      code: 'NOT_FOUND'
    })
  })

  it('fails instead of joining windows from two computers', async () => {
    setActiveHostId('host-a')
    fetchMock.mockImplementationOnce(async () => {
      setActiveHostId('host-b')
      return partial(new Uint8Array(MEDIA_WINDOW_BYTES).fill(65))
    })

    const result = await readMediaBytes('/proj/clip.mp4')

    __resetHostAuthenticationForTesting()
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(result).toEqual({
      success: false,
      error: 'Switched to another computer during the read; open the file again',
      code: 'NETWORK_ERROR'
    })
  })

  it('maps a thrown fetch to NETWORK_ERROR', async () => {
    fetchMock.mockRejectedValueOnce(new TypeError('Failed to fetch'))

    expect(await readMediaBytes('/proj/a.png')).toEqual({
      success: false,
      error: 'Failed to fetch',
      code: 'NETWORK_ERROR'
    })
  })

  it('aborts a request the server never answers after 30s', async () => {
    vi.useFakeTimers()
    fetchMock.mockImplementationOnce(
      (_url: string, init: RequestInit) =>
        new Promise((_resolve, reject) => {
          init.signal?.addEventListener('abort', () => reject(init.signal?.reason))
        })
    )

    const pending = readMediaBytes('/proj/clip.mp4')
    await vi.advanceTimersByTimeAsync(30_000)

    expect(await pending).toEqual({
      success: false,
      error: 'readMediaBytes timed out',
      code: 'NETWORK_ERROR'
    })
  })
})

describe('readMediaBytes through a Troupe Connect relay', () => {
  const fetchMock = vi.fn()
  const path = '/root/proj/frame-01.png'
  const rawPath = `/fs/raw?path=${encodeURIComponent(path)}&offset=0&length=${MEDIA_WINDOW_BYTES}`

  function adoptRelay(health: Response): void {
    setActiveHostId('host-1')
    setActiveHostBaseUrl('host-1', 'https://connect.example')
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'spki',
      route: { url: 'https://connect.example', kind: 'relay' }
    })
    setActiveRemoteDeviceSession('host-1', 'device-session', Date.now() + 600_000)
    fetchMock.mockImplementation(async (input: string) => {
      if (input.endsWith('/health')) return health
      if (input.startsWith('https://connect.example/v1/relay/host-1/fs/raw')) {
        return new Response(new Uint8Array([80, 78, 71]), {
          headers: { 'content-type': 'image/png' }
        })
      }
      return new Response(JSON.stringify({ error: 'Not found', code: 'NOT_FOUND' }), {
        status: 404
      })
    })
  }

  beforeEach(() => {
    mocks.isTauriContext.mockReturnValue(false)
    mocks.callHostWs.mockReset()
    fetchMock.mockReset()
    vi.stubGlobal('fetch', fetchMock)
  })

  afterEach(() => {
    __resetActiveRemoteRouteForTesting()
    __resetHostAuthenticationForTesting()
    setActiveHostBaseUrl('host-1', null)
    vi.unstubAllGlobals()
  })

  it('reads through the relay endpoint with the device session', async () => {
    adoptRelay(new Response('ok', { status: 200 }))

    const result = await readMediaBytes(path)

    const raw = fetchMock.mock.calls.find(([input]) => String(input).includes('/fs/raw'))
    expect(raw?.[0]).toBe(`https://connect.example/v1/relay/host-1${rawPath}`)
    expect(raw?.[1].headers).toEqual({ Authorization: 'Bearer device-session' })
    if (!result.success) throw new Error(`${result.code}: ${result.error}`)
    expect(await blobText(result.data)).toBe('PNG')
  })

  it('reads over the encrypted socket when the computer is E2EE-only', async () => {
    adoptRelay(
      new Response(JSON.stringify({ success: false, code: 'E2EE_ONLY', error: 'E2EE only' }), {
        status: 403
      })
    )
    mocks.callHostWs.mockResolvedValueOnce({
      status: 200,
      headers: { 'content-type': 'image/png' },
      bodyB64: btoa('PNG')
    })

    const result = await readMediaBytes(path)

    expect(mocks.callHostWs).toHaveBeenCalledWith('http.invoke', {
      method: 'GET',
      path: rawPath,
      headers: {}
    })
    expect(fetchMock.mock.calls.some(([input]) => String(input).includes('/fs/raw'))).toBe(false)
    if (!result.success) throw new Error(`${result.code}: ${result.error}`)
    expect(await blobText(result.data)).toBe('PNG')
  })
})
