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
import { bumpAuthRecoveryGeneration } from './auth-recovery-generation'
import { DEVICE_CHALLENGE_WAIT_MS } from './device-auth'
import { type DeviceCredential, deviceDigest } from './device-credential'
import { loadDeviceCredential } from './device-credential-store'
import {
  __resetDeviceSessionsForTesting,
  getDeviceSession,
  markLegacyStoreMigrated,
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

  it('clears and stops persisting the shared token only after all three channels authenticate AND the legacy store marker is durable', async () => {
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

    // 3) Terminal channel authenticates with device credential -> 3/3 channels,
    //    but legacy store migration marker is NOT durable yet -> shared token MUST stay.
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
      await Promise.resolve()
      expect(isSharedTokenMigrated()).toBe(false)
      expect(window.localStorage.getItem('termul.webAuthToken')).toBe('legacy-shared-secret')
      expect(getWebAuthToken()).toBe('legacy-shared-secret')

      // 4) Persist durable legacy-store completion marker -> NOW shared token clears!
      expect(await markLegacyStoreMigrated('host-a')).toBe(true)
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

  it('never downgrades WebStoreSocket or WebTerminalClient to shared token when enrolled and authChallenge is missing', async () => {
    vi.useFakeTimers()
    try {
      await seedCredential('host-a', 'dev-1', 'enrolled-cred-1')
      setActiveHostId('host-a')
      setWebAuthToken('legacy-shared-token')
      MockAuthSocket.openFrames = [] // server omits authChallenge

      const storeSocket = new WebStoreSocket({
        url: 'ws://test/ws',
        WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
      })
      const storeConnect = storeSocket.connect().catch((err: unknown) => err)
      await vi.advanceTimersByTimeAsync(DEVICE_CHALLENGE_WAIT_MS + 50)
      const storeErr = await storeConnect
      expect(storeErr).toMatchObject({ code: 'DEVICE_CHALLENGE_MISSING' })
      expect(MockAuthSocket.instances[0].sent).toEqual([])

      const terminalClient = new WebTerminalClient(
        'ws://test/terminal/ws',
        MockAuthSocket as unknown as typeof WebSocket
      )
      try {
        const termConnect = terminalClient.connect().catch((err: unknown) => err)
        await vi.advanceTimersByTimeAsync(DEVICE_CHALLENGE_WAIT_MS + 50)
        const termErr = await termConnect
        expect(termErr).toBeInstanceOf(Error)
        expect((termErr as Error).message).toContain('challenge')
        expect(MockAuthSocket.instances[1].sent).toEqual([])
      } finally {
        terminalClient.dispose()
      }
    } finally {
      vi.useRealTimers()
    }
  })

  it('invokes host-side store_migrate_legacy_device once on approved v2 auth and clears the shared token only after host replies done', async () => {
    await seedCredential('host-a', 'server-dev-uuid', 'mig-store-cred')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-shared-token')
    window.localStorage.setItem('termul.deviceId', 'legacy-local-device')

    // HTTP + terminal already migrated; shared token must stay until host confirms store migration.
    expect(await recordDeviceChannelMigration('host-a', 'http')).toBe(false)
    expect(await recordDeviceChannelMigration('host-a', 'terminal')).toBe(false)
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('legacy-shared-token')

    const hostStore = new Map<string, unknown>([
      ['device/legacy-local-device/active-project', { _version: 1, data: 'proj-a' }],
      ['device/legacy-local-device/acp/sessions/index', { _version: 1, data: ['sess-1'] }],
      ['device/legacy-local-device/shell-layout', { _version: 1, data: { sidebar: 220 } }],
      ['device/server-dev-uuid/shell-layout', { _version: 1, data: { sidebar: 360 } }]
    ])

    let tokenDuringHostMigration: string | null = null
    let migrateCalls = 0
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'ws',
          nonce: 'mig-host-op-nonce',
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
            host: {
              id: 'host-a',
              displayName: 'Host',
              publicSpki: 'aG9zdC1zcGtp',
              generation: 1
            },
            device: { id: 'server-dev-uuid', approval: 'approved', access: 'full-control' },
            capabilities: { write: true, hostLocal: false }
          }
        }
      }
      if (req.type === 'store_migrate_legacy_device') {
        migrateCalls += 1
        tokenDuringHostMigration = window.localStorage.getItem('termul.webAuthToken')
        expect(req.payload).toEqual({
          legacyToken: 'legacy-shared-token'
        })
        const prefix = 'device/legacy-local-device/'
        let copied = 0
        let skipped = 0
        for (const [k, v] of Array.from(hostStore.entries())) {
          if (!k.startsWith(prefix)) continue
          const target = `device/server-dev-uuid/${k.slice(prefix.length)}`
          if (hostStore.has(target)) {
            skipped += 1
          } else {
            hostStore.set(target, v)
            copied += 1
          }
        }
        return {
          id: req.id,
          ok: true,
          payload: { done: true, alreadyDone: false, copied, skipped }
        }
      }
      if (req.type === 'store_read') {
        const key = String(req.payload.key)
        const value = hostStore.get(key) ?? null
        return { id: req.id, ok: true, payload: { value, revision: value ? 1 : 0 } }
      }
      if (req.type === 'store_delete') {
        hostStore.delete(String(req.payload.key))
        return { id: req.id, ok: true, payload: { existed: true } }
      }
      return { id: req.id, ok: true, payload: {} }
    }

    const api = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })

    // First device-scoped read triggers the single host-side migration op.
    expect(await api.read<string>('active-project')).toEqual({
      success: true,
      data: 'proj-a'
    })
    expect(await api.read<string[]>('acp/sessions/index')).toEqual({
      success: true,
      data: ['sess-1']
    })
    expect(await api.read<{ sidebar: number }>('shell-layout')).toEqual({
      success: true,
      data: { sidebar: 360 }
    })

    // Exactly one v2 socket opened (zero legacy v1 sockets) and one migration call.
    expect(MockAuthSocket.instances).toHaveLength(1)
    expect(migrateCalls).toBe(1)
    // Shared token was still intact when the host op ran, then cleared after host replied done.
    expect(tokenDuringHostMigration).toBe('legacy-shared-token')
    expect(credentialRecords.get('host-a')).toMatchObject({ legacyStoreMigrated: true })
    expect(isSharedTokenMigrated()).toBe(true)
    expect(window.localStorage.getItem('termul.webAuthToken')).toBeNull()
    expect(getWebAuthToken()).toBeNull()
  })

  it('never resurrects a deleted migrated key after reload even while the legacy partition and token still exist', async () => {
    await seedCredential('host-a', 'server-dev-uuid', 'mig-reload-cred')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-shared-token')
    window.localStorage.setItem('termul.deviceId', 'legacy-local-device')

    const hostStore = new Map<string, unknown>([
      ['device/legacy-local-device/active-project', { _version: 1, data: 'proj-legacy' }]
    ])
    const hostMarkers = new Set<string>()
    let migrateCalls = 0

    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'ws',
          nonce: 'mig-reload-nonce',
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
            host: {
              id: 'host-a',
              displayName: 'Host',
              publicSpki: 'aG9zdC1zcGtp',
              generation: 1
            },
            device: { id: 'server-dev-uuid', approval: 'approved', access: 'full-control' },
            capabilities: { write: true, hostLocal: false }
          }
        }
      }
      if (req.type === 'store_migrate_legacy_device') {
        migrateCalls += 1
        expect(req.payload).toEqual({ legacyToken: 'legacy-shared-token' })
        const marker = 'legacy-local-device'
        if (hostMarkers.has(marker)) {
          return {
            id: req.id,
            ok: true,
            payload: { done: true, alreadyDone: true, copied: 0, skipped: 0 }
          }
        }
        hostMarkers.add(marker)
        const prefix = 'device/legacy-local-device/'
        let copied = 0
        for (const [k, v] of Array.from(hostStore.entries())) {
          if (!k.startsWith(prefix)) continue
          const target = `device/server-dev-uuid/${k.slice(prefix.length)}`
          if (!hostStore.has(target)) {
            hostStore.set(target, v)
            copied += 1
          }
        }
        return {
          id: req.id,
          ok: true,
          payload: { done: true, alreadyDone: false, copied, skipped: 0 }
        }
      }
      if (req.type === 'store_read') {
        const key = String(req.payload.key)
        const value = hostStore.get(key) ?? null
        return { id: req.id, ok: true, payload: { value, revision: value ? 1 : 0 } }
      }
      if (req.type === 'store_delete') {
        hostStore.delete(String(req.payload.key))
        return { id: req.id, ok: true, payload: { existed: true } }
      }
      return { id: req.id, ok: true, payload: {} }
    }

    // First boot: host migration runs, copies active-project, then user deletes active-project.
    const boot1 = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    expect(await boot1.read<string>('active-project')).toEqual({
      success: true,
      data: 'proj-legacy'
    })
    expect((await boot1.delete('active-project')).success).toBe(true)

    // Note: http/terminal have not migrated yet, so legacy token AND legacy store entry STILL exist!
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('legacy-shared-token')
    expect(hostStore.get('device/legacy-local-device/active-project')).toEqual({
      _version: 1,
      data: 'proj-legacy'
    })

    // Simulate full browser reload with brand-new createWebPersistenceApi instance.
    const socketsBeforeReload = MockAuthSocket.instances.length
    const boot2 = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    const afterReload = await boot2.read<string>('active-project')
    expect(afterReload).toEqual({
      success: false,
      code: 'KEY_NOT_FOUND',
      error: 'Key not found: active-project'
    })
    expect(MockAuthSocket.instances.length - socketsBeforeReload).toBe(1)
    expect(migrateCalls).toBe(1)
  })

  it('keeps the shared token and retries on next boot when host store_migrate_legacy_device fails', async () => {
    await seedCredential('host-a', 'server-dev-uuid', 'mig-retry-cred')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-retry-token')
    window.localStorage.setItem('termul.deviceId', 'legacy-local-device')

    expect(await recordDeviceChannelMigration('host-a', 'http')).toBe(false)
    expect(await recordDeviceChannelMigration('host-a', 'terminal')).toBe(false)

    const hostStore = new Map<string, unknown>([
      ['device/legacy-local-device/active-project', { _version: 1, data: 'proj-retry' }]
    ])
    let failMigration = true

    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'ws',
          nonce: 'mig-retry-nonce',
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
            host: {
              id: 'host-a',
              displayName: 'Host',
              publicSpki: 'aG9zdC1zcGtp',
              generation: 1
            },
            device: { id: 'server-dev-uuid', approval: 'approved', access: 'full-control' },
            capabilities: { write: true, hostLocal: false }
          }
        }
      }
      if (req.type === 'store_migrate_legacy_device') {
        if (failMigration) {
          return {
            id: req.id,
            ok: false,
            err: { code: 'STORE_WRITE_FAILED', message: 'transient host io error' }
          }
        }
        hostStore.set(
          'device/server-dev-uuid/active-project',
          hostStore.get('device/legacy-local-device/active-project')
        )
        return {
          id: req.id,
          ok: true,
          payload: { done: true, alreadyDone: false, copied: 1, skipped: 0 }
        }
      }
      if (req.type === 'store_read') {
        const key = String(req.payload.key)
        const value = hostStore.get(key) ?? null
        return { id: req.id, ok: true, payload: { value, revision: value ? 1 : 0 } }
      }
      return { id: req.id, ok: true, payload: {} }
    }

    // Boot 1: host migration fails -> no marker written, shared token kept.
    const boot1 = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    const boot1Read = await boot1.read<string>('active-project')
    expect(boot1Read).toEqual({
      success: false,
      code: 'KEY_NOT_FOUND',
      error: 'Key not found: active-project'
    })
    expect(
      (credentialRecords.get('host-a') as DeviceCredential | undefined)?.legacyStoreMigrated
    ).toBeUndefined()
    expect(isSharedTokenMigrated()).toBe(false)
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('legacy-retry-token')

    // Boot 2: fresh instance retries migration, host replies done, marker persisted, shared token cleared.
    failMigration = false
    const boot2 = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    expect(await boot2.read<string>('active-project')).toEqual({
      success: true,
      data: 'proj-retry'
    })
    expect(
      (credentialRecords.get('host-a') as DeviceCredential | undefined)?.legacyStoreMigrated
    ).toBe(true)
    expect(isSharedTokenMigrated()).toBe(true)
    expect(window.localStorage.getItem('termul.webAuthToken')).toBeNull()
  })

  it('clears nothing and stops retrying across reloads when host replies STORE_NO_LEGACY_DEVICE', async () => {
    await seedCredential('host-a', 'server-dev-uuid', 'mig-no-legacy-cred')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-kept-token')
    window.localStorage.setItem('termul.deviceId', 'legacy-local-device')

    expect(await recordDeviceChannelMigration('host-a', 'http')).toBe(false)
    expect(await recordDeviceChannelMigration('host-a', 'terminal')).toBe(false)

    let migrateCalls = 0
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'ws',
          nonce: 'mig-no-legacy-nonce',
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
            host: {
              id: 'host-a',
              displayName: 'Host',
              publicSpki: 'aG9zdC1zcGtp',
              generation: 1
            },
            device: { id: 'server-dev-uuid', approval: 'approved', access: 'full-control' },
            capabilities: { write: true, hostLocal: false }
          }
        }
      }
      if (req.type === 'store_migrate_legacy_device') {
        migrateCalls += 1
        expect(req.payload).toEqual({ legacyToken: 'legacy-kept-token' })
        return {
          id: req.id,
          ok: false,
          err: {
            code: 'STORE_NO_LEGACY_DEVICE',
            message: 'this device has no recorded legacy store partition'
          }
        }
      }
      if (req.type === 'store_read') {
        return { id: req.id, ok: true, payload: { value: null, revision: 0 } }
      }
      return { id: req.id, ok: true, payload: {} }
    }

    // Boot 1: host refuses with STORE_NO_LEGACY_DEVICE -> client clears nothing and stops retrying.
    const boot1 = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    expect(await boot1.read<string>('active-project')).toEqual({
      success: false,
      code: 'KEY_NOT_FOUND',
      error: 'Key not found: active-project'
    })
    expect(await boot1.read<string>('shell-layout')).toEqual({
      success: false,
      code: 'KEY_NOT_FOUND',
      error: 'Key not found: shell-layout'
    })
    expect(migrateCalls).toBe(1)
    expect(isSharedTokenMigrated()).toBe(false)
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('legacy-kept-token')
    expect(getWebAuthToken()).toBe('legacy-kept-token')
    expect(credentialRecords.get('host-a')).toMatchObject({
      legacyStoreMigrationRefused: true
    })
    expect(
      (credentialRecords.get('host-a') as DeviceCredential | undefined)?.legacyStoreMigrated
    ).toBeUndefined()

    // Boot 2 (simulated full reload): still does NOT retry and still clears nothing.
    const boot2 = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    expect(await boot2.read<string>('active-project')).toEqual({
      success: false,
      code: 'KEY_NOT_FOUND',
      error: 'Key not found: active-project'
    })
    expect(migrateCalls).toBe(1)
    expect(isSharedTokenMigrated()).toBe(false)
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('legacy-kept-token')
  })

  it('does not persist a forbidden legacy migration refusal and retries on a later boot once the device has full control', async () => {
    await seedCredential('host-a', 'server-dev-uuid', 'mig-forbidden-cred')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-forbidden-token')
    window.localStorage.setItem('termul.deviceId', 'legacy-local-device')

    // HTTP + terminal already authenticated with the device credential.
    expect(await recordDeviceChannelMigration('host-a', 'http')).toBe(false)
    expect(await recordDeviceChannelMigration('host-a', 'terminal')).toBe(false)

    let viewOnly = true
    let migrateCalls = 0
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'ws',
          nonce: 'mig-forbidden-nonce',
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
            host: {
              id: 'host-a',
              displayName: 'Host',
              publicSpki: 'aG9zdC1zcGtp',
              generation: 1
            },
            device: {
              id: 'server-dev-uuid',
              approval: 'approved',
              access: viewOnly ? 'view-only' : 'full-control'
            },
            capabilities: { write: !viewOnly, hostLocal: false }
          }
        }
      }
      if (req.type === 'store_migrate_legacy_device') {
        migrateCalls += 1
        if (viewOnly) {
          return {
            id: req.id,
            ok: false,
            err: {
              code: 'forbidden',
              message: 'legacy device store migration requires full-control device access'
            }
          }
        }
        expect(req.payload).toEqual({ legacyToken: 'legacy-forbidden-token' })
        return {
          id: req.id,
          ok: true,
          payload: { done: true, alreadyDone: false, copied: 1, skipped: 0 }
        }
      }
      if (req.type === 'store_read') {
        return { id: req.id, ok: true, payload: { value: null, revision: 0 } }
      }
      return { id: req.id, ok: true, payload: {} }
    }

    // Boot 1 (view-only grant): the host refuses with `forbidden`. Nothing is
    // persisted as permanent and the shared token is kept.
    const boot1 = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    expect(await boot1.read<string>('active-project')).toEqual({
      success: false,
      code: 'KEY_NOT_FOUND',
      error: 'Key not found: active-project'
    })
    expect(await boot1.read<string>('shell-layout')).toEqual({
      success: false,
      code: 'KEY_NOT_FOUND',
      error: 'Key not found: shell-layout'
    })
    expect(migrateCalls).toBe(1)
    expect(credentialRecords.get('host-a')).not.toHaveProperty('legacyStoreMigrationRefused')
    expect(
      (credentialRecords.get('host-a') as DeviceCredential).legacyStoreMigrated
    ).toBeUndefined()
    expect(isSharedTokenMigrated()).toBe(false)
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('legacy-forbidden-token')

    // Administrator grants full control: the next authenticated boot retries
    // and, once the host replies done, marks the migration complete.
    viewOnly = false
    const boot2 = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    expect(await boot2.read<string>('active-project')).toEqual({
      success: false,
      code: 'KEY_NOT_FOUND',
      error: 'Key not found: active-project'
    })
    expect(migrateCalls).toBe(2)
    expect(credentialRecords.get('host-a')).toMatchObject({ legacyStoreMigrated: true })
    expect(isSharedTokenMigrated()).toBe(true)
    expect(window.localStorage.getItem('termul.webAuthToken')).toBeNull()
  })

  it('keeps migration pending without a legacy token and runs it when a token is supplied later', async () => {
    await seedCredential('host-a', 'server-dev-uuid', 'mig-late-token-cred')
    setActiveHostId('host-a')
    window.localStorage.setItem('termul.deviceId', 'legacy-local-device')
    // No shared token exists at upgrade: it was only session-cached in private
    // mode (or its storage was cleared) and is gone now.
    expect(getWebAuthToken()).toBeNull()
    expect(await recordDeviceChannelMigration('host-a', 'http')).toBe(false)
    expect(await recordDeviceChannelMigration('host-a', 'terminal')).toBe(false)
    expect(await recordDeviceChannelMigration('host-a', 'ws')).toBe(false)

    let migrateCalls = 0
    const hostStore = new Map<string, unknown>()
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'ws',
          nonce: 'mig-late-token-nonce',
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
            host: {
              id: 'host-a',
              displayName: 'Host',
              publicSpki: 'aG9zdC1zcGtp',
              generation: 1
            },
            device: { id: 'server-dev-uuid', approval: 'approved', access: 'full-control' },
            capabilities: { write: true, hostLocal: false }
          }
        }
      }
      if (req.type === 'store_migrate_legacy_device') {
        migrateCalls += 1
        expect(req.payload).toEqual({ legacyToken: 'late-shared-token' })
        hostStore.set('device/server-dev-uuid/active-project', {
          _version: 1,
          data: 'proj-late'
        })
        return {
          id: req.id,
          ok: true,
          payload: { done: true, alreadyDone: false, copied: 1, skipped: 0 }
        }
      }
      if (req.type === 'store_read') {
        const key = String(req.payload.key)
        const value = hostStore.get(key) ?? null
        return { id: req.id, ok: true, payload: { value, revision: value ? 1 : 0 } }
      }
      return { id: req.id, ok: true, payload: {} }
    }

    const boot = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })

    // No token: channels authenticate with the device key, nothing is migrated
    // or marked, and the v2 partition is simply empty.
    expect(await boot.read<string>('active-project')).toEqual({
      success: false,
      code: 'KEY_NOT_FOUND',
      error: 'Key not found: active-project'
    })
    expect(migrateCalls).toBe(0)
    expect(
      (credentialRecords.get('host-a') as DeviceCredential).legacyStoreMigrated
    ).toBeUndefined()
    expect((credentialRecords.get('host-a') as DeviceCredential).migrated).toBeUndefined()
    expect(isSharedTokenMigrated()).toBe(false)

    // The operator re-supplies the lost shared token (the same persistence path
    // as submitWebAuthToken / a `#token=` fragment).
    setWebAuthToken('late-shared-token')
    expect(await boot.read<string>('active-project')).toEqual({
      success: true,
      data: 'proj-late'
    })
    expect(migrateCalls).toBe(1)
    expect(credentialRecords.get('host-a')).toMatchObject({ legacyStoreMigrated: true })
    expect(isSharedTokenMigrated()).toBe(true)
    expect(window.localStorage.getItem('termul.webAuthToken')).toBeNull()
  })

  it('persists a permanent STORE_LEGACY_ALREADY_CLAIMED refusal and never retries it', async () => {
    await seedCredential('host-a', 'server-dev-uuid', 'mig-claimed-cred')
    setActiveHostId('host-a')
    setWebAuthToken('legacy-claimed-token')
    window.localStorage.setItem('termul.deviceId', 'legacy-local-device')

    expect(await recordDeviceChannelMigration('host-a', 'http')).toBe(false)
    expect(await recordDeviceChannelMigration('host-a', 'terminal')).toBe(false)

    let migrateCalls = 0
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'ws',
          nonce: 'mig-claimed-nonce',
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
            host: {
              id: 'host-a',
              displayName: 'Host',
              publicSpki: 'aG9zdC1zcGtp',
              generation: 1
            },
            device: { id: 'server-dev-uuid', approval: 'approved', access: 'full-control' },
            capabilities: { write: true, hostLocal: false }
          }
        }
      }
      if (req.type === 'store_migrate_legacy_device') {
        migrateCalls += 1
        return {
          id: req.id,
          ok: false,
          err: {
            code: 'STORE_LEGACY_ALREADY_CLAIMED',
            message: 'legacy device partition has already been claimed by another device'
          }
        }
      }
      if (req.type === 'store_read') {
        return { id: req.id, ok: true, payload: { value: null, revision: 0 } }
      }
      return { id: req.id, ok: true, payload: {} }
    }

    // Boot 1: permanent refusal -> durable marker, no completion, token kept.
    const boot1 = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    expect(await boot1.read<string>('active-project')).toEqual({
      success: false,
      code: 'KEY_NOT_FOUND',
      error: 'Key not found: active-project'
    })
    expect(migrateCalls).toBe(1)
    expect(credentialRecords.get('host-a')).toMatchObject({
      legacyStoreMigrationRefused: true
    })
    expect(
      (credentialRecords.get('host-a') as DeviceCredential).legacyStoreMigrated
    ).toBeUndefined()
    expect(isSharedTokenMigrated()).toBe(false)
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('legacy-claimed-token')

    // Boot 2 (simulated reload): the permanent marker stops further calls.
    const boot2 = createWebPersistenceApi({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    expect(await boot2.read<string>('active-project')).toEqual({
      success: false,
      code: 'KEY_NOT_FOUND',
      error: 'Key not found: active-project'
    })
    expect(migrateCalls).toBe(1)
    expect(isSharedTokenMigrated()).toBe(false)
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('legacy-claimed-token')
  })

  it('does not clear a newly supplied token from a stale migrated flag without host confirmation', async () => {
    await seedCredential('host-a', 'dev-1', 'stale-migrated-cred')
    // A record written by an earlier build that inferred completion from a
    // missing token: `migrated` is set, but the host never confirmed a copy.
    credentialRecords.set('host-a', {
      ...(credentialRecords.get('host-a') as DeviceCredential),
      migrated: true
    })
    setActiveHostId('host-a')
    setWebAuthToken('fresh-shared-token')

    expect(await recordDeviceChannelMigration('host-a', 'http')).toBe(false)
    expect(await recordDeviceChannelMigration('host-a', 'terminal')).toBe(false)
    expect(await recordDeviceChannelMigration('host-a', 'ws')).toBe(false)

    expect(isSharedTokenMigrated()).toBe(false)
    expect(getWebAuthToken()).toBe('fresh-shared-token')
    expect(window.localStorage.getItem('termul.webAuthToken')).toBe('fresh-shared-token')
  })

  it('rejects WebTerminalClient.connect when the socket closes during async credential lookup before authenticate is sent', async () => {
    await seedCredential('host-a', 'dev-1', 'term-close-cred')
    setActiveHostId('host-a')

    let releaseLookup: ((val: unknown) => void) | null = null
    vi.mocked(loadDeviceCredential).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          releaseLookup = resolve
        })
    )

    const client = new WebTerminalClient(
      'ws://test/terminal/ws',
      MockAuthSocket as unknown as typeof WebSocket
    )
    try {
      const connectPromise = client.connect()
      await vi.waitFor(() => expect(releaseLookup).not.toBeNull())
      // Host closes immediately while IndexedDB/WebCrypto is still pending.
      MockAuthSocket.instances[0].close()
      await expect(connectPromise).rejects.toThrow(/closed/i)
      releaseLookup?.(credentialRecords.get('host-a'))
      expect(MockAuthSocket.instances[0].sent).toEqual([])
    } finally {
      client.dispose()
    }
  })

  it('recovers WebStoreSocket after DEVICE_REVOKED once explicit recovery bumps auth generation', async () => {
    await seedCredential('host-a', 'dev-1', 'store-revoked-cred')
    setActiveHostId('host-a')
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'ws',
          nonce: 'store-rev-nonce',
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
    // Still halted before recovery -> does not open a second socket.
    await expect(storeSocket.connect()).rejects.toMatchObject({ code: 'DEVICE_REVOKED' })
    expect(MockAuthSocket.instances).toHaveLength(1)

    // User re-pairs / submits valid token -> recovery generation bumps -> connect succeeds.
    await seedCredential('host-a', 'dev-2', 'store-fresh-cred')
    bumpAuthRecoveryGeneration()
    MockAuthSocket.replyFactory = (req) => ({
      id: req.id,
      ok: true,
      payload: {
        version: 2,
        host: { id: 'host-a', displayName: 'Host', publicSpki: 'aG9zdC1zcGtp', generation: 1 },
        device: { id: 'dev-2', approval: 'approved', access: 'full-control' },
        capabilities: { write: true, hostLocal: false }
      }
    })
    await expect(storeSocket.connect()).resolves.toBeUndefined()
    expect(MockAuthSocket.instances).toHaveLength(2)
  })

  it('ignores HostKeyChanged from a superseded WebStoreSocket without closing a newer healthy socket', async () => {
    const seeded = await seedCredential('host-a', 'dev-1', 'store-superseded-cred', 'aG9zdC1zcGtp')
    setActiveHostId('host-a')

    let releaseFirstLookup: ((val: unknown) => void) | null = null
    vi.mocked(loadDeviceCredential)
      .mockResolvedValueOnce(seeded) // hasStoredDeviceCredential() on socket 0
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            releaseFirstLookup = resolve
          })
      ) // buildDeviceCredentialPayload() on socket 0

    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'WRONG-HOST-SPKI',
          carrier: 'ws',
          nonce: 'superseded-nonce',
          expiresAt: Date.now() + 30_000
        }
      }
    ]

    const storeSocket = new WebStoreSocket({
      url: 'ws://test/ws',
      WebSocketImpl: MockAuthSocket as unknown as typeof WebSocket
    })
    const firstConnect = storeSocket.connect().catch((err: unknown) => err)
    await vi.waitFor(() => expect(releaseFirstLookup).not.toBeNull())

    // Supersede the first attempt by closing it and opening a fresh healthy socket.
    storeSocket.close()
    await firstConnect
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'ws',
          nonce: 'healthy-nonce',
          expiresAt: Date.now() + 30_000
        }
      }
    ]
    await storeSocket.connect()
    expect(MockAuthSocket.instances[1].readyState).toBe(MockAuthSocket.OPEN)

    // Now the stale first lookup finishes and throws HostKeyChanged inside buildDeviceCredentialPayload.
    releaseFirstLookup?.(seeded)
    await new Promise((r) => setTimeout(r, 20))

    // Gate must NOT flip to unauthorized and socket 1 must stay open.
    expect(getWebAuthGateState().status).not.toBe('unauthorized')
    expect(MockAuthSocket.instances[1].readyState).toBe(MockAuthSocket.OPEN)
  })

  it('recovers WebTerminalClient after REMOTE_POLICY_OFF once explicit policy recovery succeeds', async () => {
    await seedCredential('host-a', 'dev-1', 'term-policy-cred')
    setActiveHostId('host-a')
    MockAuthSocket.openFrames = [
      {
        type: 'authChallenge',
        payload: {
          version: 2,
          hostId: 'host-a',
          publicSpki: 'aG9zdC1zcGtp',
          carrier: 'terminal/ws',
          nonce: 'term-policy-nonce',
          expiresAt: Date.now() + 30_000
        }
      }
    ]
    MockAuthSocket.replyFactory = (req) => ({
      id: req.id,
      success: false,
      code: 'REMOTE_POLICY_OFF',
      error: 'Turned off by your administrator'
    })

    const client = new WebTerminalClient(
      'ws://test/terminal/ws',
      MockAuthSocket as unknown as typeof WebSocket
    )
    try {
      await expect(client.connect()).rejects.toThrow('Turned off by your administrator')
      expect(getWebAuthGateState()).toMatchObject({ status: 'policy-off', reason: 'policy-off' })
      // Stays paused until recovery.
      await expect(client.connect()).rejects.toThrow('Turned off by your administrator')
      expect(MockAuthSocket.instances).toHaveLength(1)

      // Administrator restores access -> explicit retry bumps auth recovery generation -> client reconnects.
      bumpAuthRecoveryGeneration()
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
      await expect(client.connect()).resolves.toBeUndefined()
      expect(MockAuthSocket.instances).toHaveLength(2)
    } finally {
      client.dispose()
    }
  })
})
