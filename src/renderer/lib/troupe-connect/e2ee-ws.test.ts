import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  ROUTE_STANDBY_HEALTH_MS,
  ROUTE_VOLUNTARY_SWITCH_DWELL_MS,
  RouteSwitchPolicy
} from '@/lib/route-racer'
import {
  buildConnectApiUrl,
  buildGithubOAuthStartUrl,
  consumeConnectSessionFragment,
  DEFAULT_CONNECT_URL,
  normalizeConnectServerUrl,
  pollDesktopGithubSignIn,
  savePersistedConnectSession,
  startDesktopGithubSignInPoll
} from './client'
import {
  acceptE2eeHello,
  createE2eeRelayWebSocket,
  type E2eeClientFrame,
  type E2eeEncryptedFrame,
  type E2eeHelloFrame,
  e2eeHelloTranscript,
  fromBase64Url,
  toBase64Url
} from './e2ee-ws'
import { saveCrossHostLaunchIntent, useTroupeConnectStore } from './store'

async function makeMockHostHello(hostId = 'host-alpha', channelId = 'chan-1') {
  const identityPair = await crypto.subtle.generateKey(
    { name: 'ECDSA', namedCurve: 'P-256' },
    true,
    ['sign', 'verify']
  )
  const hostPublicSpki = toBase64Url(
    new Uint8Array(await crypto.subtle.exportKey('spki', identityPair.publicKey))
  )

  const ephPair = await crypto.subtle.generateKey({ name: 'ECDH', namedCurve: 'P-256' }, true, [
    'deriveBits'
  ])
  const ephemeralSpki = toBase64Url(
    new Uint8Array(await crypto.subtle.exportKey('spki', ephPair.publicKey))
  )

  const transcript = e2eeHelloTranscript(hostId, channelId, ephemeralSpki)
  const sig = await crypto.subtle.sign(
    { name: 'ECDSA', hash: 'SHA-256' },
    identityPair.privateKey,
    new TextEncoder().encode(transcript)
  )

  const hello: E2eeHelloFrame = {
    type: 'e2ee_hello',
    version: 1,
    hostId,
    channelId,
    hostPublicSpki,
    ephemeralSpki,
    signature: toBase64Url(new Uint8Array(sig))
  }

  async function deriveHostKeys(clientReply: E2eeClientFrame) {
    const clientPub = await crypto.subtle.importKey(
      'spki',
      fromBase64Url(clientReply.ephemeralSpki),
      { name: 'ECDH', namedCurve: 'P-256' },
      false,
      []
    )
    const sharedBits = await crypto.subtle.deriveBits(
      { name: 'ECDH', public: clientPub },
      ephPair.privateKey,
      256
    )
    const hkdfKey = await crypto.subtle.importKey('raw', sharedBits, 'HKDF', false, ['deriveKey'])
    const salt = new TextEncoder().encode(channelId)
    const c2hKey = await crypto.subtle.deriveKey(
      {
        name: 'HKDF',
        hash: 'SHA-256',
        salt,
        info: new TextEncoder().encode('troupe-e2ee-c2h-v1')
      },
      hkdfKey,
      { name: 'AES-GCM', length: 256 },
      false,
      ['decrypt']
    )
    const h2cKey = await crypto.subtle.deriveKey(
      {
        name: 'HKDF',
        hash: 'SHA-256',
        salt,
        info: new TextEncoder().encode('troupe-e2ee-h2c-v1')
      },
      hkdfKey,
      { name: 'AES-GCM', length: 256 },
      false,
      ['encrypt']
    )
    return { c2hKey, h2cKey }
  }

  return { hello, hostPublicSpki, deriveHostKeys }
}

function makeTestNonce(direction: number, seq: number): Uint8Array<ArrayBuffer> {
  const nonce = new Uint8Array(new ArrayBuffer(12))
  nonce[0] = direction
  const view = new DataView(nonce.buffer)
  view.setUint32(4, 0, false)
  view.setUint32(8, seq >>> 0, false)
  return nonce
}

