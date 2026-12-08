import { webcrypto } from 'node:crypto'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const credentialRecords = vi.hoisted(() => new Map<string, unknown>())

vi.mock('./device-credential-store', () => ({
  loadDeviceCredential: vi.fn(async (hostId: string) => credentialRecords.get(hostId)),
  saveDeviceCredential: vi.fn(async (hostId: string, record: unknown) => {
    credentialRecords.set(hostId, record)
  }),
  clearDeviceCredential: vi.fn(async (hostId: string) => {
    credentialRecords.delete(hostId)
  }),
  listDeviceCredentialHostIds: vi.fn(async () => Array.from(credentialRecords.keys()))
}))

vi.mock('./log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

vi.mock('./tauri-runtime', () => ({
  isTauriContext: () => false
}))

vi.mock('./web-protocol-reload', () => ({
  clearProtocolMismatchLatch: vi.fn(),
  handleProtocolVersionMismatch: vi.fn()
}))

import { WS_PROTOCOL_VERSION } from '@shared/types/web-protocol.types'
import { type DeviceCredential, deviceDigest } from './device-credential'
import {
  __resetDeviceSessionsForTesting,
  getDeviceSession,
  recordDeviceChannelMigration
} from './device-session'
import { __resetHostAuthenticationForTesting, setActiveHostId } from './host-context'
import { logFrontendError } from './log-api'
import { _resetWebAuthGateForTesting, getWebAuthGateState } from './web-auth-gate'
import {
  clearWebAuthToken,
  getWebAuthToken,
  isSharedTokenMigrated,
  setWebAuthToken
} from './web-auth-token'
import { createWebPersistenceApi, WebStoreSocket } from './web-persistence-api'
import { WebTerminalClient } from './web-terminal-api'

function b64urlToBytes(value: string): Uint8Array {
  return Uint8Array.from(Buffer.from(value, 'base64url'))
}

function bytesToB64url(bytes: ArrayBuffer): string {
  return Buffer.from(new Uint8Array(bytes)).toString('base64url')
}

async function seedCredential(
  hostId: string,
  deviceId: string,
  credential: string,
  hostPublicSpki = 'aG9zdC1zcGtp'
): Promise<DeviceCredential & { publicKey: CryptoKey }> {
  const pair = await webcrypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, [
    'sign',
    'verify'
  ])
  const publicSpki = bytesToB64url(await webcrypto.subtle.exportKey('spki', pair.publicKey))
  const record: DeviceCredential = {
    privateKey: pair.privateKey,
    publicSpki,
    hostPublicSpki,
    credential,
    deviceId
  }
  credentialRecords.set(hostId, record)
  return { ...record, publicKey: pair.publicKey }
}

class MockAuthSocket {
  static readonly CONNECTING = 0
  static readonly OPEN = 1
  static readonly CLOSING = 2
  static readonly CLOSED = 3

  static instances: MockAuthSocket[] = []
  static openFrames: unknown[] = []
  static replyFactory: (
    req: { id: string; type: string; payload: Record<string, unknown> },
    socket: MockAuthSocket
  ) => unknown = (req) => ({
    id: req.id,
    ok: true,
    payload: {
      version: 2,
      host: { id: 'host-a', displayName: 'Host', publicSpki: 'aG9zdC1zcGtp', generation: 1 },
      device: { id: 'dev-1', approval: 'approved', access: 'full-control' },
      capabilities: { write: true, hostLocal: false }
    }
  })

  readyState = MockAuthSocket.CONNECTING
  onopen: ((ev: Event) => void) | null = null
  onmessage: ((ev: MessageEvent) => void) | null = null
  onerror: ((ev: Event) => void) | null = null
  onclose: ((ev: CloseEvent) => void) | null = null
  sent: Array<{ id: string; type: string; payload: Record<string, unknown> }> = []

  constructor(readonly url: string) {
    MockAuthSocket.instances.push(this)
    queueMicrotask(() => {
      if (this.readyState !== MockAuthSocket.CONNECTING) return
      this.readyState = MockAuthSocket.OPEN
      this.onopen?.(new Event('open'))
      for (const frame of MockAuthSocket.openFrames) {
        this.emit(frame)
      }
    })
  }

  send(raw: string): void {
    const req = JSON.parse(raw) as { id: string; type: string; payload: Record<string, unknown> }
    this.sent.push(req)
    queueMicrotask(() => {
      const reply = MockAuthSocket.replyFactory(req, this)
      if (reply !== undefined) this.emit(reply)
    })
  }

  emit(frame: unknown): void {
    this.onmessage?.({ data: JSON.stringify(frame) } as MessageEvent)
  }

