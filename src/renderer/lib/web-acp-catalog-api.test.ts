import { beforeEach, describe, expect, it, vi } from 'vitest'

// Mock isTauriContext to return false so the adapter uses fetch
vi.mock('@/lib/tauri-runtime', () => ({
  isTauriContext: () => false
}))

import { _resetCatalogCacheForTesting } from './acp-catalog-cache'
import { setActiveRemoteRoute } from './active-remote-route'
import { webAcpCatalogApi } from './web-acp-catalog-api'

const { listCatalog, setCatalogOptIn } = vi.hoisted(() => ({
  listCatalog: vi.fn(),
  setCatalogOptIn: vi.fn()
}))
vi.mock('./acp-transport', () => ({
  getAcpTransport: () => ({ listCatalog, setCatalogOptIn })
}))

describe('webAcpCatalogApi', () => {
  const fetchMock = vi.fn()

  beforeEach(() => {
    // #844: listCatalog now memoizes — start every case from a cold cache.
    _resetCatalogCacheForTesting()
    setActiveRemoteRoute(null)
    listCatalog.mockReset()
    setCatalogOptIn.mockReset()
    fetchMock.mockReset()
    vi.stubGlobal('fetch', fetchMock)
    vi.stubGlobal('window', { location: { origin: 'http://localhost:8080' } })
  })

  function connectRelay(hostId: string): void {
    setActiveRemoteRoute({
      hostId,
      hostPublicSpki: 'key',
      route: { kind: 'relay', url: 'https://connect.example.test' }
    })
  }

  it('reads a relayed catalog over the control socket without a plaintext HTTP probe', async () => {
    connectRelay('home')
    const catalog = { host: {}, agents: [{ id: 'codex', source: 'registry' }] }
    listCatalog.mockResolvedValue(catalog)

    expect(await webAcpCatalogApi.listCatalog(true)).toEqual({ success: true, data: catalog })
    expect(listCatalog).toHaveBeenCalledWith(true)
    expect(await webAcpCatalogApi.isCatalogOptedIn()).toEqual({ success: true, data: true })
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('reads the new relay host catalog when switching computers', async () => {
    connectRelay('home')
    listCatalog.mockResolvedValueOnce({ host: {}, agents: [{ id: 'codex' }] })
    await webAcpCatalogApi.listCatalog()

    connectRelay('vm')
    const vmCatalog = { host: {}, agents: [{ id: 'claude' }] }
    listCatalog.mockResolvedValueOnce(vmCatalog)
    expect(await webAcpCatalogApi.listCatalog()).toEqual({ success: true, data: vmCatalog })
  })

  it('sends a catalog preference change over the relay control socket', async () => {
    connectRelay('home')

    expect(await webAcpCatalogApi.setCatalogOptIn(true)).toMatchObject({ success: true })
    expect(setCatalogOptIn).toHaveBeenCalledWith(true)
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('listCatalog hits GET /acp/catalog and maps IpcBody success', async () => {
    const catalog: AcpCatalog = {
      host: {
        os: 'linux',
        arch: 'x86_64',
        runtimes: { npx: true, uvx: false, node: true, bun: false, python3: true }
      },
      agents: []
    }
    fetchMock.mockResolvedValueOnce({
      ok: true,
      json: async () => ({ success: true, data: catalog })
    })

    const result = await webAcpCatalogApi.listCatalog()

    expect(fetchMock).toHaveBeenCalledWith(
      'http://localhost:8080/acp/catalog',
      expect.objectContaining({ method: 'GET' })
    )
    expect(result.success).toBe(true)
    expect(result.data).toEqual(catalog)
  })

  it('listCatalog appends ?refresh=true when refresh is true', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      json: async () => ({ success: true, data: { host: {}, agents: [] } })
    })

    await webAcpCatalogApi.listCatalog(true)

    expect(fetchMock).toHaveBeenCalledWith(
      'http://localhost:8080/acp/catalog?refresh=true',
      expect.objectContaining({ method: 'GET' })
    )
  })

  it('listCatalog maps non-2xx HTTP to NETWORK_ERROR', async () => {
    fetchMock.mockResolvedValueOnce({ ok: false, status: 500, statusText: 'Internal Server Error' })

    const result = await webAcpCatalogApi.listCatalog()

    expect(result.success).toBe(false)
    expect(result.code).toBe('NETWORK_ERROR')
  })

  it('listCatalog maps fetch throw to NETWORK_ERROR', async () => {
    fetchMock.mockRejectedValueOnce(new Error('network down'))

    const result = await webAcpCatalogApi.listCatalog()

    expect(result.success).toBe(false)
    expect(result.code).toBe('NETWORK_ERROR')
  })

  it('listCatalog preserves a structured failure body on non-2xx (web auth gate 401)', async () => {
    // The auth gate answers 401 with a valid IpcBody — the adapter must keep
    // the server's code/message instead of collapsing to NETWORK_ERROR.
    fetchMock.mockResolvedValueOnce({
      ok: false,
      status: 401,
      statusText: 'Unauthorized',
      json: async () => ({ success: false, error: 'Unauthorized', code: 'UNAUTHORIZED' })
    })

    const result = await webAcpCatalogApi.listCatalog()

    expect(result).toEqual({ success: false, error: 'Unauthorized', code: 'UNAUTHORIZED' })
  })

  it('listCatalog falls back to NETWORK_ERROR when a non-2xx body is not a valid IpcBody', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: false,
      status: 502,
      statusText: 'Bad Gateway',
      json: async () => ({})
    })

    const result = await webAcpCatalogApi.listCatalog()

    expect(result.success).toBe(false)
    expect(result.code).toBe('NETWORK_ERROR')
  })

  it('setCatalogOptIn hits POST /acp/catalog/opt-in with enabled body', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      json: async () => ({ success: true, data: null })
    })

    const result = await webAcpCatalogApi.setCatalogOptIn(true)

    expect(fetchMock).toHaveBeenCalledWith(
      'http://localhost:8080/acp/catalog/opt-in',
      expect.objectContaining({
        method: 'POST',
        body: JSON.stringify({ enabled: true })
      })
    )
    expect(result.success).toBe(true)
  })

  it('setCatalogOptIn maps IpcBody error', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      json: async () => ({
        success: false,
        error: 'store unavailable',
        code: 'ACP_CATALOG_UNAVAILABLE'
      })
    })

    const result = await webAcpCatalogApi.setCatalogOptIn(false)

    expect(result.success).toBe(false)
    expect(result.code).toBe('ACP_CATALOG_UNAVAILABLE')
  })

  it('isCatalogOptedIn derives from listCatalog (registry entries present)', async () => {
    fetchMock.mockResolvedValueOnce({
      ok: true,
      json: async () => ({
        success: true,
        data: {
          host: {},
          agents: [
            { id: 'a', source: 'bundled' },
            { id: 'b', source: 'registry' }
          ]
        }
      })
    })

    const result = await webAcpCatalogApi.isCatalogOptedIn()

    expect(result.success).toBe(true)
    expect(result.data).toBe(true)
  })
})