describe('Troupe Connect WebCrypto E2EE WebSocket', () => {
  afterEach(() => {
    vi.restoreAllMocks()
    savePersistedConnectSession(null)
    try {
      globalThis.sessionStorage?.clear()
    } catch {
      // ignore
    }
  })

  it('verifies pinned host ECDSA signature and seals/opens frames with zero plaintext on wire', async () => {
    const { hello, hostPublicSpki, deriveHostKeys } = await makeMockHostHello()
    const { session, reply } = await acceptE2eeHello(hello, hostPublicSpki)
    const { c2hKey, h2cKey } = await deriveHostKeys(reply)

    const secretPayload = JSON.stringify({
      type: 'projects.ensure_repo',
      ephemeralCloneToken: 'ghs_super_secret_ephemeral_1h_token'
    })
    const wireFrame = await session.sealText(secretPayload)
    expect(wireFrame).not.toContain('ghs_super_secret_ephemeral_1h_token')
    expect(wireFrame).not.toContain('projects.ensure_repo')

    const parsed = JSON.parse(wireFrame) as E2eeEncryptedFrame
    expect(parsed.type).toBe('e2ee_msg')
    expect(parsed.seq).toBe(0)

    const decryptedAtHost = new TextDecoder().decode(
      await crypto.subtle.decrypt(
        { name: 'AES-GCM', iv: makeTestNonce(1, 0) },
        c2hKey,
        fromBase64Url(parsed.ct)
      )
    )
    expect(decryptedAtHost).toBe(secretPayload)

    // Host -> client encrypted reply + replay rejection
    const hostCt = await crypto.subtle.encrypt(
      { name: 'AES-GCM', iv: makeTestNonce(2, 0) },
      h2cKey,
      new TextEncoder().encode('{"ok":true}')
    )
    const hostWire = JSON.stringify({
      type: 'e2ee_msg',
      seq: 0,
      ct: toBase64Url(new Uint8Array(hostCt))
    })
    expect(await session.openText(hostWire)).toBe('{"ok":true}')
    await expect(session.openText(hostWire)).rejects.toThrow(/replayed/i)
  })

  it('rejects MITM key mismatches and tampered hello signatures', async () => {
    const { hello } = await makeMockHostHello('host-1', 'chan-1')
    const other = await makeMockHostHello('host-2', 'chan-2')

    await expect(acceptE2eeHello(hello, other.hostPublicSpki)).rejects.toThrow(/mismatch/i)

    const tampered: E2eeHelloFrame = { ...hello, channelId: 'chan-tampered' }
    await expect(acceptE2eeHello(tampered, hello.hostPublicSpki)).rejects.toThrow(
      /signature verification failed/i
    )
  })

  it('wraps a raw WebSocket, holds open until E2EE hello completes, and encrypts queued sends', async () => {
    const { hello, hostPublicSpki, deriveHostKeys } = await makeMockHostHello('host-ws', 'chan-ws')
    const sentOnWire: string[] = []
    let rawInstance: FakeRawSocket | null = null

    class FakeRawSocket {
      static CONNECTING = 0
      static OPEN = 1
      static CLOSING = 2
      static CLOSED = 3
      readyState = WebSocket.OPEN
      onopen: ((ev: Event) => void) | null = null
      onmessage: ((ev: MessageEvent) => void) | null = null
      onerror: ((ev: Event) => void) | null = null
      onclose: ((ev: CloseEvent) => void) | null = null
      constructor(public url: string) {
        rawInstance = this
      }
      send(data: string) {
        sentOnWire.push(data)
      }
      close() {
        this.readyState = WebSocket.CLOSED
      }
    }

    const wrapped = createE2eeRelayWebSocket(
      'wss://connect.usetroupe.dev/v1/relay/host-ws/ws',
      hostPublicSpki,
      FakeRawSocket as unknown as typeof WebSocket
    )
    expect(wrapped.readyState).toBe(WebSocket.CONNECTING)

    let opened = false
    wrapped.onopen = () => {
      opened = true
    }
    wrapped.send('{"type":"ping","secret":"alpha"}')
    expect(sentOnWire).toHaveLength(0)

    rawInstance!.onmessage?.(new MessageEvent('message', { data: JSON.stringify(hello) }))
    await new Promise((r) => setTimeout(r, 40))

    expect(opened).toBe(true)
    expect(wrapped.readyState).toBe(WebSocket.OPEN)
    expect(sentOnWire).toHaveLength(2)

    const clientReply = JSON.parse(sentOnWire[0]!) as E2eeClientFrame
    expect(clientReply.type).toBe('e2ee_client')
    expect(sentOnWire[1]).not.toContain('alpha')

    const { c2hKey } = await deriveHostKeys(clientReply)
    const encryptedMsg = JSON.parse(sentOnWire[1]!) as E2eeEncryptedFrame
    const pt = new TextDecoder().decode(
      await crypto.subtle.decrypt(
        { name: 'AES-GCM', iv: makeTestNonce(1, 0) },
        c2hKey,
        fromBase64Url(encryptedMsg.ct)
      )
    )
    expect(pt).toBe('{"type":"ping","secret":"alpha"}')
  })

  it('stays CLOSED and never emits open when raw socket closes while acceptE2eeHello is in flight', async () => {
    const { hello, hostPublicSpki } = await makeMockHostHello('host-race', 'chan-race')
    const sentOnWire: string[] = []
    let rawInstance: FakeRawSocket | null = null

    class FakeRawSocket {
      static CONNECTING = 0
      static OPEN = 1
      static CLOSING = 2
      static CLOSED = 3
      readyState = WebSocket.OPEN
      onopen: ((ev: Event) => void) | null = null
      onmessage: ((ev: MessageEvent) => void) | null = null
      onerror: ((ev: Event) => void) | null = null
      onclose: ((ev: CloseEvent) => void) | null = null
      constructor(public url: string) {
        rawInstance = this
      }
      send(data: string) {
        sentOnWire.push(data)
      }
      close() {
        this.readyState = WebSocket.CLOSED
      }
    }

    const wrapped = createE2eeRelayWebSocket(
      'wss://connect.usetroupe.dev/v1/relay/host-race/ws',
      hostPublicSpki,
      FakeRawSocket as unknown as typeof WebSocket
    )

    let opened = false
    wrapped.onopen = () => {
      opened = true
    }
    wrapped.addEventListener('open', () => {
      opened = true
    })

    // Start async hello verification, then immediately close raw socket while WebCrypto is in flight.
    rawInstance!.onmessage?.(new MessageEvent('message', { data: JSON.stringify(hello) }))
    rawInstance!.readyState = WebSocket.CLOSED
    rawInstance!.onclose?.({ code: 1000 } as CloseEvent)

    await new Promise((r) => setTimeout(r, 50))

    expect(opened).toBe(false)
    expect(wrapped.readyState).toBe(WebSocket.CLOSED)
    expect(sentOnWire).toHaveLength(0)
  })
})

