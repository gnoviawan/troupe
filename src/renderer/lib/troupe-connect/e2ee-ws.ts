/**
 * WebCrypto end-to-end encrypted WebSocket wrapper for `RouteKind === 'relay'`
 * (`#2386`).
 *
 * Matches `src-tauri/src/remote/e2ee.rs` byte-for-byte:
 * 1. Verifies the host's P-256 ECDSA signature on `e2ee_hello` against the
 *    pinned `HostIdentity.publicSpki`.
 * 2. Performs ephemeral P-256 ECDH and derives directional AES-256-GCM keys via
 *    HKDF-SHA256 (`salt = channelId`, `info = troupe-e2ee-{c2h,h2c}-v1`).
 * 3. Encrypts every outbound frame and authenticates/decrypts every inbound
 *    frame with monotonic 64-bit sequence nonces so the blind relay sees only
 *    opaque ciphertext.
 */

import { readStoredConnectSession } from './session-cache'

const DIR_CLIENT_TO_HOST = 1
const DIR_HOST_TO_CLIENT = 2

export interface E2eeHelloFrame {
  type: 'e2ee_hello'
  version: number
  hostId: string
  channelId: string
  hostPublicSpki: string
  ephemeralSpki: string
  signature: string
}

export interface E2eeClientFrame {
  type: 'e2ee_client'
  ephemeralSpki: string
}

export interface E2eeEncryptedFrame {
  type: 'e2ee_msg'
  seq: number
  ct: string
}

export function toBase64Url(bytes: Uint8Array): string {
  let binary = ''
  for (let i = 0; i < bytes.length; i++) binary += String.fromCharCode(bytes[i]!)
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/g, '')
}

export function fromBase64Url(input: string): Uint8Array<ArrayBuffer> {
  const padded = input.replace(/-/g, '+').replace(/_/g, '/') + '==='.slice((input.length + 3) % 4)
  const binary = atob(padded)
  const out = new Uint8Array(new ArrayBuffer(binary.length))
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i)
  return out
}

function makeNonce(direction: number, seq: number): Uint8Array<ArrayBuffer> {
  const nonce = new Uint8Array(new ArrayBuffer(12))
  nonce[0] = direction
  const view = new DataView(nonce.buffer)
  const hi = Math.floor(seq / 0x1_0000_0000)
  const lo = seq >>> 0
  view.setUint32(4, hi, false)
  view.setUint32(8, lo, false)
  return nonce
}

export function e2eeHelloTranscript(
  hostId: string,
  channelId: string,
  ephemeralSpki: string
): string {
  return `troupe-e2ee-v1\n${hostId}\n${channelId}\n${ephemeralSpki}`
}

export class E2eeWebCryptoSession {
  private sendSeq = 0
  private recvSeq = 0

  constructor(
    private readonly sendKey: CryptoKey,
    private readonly recvKey: CryptoKey
  ) {}

  async sealText(plaintext: string): Promise<string> {
    const seq = this.sendSeq++
    const nonce = makeNonce(DIR_CLIENT_TO_HOST, seq)
    const ct = await crypto.subtle.encrypt(
      { name: 'AES-GCM', iv: nonce },
      this.sendKey,
      new TextEncoder().encode(plaintext)
    )
    const frame: E2eeEncryptedFrame = {
      type: 'e2ee_msg',
      seq,
      ct: toBase64Url(new Uint8Array(ct))
    }
    return JSON.stringify(frame)
  }

  async openText(frameJson: string): Promise<string> {
    const frame = JSON.parse(frameJson) as E2eeEncryptedFrame
    if (
      frame.type !== 'e2ee_msg' ||
      typeof frame.seq !== 'number' ||
      typeof frame.ct !== 'string'
    ) {
      throw new Error('Invalid E2EE relay frame')
    }
    if (frame.seq !== this.recvSeq) {
      throw new Error(
        `Out-of-order or replayed E2EE frame (expected ${this.recvSeq}, got ${frame.seq})`
      )
    }
    const nonce = makeNonce(DIR_HOST_TO_CLIENT, frame.seq)
    const pt = await crypto.subtle.decrypt(
      { name: 'AES-GCM', iv: nonce },
      this.recvKey,
      fromBase64Url(frame.ct)
    )
    this.recvSeq += 1
    return new TextDecoder().decode(pt)
  }
}

