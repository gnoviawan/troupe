import { webcrypto } from 'node:crypto'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const credentialRecords = vi.hoisted(() => new Map<string, unknown>())

vi.mock('../device-credential-store', () => ({
  loadDeviceCredential: vi.fn(async (hostId: string) => credentialRecords.get(hostId)),
  saveDeviceCredential: vi.fn(async (hostId: string, record: unknown) => {
    credentialRecords.set(hostId, record)
  }),
  clearDeviceCredential: vi.fn(async (hostId: string) => {
    credentialRecords.delete(hostId)
  }),
  listDeviceCredentialHostIds: vi.fn(async () => Array.from(credentialRecords.keys()))
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))
vi.mock('@/lib/web-auth-gate', () => ({
  flagDeviceAuthenticated: vi.fn(),
  flagDeviceRejected: vi.fn(),
  flagDeviceWaiting: vi.fn(),
  flagWebAuthUnauthorized: vi.fn(),
  getWebAuthGateState: () => ({ status: 'ok', submitting: false })
}))
vi.mock('@/lib/web-protocol-reload', () => ({
  handleProtocolVersionMismatch: vi.fn(),
  clearProtocolMismatchLatch: vi.fn()
}))

import { WS_PROTOCOL_VERSION } from '@shared/types/web-protocol.types'
import { DEVICE_CHALLENGE_WAIT_MS } from '@/lib/device-auth'
import { _setInitialDevicePairingForTesting } from '@/lib/device-pairing'
import {
  __resetDeviceSessionsForTesting,
  markLegacyStoreMigrated,
  recordDeviceChannelMigration
} from '@/lib/device-session'
import { __resetHostAuthenticationForTesting, setActiveHostId } from '@/lib/host-context'
import type { SavedHost } from '@/lib/saved-hosts'
import { savePersistedConnectSession } from '@/lib/troupe-connect/client'
import {
  flagDeviceAuthenticated,
  flagDeviceRejected,
  flagDeviceWaiting,
  flagWebAuthUnauthorized
} from '@/lib/web-auth-gate'
import {
  clearWebAuthToken,
  getWebAuthToken,
  isSharedTokenMigrated,
  setWebAuthToken
} from '@/lib/web-auth-token'
import { clearDeviceCredential } from '../device-credential-store'
import { WsAcpTransport } from './ws-transport'

const challenge = {
  version: 2,
  hostId: 'host-a',
  publicSpki: 'aG9zdA',
  carrier: 'ws',
  nonce: 'server-nonce',
  expiresAt: 30_000
}
const authRequiredFrame = { sid: null, seq: 0, type: 'auth_required', payload: {} }
const authChallengeFrame = { sid: null, seq: 0, type: 'authChallenge', payload: challenge }

let deviceApproval: 'approved' | 'pending' | 'rejected' = 'approved'

function authenticateReply() {
  return {
    version: 2,
    host: { id: 'host-a', displayName: 'Host', publicSpki: 'aG9zdA', generation: 1 },
    device: { id: 'server-device-1', approval: deviceApproval, access: 'full-control' },
    capabilities: { write: true, hostLocal: false },
    credential: 'server-credential',
    historyMode: 'live_only'
  }
}

class ScriptSocket {
  static instances: ScriptSocket[] = []
  static openScript: unknown[] = []
  static authenticateError: { code: string; message: string } | null = null
  static statusApprovals: string[] = []

  readyState = 0
  onopen: ((ev: Event) => void) | null = null
  onmessage: ((ev: MessageEvent) => void) | null = null
  onerror: ((ev: Event) => void) | null = null
  onclose: ((ev: CloseEvent) => void) | null = null
  sent: Array<{ id: string; type: string; payload: Record<string, unknown> }> = []

  constructor(readonly url: string) {
    ScriptSocket.instances.push(this)
    queueMicrotask(() => {
      if (this.readyState !== 0) return
      this.readyState = 1
      this.onopen?.(new Event('open'))
      for (const frame of ScriptSocket.openScript) this.emit(frame)
    })
  }

  send(text: string): void {
    const request = JSON.parse(text) as {
      id: string
      type: string
      payload: Record<string, unknown>
    }
    this.sent.push(request)
    if (request.type === 'authenticate') {
      queueMicrotask(() => {
        if (ScriptSocket.authenticateError) {
          this.emit({ id: request.id, ok: false, err: ScriptSocket.authenticateError })
        } else {
          this.emit({ id: request.id, ok: true, payload: authenticateReply() })
        }
      })
      return
    }
    if (request.type === 'get_auth_status') {
      const approval = ScriptSocket.statusApprovals.shift()
      if (approval !== undefined) {
        queueMicrotask(() => {
          this.emit({ id: request.id, ok: true, payload: { approval } })
        })
      }
      return
    }
    queueMicrotask(() => {
      this.emit({ id: request.id, ok: true, payload: {} })
    })
  }

  emit(frame: unknown): void {
    this.onmessage?.({ data: JSON.stringify(frame) } as MessageEvent)
  }

  close(): void {
    if (this.readyState === 3) return
    this.readyState = 3
    setTimeout(() => {
      this.onclose?.({ code: 1000, reason: '', wasClean: true } as CloseEvent)
    }, 0)
  }
}

function socket(index = 0): ScriptSocket {
  const instance = ScriptSocket.instances[index]
  if (!instance) throw new Error('socket was not opened')
  return instance
}

function authenticatePayload() {
  const frame = socket().sent.find((frame) => frame.type === 'authenticate')
  if (!frame) throw new Error('authenticate was not sent')
  return frame.payload
}

async function flushMicrotasks(): Promise<void> {
  for (let i = 0; i < 10; i++) await Promise.resolve()
}

async function until(condition: () => boolean): Promise<void> {
  const deadline = Date.now() + 5_000
  while (!condition() && Date.now() < deadline) {
    await new Promise((resolve) => setTimeout(resolve, 10))
  }
  expect(condition()).toBe(true)
}

describe('WsAcpTransport device challenge wire order', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.stubGlobal('crypto', webcrypto)
    vi.stubGlobal('indexedDB', { open: vi.fn() })
    credentialRecords.clear()
    ScriptSocket.instances = []
    ScriptSocket.openScript = []
    ScriptSocket.authenticateError = null
    ScriptSocket.statusApprovals = []
    deviceApproval = 'approved'
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.useRealTimers()
  })

  it('waits for the exact separate authChallenge frame before answering auth_required with v2', async () => {
    ScriptSocket.openScript = [authRequiredFrame]
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    const connecting = transport.connect()
    await flushMicrotasks()

    expect(socket().sent).toEqual([])
    socket().emit(authChallengeFrame)
    await connecting

    const payload = authenticatePayload()
    expect(payload).toMatchObject({
      protocolVersion: WS_PROTOCOL_VERSION,
      version: 2,
      token: 'dev',
      clientInstanceId: expect.any(String),
      deviceId: expect.any(String),
      publicSpki: expect.any(String),
      signature: expect.any(String)
    })
    expect(Buffer.from(String(payload.signature), 'base64url')).toHaveLength(64)
    transport.dispose()
  })

  it('unwraps the exact batched auth_required/authChallenge server frame before dispatch', async () => {
    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })

    await transport.connect()

    expect(authenticatePayload()).toMatchObject({ version: 2, token: 'dev' })
    transport.dispose()
  })

  it('persists the server device id and sends it on credential re-authentication', async () => {
    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]
    const firstTransport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    await firstTransport.connect()
    const enrolledPayload = authenticatePayload()
    expect(enrolledPayload.deviceId).not.toBe('server-device-1')
    expect(credentialRecords.get('host-a')).toEqual(
      expect.objectContaining({ credential: 'server-credential', deviceId: 'server-device-1' })
    )
    firstTransport.dispose()

    const secondTransport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    await secondTransport.connect()

    const reauth = socket(1).sent.find((frame) => frame.type === 'authenticate')?.payload
    expect(reauth).toMatchObject({
      version: 2,
      credential: 'server-credential',
      deviceId: 'server-device-1',
      publicSpki: enrolledPayload.publicSpki,
      clientInstanceId: enrolledPayload.clientInstanceId,
      protocolVersion: WS_PROTOCOL_VERSION
    })
    expect(reauth?.token).toBeUndefined()
    secondTransport.dispose()
  })

  it('keeps the credential and resumes approval polling after the waiting socket drops', async () => {
    deviceApproval = 'pending'
    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    const initialConnect = transport.connect().catch((error: unknown) => error)
    await until(() => vi.mocked(flagDeviceWaiting).mock.calls.length > 0)
    expect(credentialRecords.has('host-a')).toBe(true)

    await until(() => socket(0).sent.some((frame) => frame.type === 'get_auth_status'))
    socket(0).close()
    await until(() => ScriptSocket.instances.length === 2)
    await until(() => socket(1).sent.some((frame) => frame.type === 'authenticate'))
    await until(() => socket(1).sent.some((frame) => frame.type === 'get_auth_status'))

    expect(credentialRecords.has('host-a')).toBe(true)
    expect(vi.mocked(flagWebAuthUnauthorized)).not.toHaveBeenCalled()

    transport.dispose()
    await initialConnect
  })

  it('clears the credential and does not reconnect when approval polling is refused', async () => {
    deviceApproval = 'pending'
    ScriptSocket.statusApprovals = ['rejected']
    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    const initialConnect = transport.connect().catch((error: unknown) => error)
    await until(() => vi.mocked(flagDeviceWaiting).mock.calls.length > 0)
    await until(() => !credentialRecords.has('host-a'))
    await until(() => transport.getConnectionState() === 'disconnected')

    expect(ScriptSocket.instances).toHaveLength(1)
    expect((transport as unknown as { reconnectTimer: unknown }).reconnectTimer ?? null).toBeNull()

    transport.dispose()
    await initialConnect
  })

  it('still halts and flags the rejection when the credential delete aborts after a polled rejection', async () => {
    deviceApproval = 'pending'
    ScriptSocket.statusApprovals = ['rejected']
    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]
    vi.mocked(clearDeviceCredential).mockRejectedValueOnce(
      new DOMException('aborted', 'AbortError')
    )
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    const initialConnect = transport.connect().catch((error: unknown) => error)
    await until(() => vi.mocked(flagDeviceWaiting).mock.calls.length > 0)
    await until(() => vi.mocked(clearDeviceCredential).mock.calls.length > 0)
    await until(() => vi.mocked(flagDeviceRejected).mock.calls.length > 0)
    expect((transport as unknown as { tokenHalted: boolean }).tokenHalted).toBe(true)

    transport.dispose()
    await initialConnect
  })

  it('returns the waiting gate to ok only after approved credential re-auth and data flows', async () => {
    deviceApproval = 'pending'
    ScriptSocket.statusApprovals = ['approved']
    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    const initialConnect = transport.connect().catch((error: unknown) => error)
    await until(() => vi.mocked(flagDeviceWaiting).mock.calls.length > 0)
    expect(vi.mocked(flagDeviceAuthenticated)).not.toHaveBeenCalled()

    deviceApproval = 'approved'
    await until(() => socket(0).sent.some((frame) => frame.type === 'get_auth_status'))
    expect(vi.mocked(flagDeviceAuthenticated)).not.toHaveBeenCalled()

    await until(() => ScriptSocket.instances.length === 2)
    await until(() => socket(1).sent.some((frame) => frame.type === 'authenticate'))
    await until(() => vi.mocked(flagDeviceAuthenticated).mock.calls.length > 0)

    const data = await (
      transport as unknown as { listSessions(agentId: string): Promise<unknown> }
    ).listSessions('agent')
    expect(data).toEqual({})
    transport.dispose()
    await initialConnect
  })

  it.each([
    'AUTH_REVOKED',
    'AUTH_NOT_APPROVED',
    'AUTH_WRONG_KEY',
    'AUTH_UNKNOWN_CREDENTIAL',
    'DEVICE_REVOKED',
    'DEVICE_REJECTED'
  ])('clears the credential and halts unauthorized on %s', async (code) => {
    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]
    const enrolledTransport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    await enrolledTransport.connect()
    expect(credentialRecords.has('host-a')).toBe(true)
    enrolledTransport.dispose()
    vi.mocked(flagWebAuthUnauthorized).mockClear()

    ScriptSocket.authenticateError = { code, message: code }
    const refusedTransport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    await expect(refusedTransport.connect()).rejects.toMatchObject({ code })

    expect(credentialRecords.has('host-a')).toBe(false)
    expect((refusedTransport as unknown as { tokenHalted: boolean }).tokenHalted).toBe(true)
    expect(flagWebAuthUnauthorized).toHaveBeenCalledWith('WsAcpTransport')
    refusedTransport.dispose()
  })

  it('falls back to the legacy payload only after the bounded old-server wait', async () => {
    vi.useFakeTimers()
    ScriptSocket.openScript = [authRequiredFrame]
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    const connecting = transport.connect()
    await vi.advanceTimersByTimeAsync(0)
    expect(socket().sent).toEqual([])

    await vi.advanceTimersByTimeAsync(1_999)
    expect(socket().sent).toEqual([])
    await vi.advanceTimersByTimeAsync(1)
    await connecting

    expect(authenticatePayload()).toEqual({
      protocolVersion: WS_PROTOCOL_VERSION,
      deviceId: expect.any(String),
      clientInstanceId: expect.any(String),
      token: 'dev'
    })
    expect(authenticatePayload().version).toBeUndefined()
    transport.dispose()
  })

  it('retries the challenge wait on a reconnect after an old-server legacy fallback', async () => {
    ScriptSocket.openScript = [authRequiredFrame]
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    await transport.connect()
    expect(authenticatePayload().version).toBeUndefined()

    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]
    socket(0).close()
    await until(() => ScriptSocket.instances.length === 2)
    await until(() => socket(1).sent.some((frame) => frame.type === 'authenticate'))

    expect(socket(1).sent.find((frame) => frame.type === 'authenticate')?.payload).toMatchObject({
      version: 2,
      publicSpki: expect.any(String),
      signature: expect.any(String)
    })
    transport.dispose()
  })

  it('refuses a challenge outside the pinned host key without sending authentication material', async () => {
    const pinnedHost: SavedHost = {
      id: 'host-a',
      displayName: 'Host',
      publicSpki: 'pinned-key',
      routes: [],
      archived: false
    }
    ScriptSocket.openScript = [
      {
        type: 'events',
        events: [
          authRequiredFrame,
          {
            ...authChallengeFrame,
            payload: { ...challenge, publicSpki: 'different-key' }
          }
        ]
      }
    ]
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: pinnedHost
    })

    await expect(transport.connect()).rejects.toThrow()
    expect((transport as unknown as { tokenHalted: boolean }).tokenHalted).toBe(true)
    expect(socket().sent).toEqual([])
    transport.dispose()
  })

  it('cancelPendingDevice invalidates the in-flight approval poll so a new connection is never polled or disrupted', async () => {
    deviceApproval = 'pending'
    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    const initialConnect = transport.connect().catch((error: unknown) => error)
    try {
      await until(() => vi.mocked(flagDeviceWaiting).mock.calls.length > 0)
      await until(() => socket(0).sent.some((frame) => frame.type === 'get_auth_status'))

      await transport.cancelPendingDevice()
      await initialConnect
      expect(credentialRecords.has('host-a')).toBe(false)

      // Open a replacement approved connection on the SAME singleton transport.
      deviceApproval = 'approved'
      ScriptSocket.statusApprovals = ['approved']
      await transport.connect()
      expect(ScriptSocket.instances).toHaveLength(2)
      expect(socket(1).readyState).toBe(1)
      expect(transport.getConnectionState()).toBe('connected')

      // Wait past the 1s poll interval; the cancelled poller must do nothing on the replacement socket.
      await new Promise((resolve) => setTimeout(resolve, 1250))

      expect(socket(1).sent.filter((frame) => frame.type === 'get_auth_status')).toEqual([])
      expect(socket(1).readyState).toBe(1)
      expect(transport.getConnectionState()).toBe('connected')
    } finally {
      transport.dispose()
      await initialConnect
    }
  })

  it('cancelPendingDevice forgets only the current host pending credential and preserves other hosts', async () => {
    const otherHostRecord = {
      deviceId: 'other-device',
      credential: 'other-cred',
      publicSpki: 'other-pk'
    }
    credentialRecords.set('host-b', otherHostRecord)

    deviceApproval = 'pending'
    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    const initialConnect = transport.connect().catch((error: unknown) => error)
    try {
      await until(() => vi.mocked(flagDeviceWaiting).mock.calls.length > 0)
      expect(credentialRecords.has('host-a')).toBe(true)

      await transport.cancelPendingDevice()
      await initialConnect

      expect(credentialRecords.has('host-a')).toBe(false)
      expect(credentialRecords.get('host-b')).toEqual(otherHostRecord)
    } finally {
      transport.dispose()
      await initialConnect
    }
  })

  it('does not count the ws channel as migrated on initial shared-token enrollment, only on credential auth', async () => {
    __resetDeviceSessionsForTesting()
    clearWebAuthToken()
    setWebAuthToken('legacy-enroll-token')
    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]

    const enrolling = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    try {
      await enrolling.connect()
      expect(socket(0).sent[0].payload.token).toBe('legacy-enroll-token')
      expect(socket(0).sent[0].payload.credential).toBeUndefined()
      expect(credentialRecords.has('host-a')).toBe(true)

      // HTTP + terminal complete, but /ws only enrolled via token — shared token must stay.
      expect(await recordDeviceChannelMigration('host-a', 'http')).toBe(false)
      expect(await recordDeviceChannelMigration('host-a', 'terminal')).toBe(false)
      expect(isSharedTokenMigrated()).toBe(false)
      expect(getWebAuthToken()).toBe('legacy-enroll-token')
    } finally {
      enrolling.dispose()
    }

    // A subsequent /ws handshake presenting the enrolled credential records 3/3 channels,
    // but the shared token stays until the durable legacy-store migration marker is written.
    const verified = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    try {
      await verified.connect()
      expect(socket(1).sent[0].payload.credential).toBe('server-credential')
      expect(socket(1).sent[0].payload.token).toBeUndefined()
      await flushMicrotasks()
      expect(isSharedTokenMigrated()).toBe(false)
      expect(getWebAuthToken()).toBe('legacy-enroll-token')

      // Once the durable legacy-store migration marker is persisted, the shared token clears.
      expect(await markLegacyStoreMigrated('host-a')).toBe(true)
      await until(() => isSharedTokenMigrated())
      expect(getWebAuthToken()).toBeNull()
      expect(window.localStorage.getItem('termul.webAuthToken')).toBeNull()
    } finally {
      verified.dispose()
      __resetDeviceSessionsForTesting()
      clearWebAuthToken()
    }
  })

  it('fails closed with DEVICE_CHALLENGE_MISSING and never sends shared-token auth when enrolled (active host) and authChallenge is absent', async () => {
    vi.useFakeTimers()
    __resetDeviceSessionsForTesting()
    __resetHostAuthenticationForTesting()
    clearWebAuthToken()
    setActiveHostId('host-a')
    setWebAuthToken('legacy-secret-must-not-be-sent')
    const pair = await webcrypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, [
      'sign',
      'verify'
    ])
    const publicSpki = Buffer.from(
      new Uint8Array(await webcrypto.subtle.exportKey('spki', pair.publicKey))
    ).toString('base64url')
    credentialRecords.set('host-a', {
      privateKey: pair.privateKey,
      publicSpki,
      hostPublicSpki: 'aG9zdA',
      credential: 'enrolled-cred-1',
      deviceId: 'server-device-1'
    })
    ScriptSocket.openScript = [authRequiredFrame] // server omits authChallenge

    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    try {
      const connecting = transport.connect().catch((err: unknown) => err)
      await vi.advanceTimersByTimeAsync(DEVICE_CHALLENGE_WAIT_MS + 50)
      const err = await connecting
      expect(err).toMatchObject({
        code: 'DEVICE_CHALLENGE_MISSING',
        message: 'Device authentication challenge did not arrive'
      })
      expect(socket(0).sent).toEqual([])
      expect(credentialRecords.has('host-a')).toBe(true)
    } finally {
      transport.dispose()
      __resetDeviceSessionsForTesting()
      __resetHostAuthenticationForTesting()
      clearWebAuthToken()
    }
  })

  it('fails closed with DEVICE_CHALLENGE_MISSING and never sends shared-token auth when enrolled via origin discovery and authChallenge arrives late', async () => {
    vi.useFakeTimers()
    __resetDeviceSessionsForTesting()
    clearWebAuthToken()
    setWebAuthToken('legacy-secret-must-not-be-sent')
    const pair = await webcrypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, [
      'sign',
      'verify'
    ])
    const publicSpki = Buffer.from(
      new Uint8Array(await webcrypto.subtle.exportKey('spki', pair.publicKey))
    ).toString('base64url')
    credentialRecords.set('host-a', {
      privateKey: pair.privateKey,
      publicSpki,
      hostPublicSpki: 'aG9zdA',
      credential: 'enrolled-cred-origin',
      deviceId: 'server-device-1'
    })
    ScriptSocket.openScript = [authRequiredFrame] // authChallenge arrives too late

    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: null
    })
    try {
      const connecting = transport.connect().catch((err: unknown) => err)
      await vi.advanceTimersByTimeAsync(DEVICE_CHALLENGE_WAIT_MS + 50)
      const err = await connecting
      expect(err).toMatchObject({
        code: 'DEVICE_CHALLENGE_MISSING',
        message: 'Device authentication challenge did not arrive'
      })
      // Even if a late authChallenge frame arrives afterwards, no authenticate frame was sent.
      socket(0).emit(authChallengeFrame)
      await vi.advanceTimersByTimeAsync(50)
      expect(socket(0).sent).toEqual([])
    } finally {
      transport.dispose()
      __resetDeviceSessionsForTesting()
      clearWebAuthToken()
    }
  })

  it('never sends a relay pairing code over a direct route (#2840 H3)', async () => {
    _setInitialDevicePairingForTesting({
      code: 'relay-only-code',
      hostId: 'host-a',
      fingerprint: 'R0CuY0ewFywBJU_1W65a_w',
      spki: 'aG9zdA',
      relay: 'https://connect.example'
    })
    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]
    const lanOnlyHost: SavedHost = {
      id: 'host-a',
      displayName: 'Host',
      publicSpki: 'aG9zdA',
      routes: [
        {
          url: 'http://192.168.1.20:4123',
          kind: 'lan',
          source: 'advertised',
          firstSeenAt: Date.now(),
          lastSeenAt: Date.now()
        }
      ],
      archived: false
    }
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: lanOnlyHost
    })
    try {
      void transport.connect().catch(() => {})
      await until(() => ScriptSocket.instances.length > 0)
      await new Promise((resolve) => setTimeout(resolve, 100))
      const sentPairing = ScriptSocket.instances.some((sock) =>
        sock.sent.some((frame) => frame.payload?.pairingCode !== undefined)
      )
      expect(sentPairing).toBe(false)
    } finally {
      transport.dispose()
      _setInitialDevicePairingForTesting(null)
    }
  })

  it('a signed-in device never sends a relay pairing code over a direct route (#2844 review)', async () => {
    savePersistedConnectSession({
      connectUrl: 'https://connect.example',
      sessionToken: 'tcs_owner',
      issuerPublicSpki: '',
      user: null
    })
    // The Connect grant request fails, so only the pairing code could authenticate.
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => Promise.reject(new Error('offline')))
    )
    _setInitialDevicePairingForTesting({
      code: 'relay-only-code',
      hostId: 'host-a',
      fingerprint: 'R0CuY0ewFywBJU_1W65a_w',
      spki: 'aG9zdA',
      relay: 'https://connect.example'
    })
    ScriptSocket.openScript = [{ type: 'events', events: [authRequiredFrame, authChallengeFrame] }]
    const lanHost: SavedHost = {
      id: 'host-a',
      displayName: 'Host',
      publicSpki: 'aG9zdA',
      routes: [
        {
          url: 'http://192.168.1.20:4123',
          kind: 'lan',
          source: 'advertised',
          firstSeenAt: Date.now(),
          lastSeenAt: Date.now()
        }
      ],
      archived: false
    }
    const transport = new WsAcpTransport({
      url: 'ws://test/ws',
      WebSocketImpl: ScriptSocket as unknown as typeof WebSocket,
      savedHost: lanHost
    })
    try {
      void transport.connect().catch(() => {})
      await until(() => ScriptSocket.instances.length > 0)
      await new Promise((resolve) => setTimeout(resolve, 100))
      const sentPairing = ScriptSocket.instances.some((sock) =>
        sock.sent.some((frame) => frame.payload?.pairingCode !== undefined)
      )
      expect(sentPairing).toBe(false)
    } finally {
      transport.dispose()
      _setInitialDevicePairingForTesting(null)
      savePersistedConnectSession(null)
    }
  })
})
