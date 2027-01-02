/**
 * Another device that pairs with the test server, the way a browser does: its own P-256 key, the
 * signed `authenticate` (version 2) with a pairing code, and later with the credential it got.
 *
 * The handshake is the one of `tests/e2e/remote-access.spec.ts` (`signDeviceChallenge`); the server
 * checks it in `src-tauri/src/web/auth/challenge.rs`.
 */
import { WS_PROTOCOL_VERSION } from '../../../src/shared/types/generated/protocol'

type Frame = {
  id?: string
  type?: string
  ok?: boolean
  payload?: Record<string, unknown>
  events?: Frame[]
  err?: { code?: string; message?: string }
}

type AuthReply = {
  credential?: string
  approvalCode?: string
  device?: { id: string; access: string; approval: string }
}

/** What the server says about this device, or `refused` with the reason it gives. */
export type Standing = { approval: string; access: string; refused?: string }

const encode = (text: string) => new TextEncoder().encode(text)
const b64url = (bytes: ArrayBuffer) => Buffer.from(bytes).toString('base64url')
const digest = async (text: string) => b64url(await crypto.subtle.digest('SHA-256', encode(text)))

export class SecondDevice {
  private id: string | undefined
  private credential = ''

  private constructor(
    private readonly wsUrl: string,
    private readonly name: string,
    private readonly privateKey: CryptoKey,
    private readonly publicSpki: string
  ) {}

  /** Redeems [pairingCode]. The six digits are what this device would show on its screen. */
  static async pair(
    wsUrl: string,
    name: string,
    pairingCode: string
  ): Promise<{ device: SecondDevice; approvalCode: string }> {
    const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, [
      'sign',
      'verify'
    ])
    const spki = b64url(await crypto.subtle.exportKey('spki', keys.publicKey))
    const device = new SecondDevice(wsUrl, name, keys.privateKey, spki)
    const reply = await device.authenticate({ pairingCode })
    device.id = reply.device?.id
    device.credential = reply.credential ?? ''
    if (!device.id || !device.credential || !reply.approvalCode) {
      throw new Error(`${name} was not asked to wait (approval ${reply.device?.approval})`)
    }
    return { device, approvalCode: reply.approvalCode }
  }

  /** Connects again as this device and says how far it gets. */
  async standing(): Promise<Standing> {
    try {
      const { device } = await this.authenticate({ credential: this.credential })
      return { approval: device?.approval ?? '', access: device?.access ?? '' }
    } catch (error) {
      return { approval: '', access: '', refused: String(error) }
    }
  }

  private async authenticate(
    secret: { pairingCode: string } | { credential: string }
  ): Promise<AuthReply> {
    const socket = new WebSocket(this.wsUrl)
    try {
      return await new Promise<AuthReply>((done, fail) => {
        const timer = setTimeout(() => fail(new Error('no answer within 15 s')), 15_000)
        const settle = (end: () => void) => {
          clearTimeout(timer)
          end()
        }
        socket.addEventListener('error', () => settle(() => fail(new Error('ws failed'))))
        socket.addEventListener('close', (event) =>
          settle(() => fail(new Error(`closed ${event.code} ${event.reason}`)))
        )
        const onFrame = (frame: Frame) => {
          if (frame.type === 'events') frame.events?.forEach(onFrame)
          else if (frame.type === 'authChallenge') {
            this.answer(frame.payload ?? {}, secret).then(
              (request) => socket.send(JSON.stringify(request)),
              (error) => settle(() => fail(error))
            )
          } else if (frame.id === 'auth' && frame.ok) {
            settle(() => done((frame.payload ?? {}) as AuthReply))
          } else if (frame.id === 'auth' && frame.ok === false) {
            settle(() => fail(new Error(`${frame.err?.code} ${frame.err?.message}`)))
          }
        }
        socket.addEventListener('message', (event) =>
          onFrame(JSON.parse(String(event.data)) as Frame)
        )
      })
    } finally {
      socket.close()
    }
  }

  private async answer(
    challenge: Record<string, unknown>,
    secret: { pairingCode: string } | { credential: string }
  ): Promise<Frame> {
    const transcript = [
      'troupe-auth-v2',
      challenge.hostId,
      challenge.carrier,
      challenge.nonce,
      await digest(Object.values(secret)[0]),
      await digest(this.publicSpki)
    ].join('\n')
    const signature = await crypto.subtle.sign(
      { name: 'ECDSA', hash: 'SHA-256' },
      this.privateKey,
      encode(transcript)
    )
    return {
      id: 'auth',
      type: 'authenticate',
      payload: {
        version: 2,
        protocolVersion: WS_PROTOCOL_VERSION,
        clientInstanceId: `second-device-${this.publicSpki.slice(-8)}`,
        publicSpki: this.publicSpki,
        signature: b64url(signature),
        name: this.name,
        platform: 'web',
        ...(this.id ? { deviceId: this.id } : {}),
        ...secret
      }
    }
  }
}
