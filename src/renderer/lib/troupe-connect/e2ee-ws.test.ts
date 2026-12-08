import { describe, expect, it } from 'vitest'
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
})