export async function acceptE2eeHello(
  hello: E2eeHelloFrame,
  pinnedHostPublicSpki: string
): Promise<{ session: E2eeWebCryptoSession; reply: E2eeClientFrame }> {
  if (hello.type !== 'e2ee_hello' || hello.version !== 1) {
    throw new Error('Unsupported E2EE hello frame')
  }
  if (hello.hostPublicSpki !== pinnedHostPublicSpki) {
    throw new Error('Relay host public key mismatch')
  }
  const sigBytes = fromBase64Url(hello.signature)
  if (sigBytes.length !== 64) {
    throw new Error('Invalid E2EE hello signature length')
  }
  const hostVerifyKey = await crypto.subtle.importKey(
    'spki',
    fromBase64Url(pinnedHostPublicSpki),
    { name: 'ECDSA', namedCurve: 'P-256' },
    false,
    ['verify']
  )
  const transcript = e2eeHelloTranscript(hello.hostId, hello.channelId, hello.ephemeralSpki)
  const verified = await crypto.subtle.verify(
    { name: 'ECDSA', hash: 'SHA-256' },
    hostVerifyKey,
    sigBytes,
    new TextEncoder().encode(transcript)
  )
  if (!verified) {
    throw new Error('Relay host E2EE signature verification failed')
  }

  const hostEphKey = await crypto.subtle.importKey(
    'spki',
    fromBase64Url(hello.ephemeralSpki),
    { name: 'ECDH', namedCurve: 'P-256' },
    false,
    []
  )
  const clientPair = await crypto.subtle.generateKey({ name: 'ECDH', namedCurve: 'P-256' }, true, [
    'deriveBits'
  ])
  const clientSpki = toBase64Url(
    new Uint8Array(await crypto.subtle.exportKey('spki', clientPair.publicKey))
  )
  const sharedBits = await crypto.subtle.deriveBits(
    { name: 'ECDH', public: hostEphKey },
    clientPair.privateKey,
    256
  )
  const hkdfKey = await crypto.subtle.importKey('raw', sharedBits, 'HKDF', false, ['deriveKey'])
  const salt = new TextEncoder().encode(hello.channelId)
  const c2hKey = await crypto.subtle.deriveKey(
    { name: 'HKDF', hash: 'SHA-256', salt, info: new TextEncoder().encode('troupe-e2ee-c2h-v1') },
    hkdfKey,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt']
  )
  const h2cKey = await crypto.subtle.deriveKey(
    { name: 'HKDF', hash: 'SHA-256', salt, info: new TextEncoder().encode('troupe-e2ee-h2c-v1') },
    hkdfKey,
    { name: 'AES-GCM', length: 256 },
    false,
    ['decrypt']
  )

  return {
    session: new E2eeWebCryptoSession(c2hKey, h2cKey),
    reply: { type: 'e2ee_client', ephemeralSpki: clientSpki }
  }
}

/**
 * Wrap a raw relay WebSocket in a `WebSocket`-compatible facade that completes
 * the E2EE handshake before firing `onopen` and transparently seals/opens every
 * subsequent frame in FIFO order.
 */
/** Subprotocol the Connect edge selects on a relay channel (`infra/connect/src/relay-client-auth.ts`). */
export const RELAY_SUBPROTOCOL = 'troupe-relay.v1'
/** Carries the Connect session to the edge only; the edge never echoes it. */
export const RELAY_BEARER_SUBPROTOCOL_PREFIX = 'troupe-connect-bearer.'