  close(): void {
    if (this.readyState === MockAuthSocket.CLOSED) return
    this.readyState = MockAuthSocket.CLOSED
    queueMicrotask(() => {
      this.onclose?.({ code: 1000, reason: '', wasClean: true } as CloseEvent)
    })
  }
}

describe('store and terminal socket device-credential authentication', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.stubGlobal('crypto', webcrypto)
    vi.stubGlobal('indexedDB', { open: vi.fn() })
    credentialRecords.clear()
    __resetDeviceSessionsForTesting()
    __resetHostAuthenticationForTesting()
    _resetWebAuthGateForTesting()
    clearWebAuthToken()
    window.localStorage.clear()
    MockAuthSocket.instances = []
    MockAuthSocket.openFrames = []
    MockAuthSocket.replyFactory = (req) => ({
      id: req.id,
      ok: true,
      payload: {
        version: 2,
        host: { id: 'host-a', displayName: 'Host', publicSpki: 'aG9zdC1zcGtp', generation: 1 },
        device: { id: 'dev-1', approval: 'approved', access: 'full-control' },
        capabilities: { write: true, hostLocal: false }
      }
    })
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    __resetDeviceSessionsForTesting()
    __resetHostAuthenticationForTesting()
    _resetWebAuthGateForTesting()
    clearWebAuthToken()
  })

  it('authenticates WebStoreSocket with a valid signed v2 device credential instead of the shared token', async () => {
    const seeded = await seedCredential('host-a', 'dev-1', 'store-cred-1')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-shared-token')
    MockAuthSocket.openFrames = [
      {
        type: 'events',
        events: [
          { sid: null, seq: 0, type: 'auth_required', payload: {} },
          {
            sid: null,
            seq: 0,
            type: 'authChallenge',
            payload: {
              version: 2,
              hostId: 'host-a',
              publicSpki: 'aG9zdC1zcGtp',
              carrier: 'ws',
              nonce: 'store-nonce-1',
              expiresAt: Date.now() + 30_000
            }
          }
        ]
      }
    ]

    const storeSocket = new WebStoreSocket({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    await storeSocket.connect()

    const authFrame = MockAuthSocket.instances[0].sent.find((f) => f.type === 'authenticate')
    expect(authFrame?.payload).toMatchObject({
      protocolVersion: WS_PROTOCOL_VERSION,
      version: 2,
      deviceId: 'dev-1',
      credential: 'store-cred-1',
      publicSpki: seeded.publicSpki
    })
    expect(authFrame?.payload.token).toBeUndefined()

    const transcript = [
      'troupe-auth-v2',
      'host-a',
      'ws',
      'store-nonce-1',
      await deviceDigest('store-cred-1'),
      await deviceDigest(seeded.publicSpki)
    ].join('\n')
    const sigBytes = b64urlToBytes(String(authFrame?.payload.signature))
    expect(sigBytes).toHaveLength(64)
    expect(
      await webcrypto.subtle.verify(
        { name: 'ECDSA', hash: 'SHA-256' },
        seeded.publicKey,
        sigBytes,
        new TextEncoder().encode(transcript)
      )
    ).toBe(true)
  })

  it('authenticates WebTerminalClient with a valid signed v2 device credential instead of the shared token', async () => {
    const seeded = await seedCredential('host-a', 'dev-1', 'term-cred-1')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-shared-token')
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'terminal/ws',
          nonce: 'term-nonce-1',
          expiresAt: Date.now() + 30_000
        }
      }
    ]
    MockAuthSocket.replyFactory = (req) => ({
      id: req.id,
      success: true,
      data: {
        version: 2,
        host: { id: 'host-a', displayName: 'Host', publicSpki: 'aG9zdC1zcGtp', generation: 1 },
        device: { id: 'dev-1', approval: 'approved', access: 'full-control' },
        capabilities: { write: true, hostLocal: false }
      }
    })

    const client = new WebTerminalClient(
      'ws://test/terminal/ws',
      MockAuthSocket as unknown as typeof WebSocket
    )
    try {
      await client.connect()
      const authFrame = MockAuthSocket.instances[0].sent.find((f) => f.type === 'authenticate')
      expect(authFrame?.payload).toMatchObject({
        protocolVersion: WS_PROTOCOL_VERSION,
        version: 2,
        deviceId: 'dev-1',
        credential: 'term-cred-1',
        publicSpki: seeded.publicSpki
      })
      expect(authFrame?.payload.token).toBeUndefined()

      const transcript = [
        'troupe-auth-v2',
        'host-a',
        'terminal/ws',
        'term-nonce-1',
        await deviceDigest('term-cred-1'),
        await deviceDigest(seeded.publicSpki)
      ].join('\n')
      const sigBytes = b64urlToBytes(String(authFrame?.payload.signature))
      expect(sigBytes).toHaveLength(64)
      expect(
        await webcrypto.subtle.verify(
          { name: 'ECDSA', hash: 'SHA-256' },
          seeded.publicKey,
          sigBytes,
          new TextEncoder().encode(transcript)
        )
      ).toBe(true)
    } finally {
      client.dispose()
    }
  })

  it('keeps legacy shared-token authentication unchanged for both sockets when no device credential exists', async () => {
    setWebAuthToken('legacy-shared-token')

    const storeSocket = new WebStoreSocket({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    await storeSocket.connect()
    const storeAuth = MockAuthSocket.instances[0].sent[0].payload
    expect(storeAuth.token).toBe('legacy-shared-token')
    expect(storeAuth.version).toBeUndefined()
    expect(storeAuth.credential).toBeUndefined()

    MockAuthSocket.replyFactory = (req) => ({
      id: req.id,
      success: true,
      data: { host: { id: 'host-a' } }
    })
    const terminalClient = new WebTerminalClient(
      'ws://test/terminal/ws',
      MockAuthSocket as unknown as typeof WebSocket
    )
    try {
      await terminalClient.connect()
      const termAuth = MockAuthSocket.instances[1].sent[0].payload
      expect(termAuth.token).toBe('legacy-shared-token')
      expect(termAuth.version).toBeUndefined()
      expect(termAuth.credential).toBeUndefined()
    } finally {
      terminalClient.dispose()
    }
  })

  it('clears credential and flips device-trust state when WebTerminalClient authenticate is refused with DEVICE_REVOKED', async () => {
    await seedCredential('host-a', 'dev-1', 'term-cred-1')
    setActiveHostId('host-a')
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'terminal/ws',
          nonce: 'term-nonce-revoked',
          expiresAt: Date.now() + 30_000
        }
      }
    ]
    MockAuthSocket.replyFactory = (req) => ({
      id: req.id,
      success: false,
      code: 'DEVICE_REVOKED',
      error: 'DEVICE_REVOKED'
    })

    const client = new WebTerminalClient(
      'ws://test/terminal/ws',
      MockAuthSocket as unknown as typeof WebSocket
    )
    try {
      await expect(client.connect()).rejects.toThrow('DEVICE_REVOKED')
      await vi.waitFor(() => expect(credentialRecords.has('host-a')).toBe(false))
      expect(getWebAuthGateState()).toMatchObject({ status: 'unauthorized', reason: 'revoked' })
    } finally {
      client.dispose()
    }
  })

  it('clears credential and flips device-trust state when WebStoreSocket authenticate is refused with DEVICE_REVOKED', async () => {
    await seedCredential('host-a', 'dev-1', 'store-cred-1')
    setActiveHostId('host-a')
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'ws',
          nonce: 'store-nonce-revoked',
          expiresAt: Date.now() + 30_000
        }
      }
    ]
    MockAuthSocket.replyFactory = (req) => ({
      id: req.id,
      ok: false,
      err: { code: 'DEVICE_REVOKED', message: 'DEVICE_REVOKED' }
    })

    const storeSocket = new WebStoreSocket({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    await expect(storeSocket.connect()).rejects.toMatchObject({ code: 'DEVICE_REVOKED' })
    await vi.waitFor(() => expect(credentialRecords.has('host-a')).toBe(false))
    expect(getWebAuthGateState()).toMatchObject({ status: 'unauthorized', reason: 'revoked' })
  })

  it('clears and stops persisting the shared token once all three channels authenticate with a device credential', async () => {
    await seedCredential('host-a', 'dev-1', 'mig-cred-1')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-shared-secret')
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('legacy-shared-secret')

    // 1) Store/WS channel authenticates with device credential -> token still kept (1/3)
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'ws',
          nonce: 'mig-ws-nonce',
          expiresAt: Date.now() + 30_000
        }
      }
    ]
    const storeSocket = new WebStoreSocket({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    await storeSocket.connect()
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('legacy-shared-secret')
    expect(isSharedTokenMigrated()).toBe(false)

    // 2) HTTP channel authenticates via /api/auth/session -> token still kept (2/3)
    const now = Date.now()
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ hostId: 'host-a', nonce: 'http-n', expiresAt: now + 30_000 }))
      )
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ session: 'mig-http-session', expiresAt: now + 300_000 }))
      )
    vi.stubGlobal('fetch', fetchMock)
    expect(await getDeviceSession()).toBe('mig-http-session')
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('legacy-shared-secret')
    expect(isSharedTokenMigrated()).toBe(false)

    // 3) Terminal channel authenticates with device credential -> 3/3 migrated!
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'terminal/ws',
          nonce: 'mig-term-nonce',
          expiresAt: Date.now() + 30_000
        }
      }
    ]
    MockAuthSocket.replyFactory = (req) => ({
      id: req.id,
      success: true,
      data: {
        version: 2,
        host: { id: 'host-a', displayName: 'Host', publicSpki: 'aG9zdC1zcGtp', generation: 1 },
        device: { id: 'dev-1', approval: 'approved', access: 'full-control' },
        capabilities: { write: true, hostLocal: false }
      }
    })
    const terminalClient = new WebTerminalClient(
      'ws://test/terminal/ws',
      MockAuthSocket as unknown as typeof WebSocket
    )
    try {
      await terminalClient.connect()
      await vi.waitFor(() => expect(isSharedTokenMigrated()).toBe(true))
      expect(window.localStorage.getItem('termul.webAuthToken')).toBeNull()
      expect(getWebAuthToken()).toBeNull()

      // Old bookmark #token= fragment is stripped without persisting once migrated.
      window.history.replaceState({}, '', '/#token=legacy-shared-secret')
      expect(getWebAuthToken()).toBeNull()
      expect(window.location.hash).toBe('')
      expect(window.localStorage.getItem('termul.webAuthToken')).toBeNull()

      // Never log any token, credential, or session.
      const loggedText = JSON.stringify(vi.mocked(logFrontendError).mock.calls)
      expect(loggedText).not.toContain('legacy-shared-secret')
      expect(loggedText).not.toContain('mig-cred-1')
      expect(loggedText).not.toContain('mig-http-session')
    } finally {
      terminalClient.dispose()
    }
  })

  it('keeps the shared token for compatibility/legacy enrollments without WebCrypto', async () => {
    vi.stubGlobal('crypto', {
      getRandomValues: webcrypto.getRandomValues.bind(webcrypto)
    })
    setActiveHostId('host-a')
    setWebAuthToken('compat-shared-token')

    // Even if channels connect (compat v1 path) or recordDeviceChannelMigration is called,
    // shared token must be kept in storage.
    expect(await recordDeviceChannelMigration('host-a', 'ws')).toBe(false)
    expect(await recordDeviceChannelMigration('host-a', 'http')).toBe(false)
    expect(await recordDeviceChannelMigration('host-a', 'terminal')).toBe(false)

    const storeSocket = new WebStoreSocket({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    await storeSocket.connect()

    expect(isSharedTokenMigrated()).toBe(false)
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('compat-shared-token')
    expect(getWebAuthToken()).toBe('compat-shared-token')
  })

  it('scopes createWebPersistenceApi device keys to the signed v2 deviceId instead of localStorage deviceId', async () => {
    await seedCredential('host-a', 'server-dev-uuid', 'store-cred-scope')
    setActiveHostId('host-a')
    window.localStorage.setItem('termul.deviceId', 'legacy-local-device')
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'ws',
          nonce: 'scope-nonce-1',
          expiresAt: Date.now() + 30_000
        }
      }
    ]
    MockAuthSocket.replyFactory = (req) => {
      if (req.type === 'authenticate') {
        return {
          id: req.id,
          ok: true,
          payload: {
            version: 2,
            host: { id: 'host-a', displayName: 'Host', publicSpki: 'aG9zdC1zcGtp', generation: 1 },
            device: { id: 'server-dev-uuid', approval: 'approved', access: 'full-control' },
            capabilities: { write: true, hostLocal: false }
          }
        }
      }
      if (req.type === 'store_read') {
        return {
          id: req.id,
          ok: true,
          payload: { value: { _version: 1, data: 'proj-1' }, revision: 1 }
        }
      }
      return { id: req.id, ok: true, payload: { revision: 2 } }
    }

    const api = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    const readRes = await api.read<string>('active-project')
    expect(readRes).toEqual({ success: true, data: 'proj-1' })
    const writeRes = await api.write('active-project', 'proj-2')
    expect(writeRes.success).toBe(true)
    const delRes = await api.delete('active-project')
    expect(delRes.success).toBe(true)

    const storeFrames = MockAuthSocket.instances[0].sent.filter((f) => f.type.startsWith('store_'))
    expect(storeFrames.map((f) => [f.type, f.payload.key])).toEqual([
      ['store_read', 'device/server-dev-uuid/active-project'],
      ['store_write', 'device/server-dev-uuid/active-project'],
      ['store_delete', 'device/server-dev-uuid/active-project']
    ])
  })
})
