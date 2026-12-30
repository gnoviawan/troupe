export interface DeviceChallenge {
  version: number
  hostId: string
  publicSpki: string
  carrier: string
  nonce: string
  expiresAt: number
}

export interface DeviceCredential {
  privateKey: CryptoKey
  publicSpki: string
  hostPublicSpki?: string
  credential?: string
  /** Server-assigned registry id for this key on this host. */
  deviceId?: string
  /** True once all channels migrated to this device credential and cleared the legacy shared token. */
  migrated?: boolean
  /** True once the host confirmed (`done`) the one-shot eager legacy device-store migration for this host. */
  legacyStoreMigrated?: boolean
  /**
   * True only after a host-defined PERMANENT refusal (`STORE_NO_LEGACY_DEVICE`,
   * `STORE_LEGACY_ALREADY_CLAIMED`). Transient refusals such as `forbidden`
   * (device not currently full-control) are never persisted, so migration is
   * retried after the device's access or policy changes.
   */
  legacyStoreMigrationRefused?: boolean
}

export type DeviceSecurityState = 'ready' | 'secureContextRequired'

export function deviceSecurityState(): DeviceSecurityState {
  return globalThis.crypto?.subtle ? 'ready' : 'secureContextRequired'
}

function base64url(bytes: ArrayBuffer): string {
  return btoa(String.fromCharCode(...new Uint8Array(bytes)))
    .replaceAll('+', '-')
    .replaceAll('/', '_')
    .replaceAll('=', '')
}

export async function deviceDigest(value: string): Promise<string> {
  return base64url(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(value)))
}

export async function deviceTranscript(
  challenge: DeviceChallenge,
  secret: string,
  publicSpki: string
): Promise<string> {
  return [
    challenge.carrier === 'http' ? 'troupe-http-auth-v1' : 'troupe-auth-v2',
    challenge.hostId,
    challenge.carrier,
    challenge.nonce,
    await deviceDigest(secret),
    await deviceDigest(publicSpki)
  ].join('\n')
}

export async function generateDeviceKey(): Promise<DeviceCredential> {
  const pair = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, [
    'sign',
    'verify'
  ])
  return {
    privateKey: pair.privateKey,
    publicSpki: base64url(await crypto.subtle.exportKey('spki', pair.publicKey))
  }
}

export async function signDeviceChallenge(
  record: DeviceCredential,
  challenge: DeviceChallenge,
  secret: string
): Promise<string> {
  if (record.hostPublicSpki && record.hostPublicSpki !== challenge.publicSpki) {
    throw new Error('HostKeyChanged')
  }
  const signature = await crypto.subtle.sign(
    { name: 'ECDSA', hash: 'SHA-256' },
    record.privateKey,
    new TextEncoder().encode(await deviceTranscript(challenge, secret, record.publicSpki))
  )
  if (signature.byteLength !== 64) throw new Error('Invalid device signature length')
  return base64url(signature)
}

/** A pairing link's fragment: `#pair=<code>&host=<id>&key=<fingerprint>`. */
export interface PairingFragment {
  code: string
  hostId: string
  fingerprint: string
  /**
   * Relay links (#2840 H3) only: the host's full public key and the Troupe
   * Connect origin that relays to it. The fingerprint still has to match.
   */
  spki?: string
  relay?: string
}

/** The hosted app path a relay pairing link opens (`remote/connect_pairing.rs`). */
export const RELAY_PAIRING_PATH = '/pair'

export function consumePairingFragment(): PairingFragment | null {
  const fragment = new URLSearchParams(location.hash.slice(1))
  if (!fragment.has('pair')) return null
  // A Troupe Connect relay pairing link opens `{app}/pair#…` (#2844 review): a
  // path no route claims. Land on the app root once the fragment is read.
  const path = location.pathname === RELAY_PAIRING_PATH ? '/' : location.pathname
  history.replaceState(null, '', path + location.search)
  const code = fragment.get('pair')
  const hostId = fragment.get('host')
  const fingerprint = fragment.get('key')
  if (!code || !hostId || !fingerprint) throw new Error('Invalid pairing fragment')
  const spki = fragment.get('spki')
  const relay = fragment.get('relay')
  return { code, hostId, fingerprint, ...(spki && relay ? { spki, relay } : {}) }
}

/** SHA-256 of the host SPKI DER, first 16 bytes, base64url: the link's `key`. */
export async function hostFingerprint(spki: string): Promise<string> {
  const der = Uint8Array.from(atob(spki.replaceAll('-', '+').replaceAll('_', '/')), (c) =>
    c.charCodeAt(0)
  )
  const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', der)).slice(0, 16)
  return btoa(String.fromCharCode(...digest))
    .replaceAll('+', '-')
    .replaceAll('/', '_')
    .replaceAll('=', '')
}