function connectIssuerOrigin(raw: string): string | null {
  try {
    const url = new URL(raw)
    if (url.username || url.password) return null
    const protocol =
      url.protocol === 'wss:' ? 'https:' : url.protocol === 'ws:' ? 'http:' : url.protocol
    const loopback =
      url.hostname === '127.0.0.1' || url.hostname === 'localhost' || url.hostname === '[::1]'
    if (protocol !== 'https:' && !(protocol === 'http:' && loopback)) return null
    return `${protocol}//${url.host}`
  } catch {
    return null
  }
}

/**
 * Subprotocols that show the Connect edge this relay channel belongs to the
 * signed-in owner, so it is admitted from the session budget an anonymous
 * pairing flood cannot exhaust. Only when the stored session was minted by the
 * relay's own issuer: a relay on another origin never receives the bearer.
 */
export function relaySessionSubprotocols(socketUrl: string): string[] | undefined {
  const stored = readStoredConnectSession()
  if (!stored?.sessionToken || !/^[A-Za-z0-9_.~-]+$/.test(stored.sessionToken)) return undefined
  const destination = connectIssuerOrigin(socketUrl)
  if (typeof stored.connectUrl !== 'string') return undefined
  if (!destination || connectIssuerOrigin(stored.connectUrl) !== destination) return undefined
  return [RELAY_SUBPROTOCOL, `${RELAY_BEARER_SUBPROTOCOL_PREFIX}${stored.sessionToken}`]
}