describe('RouteSwitchPolicy relay upgrade & Troupe Connect client/store contracts', () => {
  afterEach(() => {
    vi.restoreAllMocks()
    savePersistedConnectSession(null)
    try {
      globalThis.sessionStorage?.clear()
    } catch {
      // ignore
    }
  })

  it('voluntarily switches from relay to lan after health and dwell windows', () => {
    const policy = new RouteSwitchPolicy()
    const relayRoute = { kind: 'relay' as const, url: 'https://connect.usetroupe.dev' }
    const lanRoute = { kind: 'lan' as const, url: 'http://192.168.1.42:7777' }

    const t0 = 100_000
    policy.noteVoluntarySwitch(t0)
    policy.noteHealthy(lanRoute.url, t0 + 5_000)

    // Before standby health window elapses -> false
    expect(
      policy.shouldSwitch({
        current: relayRoute,
        candidate: lanRoute,
        currentFailed: false,
        now: t0 + 5_000 + ROUTE_STANDBY_HEALTH_MS - 1
      })
    ).toBe(false)

    // Health window met, but voluntary switch dwell window not yet elapsed -> false
    expect(
      policy.shouldSwitch({
        current: relayRoute,
        candidate: lanRoute,
        currentFailed: false,
        now: t0 + ROUTE_VOLUNTARY_SWITCH_DWELL_MS - 1
      })
    ).toBe(false)

    // Both standby health and voluntary switch dwell windows satisfied -> true
    expect(
      policy.shouldSwitch({
        current: relayRoute,
        candidate: lanRoute,
        currentFailed: false,
        now: t0 + ROUTE_VOLUNTARY_SWITCH_DWELL_MS + ROUTE_STANDBY_HEALTH_MS
      })
    ).toBe(true)
  })

  it('normalizeConnectServerUrl rejects private plaintext HTTP and userinfo, allowing only HTTPS and loopback HTTP', () => {
    const fallback = normalizeConnectServerUrl(DEFAULT_CONNECT_URL)
    expect(normalizeConnectServerUrl('http://192.168.1.1:8787')).toBe(fallback)
    expect(normalizeConnectServerUrl('http://10.0.0.5:8787/v1')).toBe(fallback)
    expect(normalizeConnectServerUrl('https://user:secret@connect.example.com')).toBe(fallback)
    expect(normalizeConnectServerUrl('ftp://connect.example.com')).toBe(fallback)

    expect(normalizeConnectServerUrl('http://127.0.0.1:8787/path?x=1')).toBe(
      'http://127.0.0.1:8787'
    )
    expect(normalizeConnectServerUrl('http://localhost:8787/')).toBe('http://localhost:8787')
    expect(normalizeConnectServerUrl('http://[::1]:8787/')).toBe('http://[::1]:8787')
    expect(normalizeConnectServerUrl('https://connect.example.com/custom')).toBe(
      'https://connect.example.com'
    )
    expect(buildConnectApiUrl('https://connect.example.com', '/v1/meta')).toBe(
      'https://connect.example.com/v1/meta'
    )
  })

  it('consumeConnectSessionFragment rejects mismatched connect_url in location.hash and severs hash taint', () => {
    buildGithubOAuthStartUrl('https://connect.usetroupe.dev', 'http://localhost:5173/')
    window.history.replaceState(
      null,
      '',
      '/#connect_session=tcs_test_123&connect_url=https%3A%2F%2Fevil.example.com'
    )
    expect(consumeConnectSessionFragment()).toBeNull()

    buildGithubOAuthStartUrl('https://connect.example.com', 'http://localhost:5173/')
    window.history.replaceState(
      null,
      '',
      '/#connect_session=tcs_valid_456&connect_url=https%3A%2F%2Fconnect.example.com'
    )
    const accepted = consumeConnectSessionFragment()
    expect(accepted).not.toBeNull()
    expect(accepted?.connectUrl).toBe('https://connect.example.com')
    expect(accepted?.sessionToken).toBe('tcs_valid_456')
  })

  it('startDesktopGithubSignInPoll + pollDesktopGithubSignIn sends poll_ticket and X-Troupe-Poll-Secret and aborts immediately on failed status', async () => {
    const calls: Array<{ url: string; method: string; headers: Headers }> = []
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = typeof input === 'string' ? input : input.toString()
      const method = init?.method ?? 'GET'
      const headers = new Headers(init?.headers)
      calls.push({ url, method, headers })

      if (url === 'https://connect.usetroupe.dev/v1/auth/poll' && method === 'POST') {
        return new Response(
          JSON.stringify({
            pollId: 'poll_abc',
            pollSecret: 'sec_xyz',
            startTicket: 'ticket_123',
            expiresAtMs: Date.now() + 60_000
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } }
        )
      }
      if (url === 'https://connect.usetroupe.dev/v1/auth/poll/poll_abc' && method === 'GET') {
        return new Response(
          JSON.stringify({
            status: 'failed',
            code: 'POLL_EXPIRED',
            error: 'Sign-in session expired or was cancelled.'
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } }
        )
      }
      return new Response('{}', { status: 404 })
    })

    const started = await startDesktopGithubSignInPoll('https://connect.usetroupe.dev')
    expect(started.pollId).toBe('poll_abc')
    expect(started.pollSecret).toBe('sec_xyz')
    const parsedStart = new URL(started.startUrl)
    expect(parsedStart.searchParams.get('poll_ticket')).toBe('ticket_123')
    expect(parsedStart.searchParams.get('browser_poll')).toBeNull()

    await expect(
      pollDesktopGithubSignIn(
        'https://connect.usetroupe.dev',
        started.pollId,
        started.pollSecret,
        5_000,
        5
      )
    ).rejects.toThrow(/expired or was cancelled/i)

    const pollCall = calls.find((c) => c.url.endsWith('/v1/auth/poll/poll_abc'))
    expect(pollCall?.headers.get('X-Troupe-Poll-Secret')).toBe('sec_xyz')
    expect(calls.filter((c) => c.url.endsWith('/v1/auth/poll/poll_abc'))).toHaveLength(1)
  })

  it('pollDesktopGithubSignIn aborts a stalled poll request at the deadline with OAUTH_TIMEOUT', async () => {
    const signals: AbortSignal[] = []
    vi.spyOn(globalThis, 'fetch').mockImplementation((_input, init) => {
      const signal = init?.signal
      if (signal) signals.push(signal)
      return new Promise<Response>((_resolve, reject) => {
        signal?.addEventListener('abort', () => reject(signal.reason), { once: true })
      })
    })

    await expect(
      pollDesktopGithubSignIn('https://connect.usetroupe.dev', 'poll_abc', 'sec_xyz', 80, 5)
    ).rejects.toMatchObject({ name: 'ConnectApiError', code: 'OAUTH_TIMEOUT' })
    expect(signals).toHaveLength(1)
    expect(signals[0]?.aborted).toBe(true)
  })

  it('signOut() invalidates an in-flight refresh() via authGeneration and clears composerTargetHostId', async () => {
    let resolveFleet: ((res: Response) => void) | null = null
    vi.spyOn(globalThis, 'fetch').mockImplementation((input) => {
      const url = typeof input === 'string' ? input : input.toString()
      if (url.endsWith('/v1/fleet')) {
        return new Promise<Response>((resolve) => {
          resolveFleet = resolve
        })
      }
      if (url.endsWith('/v1/github/repos')) {
        return Promise.resolve(new Response(JSON.stringify({ repos: [] }), { status: 200 }))
      }
      return Promise.resolve(new Response(JSON.stringify({}), { status: 200 }))
    })

    const initialSession = {
      connectUrl: 'https://connect.usetroupe.dev',
      sessionToken: 'tcs_live',
      issuerPublicSpki: 'spki_1',
      user: { githubUserId: 1, githubLogin: 'alice', avatarUrl: null }
    }
    savePersistedConnectSession(initialSession)
    useTroupeConnectStore.setState({
      initialized: true,
      session: initialSession,
      composerTargetHostId: 'host-remote-1',
      composerTargetRepo: {
        fullName: 'alice/repo',
        owner: 'alice',
        name: 'repo',
        defaultBranch: 'main',
        private: true
      }
    })

    const refreshPromise = useTroupeConnectStore.getState().refresh()
    await vi.waitFor(() => expect(resolveFleet).not.toBeNull())

    await useTroupeConnectStore.getState().signOut()
    expect(useTroupeConnectStore.getState().session).toBeNull()
    expect(useTroupeConnectStore.getState().composerTargetHostId).toBeNull()
    expect(useTroupeConnectStore.getState().composerTargetRepo).toBeNull()

    // Now resolve the stale in-flight /v1/fleet response; it must be discarded.
    resolveFleet!(
      new Response(
        JSON.stringify({
          user: initialSession.user,
          entitlement: { plan: 'free', maxHosts: 3, activeHosts: 1 },
          issuerPublicSpki: 'spki_1',
          hosts: [
            {
              hostId: 'host-remote-1',
              displayName: 'Remote Box',
              publicSpki: 'spki_h',
              e2eeOnly: false,
              online: true,
              relayConnected: true,
              lastSeenAtMs: Date.now(),
              managedHostname: null,
              routes: [],
              repos: []
            }
          ],
          pendingRequests: []
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } }
      )
    )
    await refreshPromise

    expect(useTroupeConnectStore.getState().session).toBeNull()
    expect(useTroupeConnectStore.getState().fleetHosts).toEqual([])
    expect(useTroupeConnectStore.getState().composerTargetHostId).toBeNull()
  })

  it('saveCrossHostLaunchIntent returns false when sessionStorage throws', () => {
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('QuotaExceededError')
    })

    const ok = saveCrossHostLaunchIntent({
      targetHostId: 'host-2',
      repoFullName: null,
      baseBranch: null,
      createWorktree: false,
      promptText: 'hello world',
      configId: null,
      createdAtMs: Date.now()
    })
    expect(ok).toBe(false)
  })
})
