import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { callHostWs } = vi.hoisted(() => ({
  callHostWs: vi.fn<(type: string, payload: Record<string, unknown>) => Promise<unknown>>()
}))
vi.mock('../device-credential-store', () => ({
  loadDeviceCredential: vi.fn(async () => null),
  saveDeviceCredential: vi.fn(async () => {}),
  clearDeviceCredential: vi.fn(async () => {}),
  listStoredHostIds: vi.fn(async () => [])
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('@/lib/web-auth-gate', () => ({
  flagDeviceAuthenticated: vi.fn(),
  flagDeviceWaiting: vi.fn(),
  flagWebAuthUnauthorized: vi.fn(),
  flagRemotePolicyOff: vi.fn(),
  flagDeviceTrustRefusal: vi.fn(),
  getWebAuthGateState: () => ({ status: 'ok', submitting: false })
}))
vi.mock('../acp-transport', () => ({ getAcpTransport: () => ({ callHostWs }) }))

import { COMMAND_ID_HEADER } from '@shared/types/ipc.types'
import { AcpTransportError } from '../acp-transport/types'
import { __resetActiveRemoteRouteForTesting, setActiveRemoteRoute } from '../active-remote-route'
import { getJson, postJson } from '../ipc/http'
import { isSocketHttpPath } from '../ipc/http-bridge'
import { worktreeApi } from '../worktree-api'

const fetchMock = vi.fn<typeof fetch>()
const plaintextCalls = (part: string) =>
  fetchMock.mock.calls.filter(([input]) => String(input).includes(part)).length
const encode = (text: string) => btoa(text)
const decode = (b64: string) => atob(b64)

function socketReply(status: number, body: string, contentType = 'application/json') {
  return { status, headers: { 'content-type': contentType }, bodyB64: encode(body) }
}

function adoptRelay(health: () => Response, read: () => Response = ok): void {
  fetchMock.mockImplementation(async (input) => {
    if (String(input).endsWith('/health')) return health()
    return read()
  })
  setActiveRemoteRoute({
    hostId: 'host-1',
    hostPublicSpki: 'host-spki',
    route: { url: 'https://connect.example', kind: 'relay' }
  })
}
const e2eeOnly = () =>
  new Response(JSON.stringify({ success: false, code: 'E2EE_ONLY', error: 'E2EE only' }), {
    status: 403
  })
const ok = () => new Response(JSON.stringify({ success: true, data: 'plaintext' }), { status: 200 })

beforeEach(() => {
  __resetActiveRemoteRouteForTesting()
  fetchMock.mockReset()
  callHostWs.mockReset()
  vi.stubGlobal('fetch', fetchMock)
})

afterEach(() => {
  __resetActiveRemoteRouteForTesting()
  vi.unstubAllGlobals()
})

describe('workspace HTTP over the encrypted socket on an E2EE-only relay', () => {
  it('serves /fs/read through http.invoke and sends no plaintext request', async () => {
    adoptRelay(e2eeOnly)
    callHostWs.mockResolvedValue(
      socketReply(200, JSON.stringify({ success: true, data: 'secret contents' }))
    )
    expect(await getJson('/fs/read?path=%2Fproject%2Fsecret.txt')).toEqual({
      success: true,
      data: 'secret contents'
    })
    expect(callHostWs).toHaveBeenCalledWith('http.invoke', {
      method: 'GET',
      path: '/fs/read?path=%2Fproject%2Fsecret.txt',
      headers: {}
    })
    expect(plaintextCalls('/fs/read')).toBe(0)
  })

  it('carries a write body and its X-Command-Id, never a credential header', async () => {
    adoptRelay(e2eeOnly)
    callHostWs.mockResolvedValue(socketReply(200, JSON.stringify({ success: true, data: null })))
    expect(await postJson('/fs/write', { path: '/project/a.txt', content: 'hello' })).toMatchObject(
      { success: true }
    )
    const [, payload] = callHostWs.mock.calls[0]
    const headers = payload.headers as Record<string, string>
    expect(payload.method).toBe('POST')
    expect(JSON.parse(decode(payload.bodyB64 as string))).toEqual({
      path: '/project/a.txt',
      content: 'hello'
    })
    expect(headers[COMMAND_ID_HEADER.toLowerCase()]).toMatch(/.+/)
    expect(headers.authorization).toBeUndefined()
    expect(plaintextCalls('/fs/write')).toBe(0)
  })

  it('keeps the route status and failure body the host answered', async () => {
    adoptRelay(e2eeOnly)
    callHostWs.mockResolvedValue(
      socketReply(403, JSON.stringify({ success: false, code: 'READ_ONLY', error: 'Read only' }))
    )
    expect(await postJson('/git/stage', { cwd: '/project', paths: ['a'] })).toEqual({
      success: false,
      code: 'READ_ONLY',
      error: 'Read only'
    })
  })

  it('uses the socket while relay admission is unknown too', async () => {
    adoptRelay(() => new Response('{}', { status: 503 }))
    callHostWs.mockResolvedValue(socketReply(200, JSON.stringify({ success: true, data: 'x' })))
    expect(await getJson('/git/status')).toEqual({ success: true, data: 'x' })
    expect(plaintextCalls('/git/status')).toBe(0)
  })

  it('delivers a streamed worktree create whole through the socket', async () => {
    adoptRelay(e2eeOnly)
    const ndjson = [
      JSON.stringify({ type: 'preparing' }),
      JSON.stringify({ type: 'progress', line: 'Cloning' }),
      JSON.stringify({ type: 'result', result: { success: true, data: { path: '/wt' } } })
    ].join('\n')
    callHostWs.mockResolvedValue(socketReply(200, `${ndjson}\n`, 'application/x-ndjson'))
    const onProgress = vi.fn()
    const result = await worktreeApi.create({
      projectPath: '/project',
      name: 'wt',
      branch: 'chat/wt',
      isNewBranch: true,
      progressId: 'prog-1',
      onProgress
    })
    expect(result).toMatchObject({ success: true, data: { path: '/wt' } })
    expect(onProgress).toHaveBeenCalledWith({ progressId: 'prog-1', line: 'Cloning' })
    expect(callHostWs.mock.calls[0][1].path).toBe('/worktree/create')
    expect(plaintextCalls('/worktree/create')).toBe(0)
  })

  it('sends a request refused as E2EE_ONLY by the edge once more over the socket', async () => {
    adoptRelay(ok, e2eeOnly)
    callHostWs.mockResolvedValue(socketReply(200, JSON.stringify({ success: true, data: 'y' })))
    expect(await getJson('/fs/read?path=a.txt')).toEqual({ success: true, data: 'y' })
    expect(await getJson('/fs/read?path=b.txt')).toEqual({ success: true, data: 'y' })
    expect(plaintextCalls('/fs/read')).toBe(1)
    expect(callHostWs).toHaveBeenCalledTimes(2)
  })

  it('reports a dropped socket as a network error, so a ledgered write is resent', async () => {
    adoptRelay(e2eeOnly)
    callHostWs.mockRejectedValue(new AcpTransportError('closed', 'WebSocket error'))
    expect(await getJson('/fs/read?path=a.txt')).toMatchObject({
      success: false,
      code: 'NETWORK_ERROR'
    })
    expect(plaintextCalls('/fs/read')).toBe(0)
  })

  it('answers a route the host does not carry like the E2EE-only refusal', async () => {
    adoptRelay(e2eeOnly)
    callHostWs.mockRejectedValue(
      new AcpTransportError('HTTP_INVOKE_ROUTE_REFUSED', 'only workspace routes')
    )
    expect(await getJson('/fs/read?path=a.txt')).toMatchObject({ code: 'E2EE_ONLY' })
  })

  it('keeps non-workspace routes off the socket', async () => {
    adoptRelay(e2eeOnly)
    expect(await getJson('/acp/catalog')).toMatchObject({ code: 'E2EE_ONLY' })
    expect(callHostWs).not.toHaveBeenCalled()
    expect(plaintextCalls('/acp/catalog')).toBe(0)
  })

  it('keeps plaintext fetch on a direct route', async () => {
    fetchMock.mockImplementation(async () => ok())
    setActiveRemoteRoute({
      hostId: 'host-1',
      hostPublicSpki: 'host-spki',
      route: { url: 'https://host.example.ts.net', kind: 'tunnel' }
    })
    expect(await getJson('/fs/read?path=a.txt')).toEqual({ success: true, data: 'plaintext' })
    expect(plaintextCalls('/fs/read')).toBe(1)
    expect(callHostWs).not.toHaveBeenCalled()
  })
})

describe('isSocketHttpPath', () => {
  it('carries workspace routes only, like the host allow-list', () => {
    for (const path of [
      '/fs/read?path=a',
      '/git/status',
      '/worktree/create',
      '/projects',
      '/projects/default',
      '/project/icon',
      '/search/content',
      '/github/context',
      '/skills?projectRoot=%2Fapp',
      '/skills/review',
      '/mcp-servers/call',
      '/mcp-servers/probe',
      '/mcp-servers/icons',
      '/mcp-servers/oauth/start',
      '/mcp-servers/oauth/complete',
      '/mcp-servers/oauth/status',
      '/mcp-servers/oauth/disconnect'
    ]) {
      expect(isSocketHttpPath(path)).toBe(true)
    }
    for (const path of [
      '/server/config',
      '/api/auth/session',
      '/connect/link',
      '/acp/install',
      '/projectsx',
      '/skills-index',
      '/mcp-servers/oauth',
      '/mcp-catalog/search',
      '/oauth/callback?code=c',
      '/fs/../server',
      '/fs//read',
      '/fs/%2e%2e/x',
      'fs/read',
      '/fs/read#x'
    ]) {
      expect(isSocketHttpPath(path)).toBe(false)
    }
  })
})