export function createE2eeRelayWebSocket(
  socketUrl: string,
  pinnedHostPublicSpki: string,
  WebSocketImpl: typeof WebSocket = WebSocket
): WebSocket {
  const protocols = relaySessionSubprotocols(socketUrl)
  const raw = protocols ? new WebSocketImpl(socketUrl, protocols) : new WebSocketImpl(socketUrl)
  let state: number = WebSocket.CONNECTING
  let closed = false
  let session: E2eeWebCryptoSession | null = null
  let handshakeDone = false
  let sendChain: Promise<void> = Promise.resolve()
  let recvChain: Promise<void> = Promise.resolve()
  const preHandshakeQueue: string[] = []

  const listeners = {
    open: new Set<EventListener>(),
    message: new Set<EventListener>(),
    error: new Set<EventListener>(),
    close: new Set<EventListener>()
  }

  let onopenHandler: ((this: WebSocket, ev: Event) => unknown) | null = null
  let onmessageHandler: ((this: WebSocket, ev: MessageEvent) => unknown) | null = null
  let onerrorHandler: ((this: WebSocket, ev: Event) => unknown) | null = null
  let oncloseHandler: ((this: WebSocket, ev: CloseEvent) => unknown) | null = null

  const emitErrorAndClose = (): void => {
    closed = true
    if (state === WebSocket.CLOSED) return
    state = WebSocket.CLOSED
    const errEv = new Event('error')
    onerrorHandler?.call(facade, errEv)
    for (const fn of listeners.error) fn(errEv)
    try {
      raw.close()
    } catch {
      // ignore
    }
  }

  const enqueueEncryptedSend = (plaintext: string): void => {
    sendChain = sendChain
      .then(async () => {
        if (closed || !session || state !== WebSocket.OPEN || raw.readyState !== WebSocket.OPEN) {
          return
        }
        const sealed = await session.sealText(plaintext)
        if (closed || state !== WebSocket.OPEN || raw.readyState !== WebSocket.OPEN) return
        raw.send(sealed)
      })
      .catch(() => {
        emitErrorAndClose()
      })
  }

  raw.onerror = (ev) => {
    onerrorHandler?.call(facade, ev)
    for (const fn of listeners.error) fn(ev)
  }

  raw.onclose = (ev) => {
    closed = true
    state = WebSocket.CLOSED
    oncloseHandler?.call(facade, ev)
    for (const fn of listeners.close) fn(ev)
  }

  raw.onmessage = (ev) => {
    const text =
      typeof ev.data === 'string' ? ev.data : new TextDecoder().decode(ev.data as ArrayBuffer)
    if (!handshakeDone) {
      handshakeDone = true
      recvChain = recvChain
        .then(async () => {
          if (closed || state !== WebSocket.CONNECTING) return
          const hello = JSON.parse(text) as E2eeHelloFrame
          const accepted = await acceptE2eeHello(hello, pinnedHostPublicSpki)
          if (closed || state !== WebSocket.CONNECTING || raw.readyState !== WebSocket.OPEN) return
          session = accepted.session
          raw.send(JSON.stringify(accepted.reply))
          state = WebSocket.OPEN
          const openEv = new Event('open')
          onopenHandler?.call(facade, openEv)
          for (const fn of listeners.open) fn(openEv)
          if (closed || state !== WebSocket.OPEN) return
          for (const queued of preHandshakeQueue.splice(0)) {
            enqueueEncryptedSend(queued)
          }
        })
        .catch(() => {
          emitErrorAndClose()
        })
      return
    }

    recvChain = recvChain
      .then(async () => {
        if (closed || !session || state !== WebSocket.OPEN) return
        const plaintext = await session.openText(text)
        if (closed || state !== WebSocket.OPEN) return
        const data = plaintext.startsWith('__bin__:')
          ? fromBase64Url(plaintext.slice('__bin__:'.length)).buffer
          : plaintext
        const msgEv = new MessageEvent('message', { data })
        onmessageHandler?.call(facade, msgEv)
        for (const fn of listeners.message) fn(msgEv)
      })
      .catch(() => {
        emitErrorAndClose()
      })
  }

  const facade = {
    CONNECTING: WebSocket.CONNECTING,
    OPEN: WebSocket.OPEN,
    CLOSING: WebSocket.CLOSING,
    CLOSED: WebSocket.CLOSED,
    url: socketUrl,
    protocol: '',
    extensions: '',
    bufferedAmount: 0,
    binaryType: 'arraybuffer' as BinaryType,
    get readyState() {
      return state
    },
    get onopen() {
      return onopenHandler
    },
    set onopen(fn) {
      onopenHandler = fn
    },
    get onmessage() {
      return onmessageHandler
    },
    set onmessage(fn) {
      onmessageHandler = fn
    },
    get onerror() {
      return onerrorHandler
    },
    set onerror(fn) {
      onerrorHandler = fn
    },
    get onclose() {
      return oncloseHandler
    },
    set onclose(fn) {
      oncloseHandler = fn
    },
    send(data: string | ArrayBufferLike | Blob | ArrayBufferView) {
      const text =
        typeof data === 'string'
          ? data
          : data instanceof ArrayBuffer
            ? `__bin__:${toBase64Url(new Uint8Array(data))}`
            : ArrayBuffer.isView(data)
              ? `__bin__:${toBase64Url(new Uint8Array(data.buffer, data.byteOffset, data.byteLength))}`
              : String(data)
      if (!session || state === WebSocket.CONNECTING) {
        preHandshakeQueue.push(text)
        return
      }
      enqueueEncryptedSend(text)
    },
    close(code?: number, reason?: string) {
      closed = true
      if (state !== WebSocket.CLOSED) {
        state = WebSocket.CLOSING
      }
      raw.close(code, reason)
      if (raw.readyState === WebSocket.CLOSED) {
        state = WebSocket.CLOSED
      }
    },
    addEventListener(type: string, listener: EventListenerOrEventListenerObject) {
      const fn = typeof listener === 'function' ? listener : listener.handleEvent.bind(listener)
      if (type in listeners) {
        listeners[type as keyof typeof listeners].add(fn)
      }
    },
    removeEventListener(type: string, listener: EventListenerOrEventListenerObject) {
      const fn = typeof listener === 'function' ? listener : listener.handleEvent.bind(listener)
      if (type in listeners) {
        listeners[type as keyof typeof listeners].delete(fn)
      }
    },
    dispatchEvent() {
      return true
    }
  } as unknown as WebSocket

  return facade
}
