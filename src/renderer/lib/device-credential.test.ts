import { webcrypto } from 'node:crypto'
import { describe, expect, it, vi } from 'vitest'
import { deviceTranscript, generateDeviceKey, signDeviceChallenge } from './device-credential'

vi.stubGlobal('crypto', webcrypto)
const challenge = {
  version: 2,
  hostId: 'host',
  publicSpki: 'host-key',
  nonce: 'nonce',
  carrier: 'ws',
  expiresAt: 30000
}

describe('device signatures', () => {
  it('matches the literal Rust transcript vector', async () => {
    const key =
      'MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEaxfR8uEsQkf4vOblY6RA8ncDfYEt6zOg9KE5RdiYwpZP40Li_hp_m47n60p8D54WK84zV2sxXs7LtkBoN79R9Q'
    expect(await deviceTranscript(challenge, 'credential', key)).toBe(
      'troupe-auth-v2\nhost\nws\nnonce\n4mW29WRgGh_o3EJ4XNGKhovYAT61iZVg55JIdnpoPms\njtGgpsXmNltbDDu3r4f2zAk81T_u2KUHNAlgL27EoSo'
    )
  })

  it('generates a nonextractable private key and verifiable P1363 signature', async () => {
    const record = await generateDeviceKey()
    expect(record.privateKey.extractable).toBe(false)
    const encoded = await signDeviceChallenge(record, challenge, 'credential')
    const signature = Uint8Array.from(
      atob(encoded.replaceAll('-', '+').replaceAll('_', '/')),
      (c) => c.charCodeAt(0)
    )
    expect(signature.length).toBe(64)
    const publicKey = await crypto.subtle.importKey(
      'spki',
      Uint8Array.from(atob(record.publicSpki.replaceAll('-', '+').replaceAll('_', '/')), (c) =>
        c.charCodeAt(0)
      ),
      { name: 'ECDSA', namedCurve: 'P-256' },
      false,
      ['verify']
    )
    expect(
      await crypto.subtle.verify(
        { name: 'ECDSA', hash: 'SHA-256' },
        publicKey,
        signature,
        new TextEncoder().encode(await deviceTranscript(challenge, 'credential', record.publicSpki))
      )
    ).toBe(true)
  })
})
