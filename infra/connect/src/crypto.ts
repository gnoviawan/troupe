const P256_ALG: EcKeyGenParams = { name: 'ECDSA', namedCurve: 'P-256' }
const P256_SIGN: EcdsaParams = { name: 'ECDSA', hash: 'SHA-256' }
const SPKI_P256_PREFIX = new Uint8Array([
  0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
  0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00
])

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

export function encodeJsonB64Url(value: unknown): string {
  return toBase64Url(new TextEncoder().encode(JSON.stringify(value)))
}

export function decodeJsonB64Url<T>(encoded: string): T {
  const text = new TextDecoder().decode(fromBase64Url(encoded))
  return JSON.parse(text) as T
}

export function randomToken(byteLen = 32): string {
  const bytes = new Uint8Array(byteLen)
  crypto.getRandomValues(bytes)
  return toBase64Url(bytes)
}

export function randomSixDigitCode(): string {
  const buf = new Uint32Array(1)
  crypto.getRandomValues(buf)
  return String(buf[0]! % 1_000_000).padStart(6, '0')
}

export async function sha256B64Url(input: string): Promise<string> {
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(input))
  return toBase64Url(new Uint8Array(digest))
}

export function isValidP256Spki(publicSpki: string): boolean {
  try {
    const der = fromBase64Url(publicSpki)
    if (der.length !== 91) return false
    for (let i = 0; i < SPKI_P256_PREFIX.length; i++) {
      if (der[i] !== SPKI_P256_PREFIX[i]) return false
    }
    return der[26] === 0x04
  } catch {
    return false
  }
}

export interface SerializedP256KeyPair {
  privatePkcs8: string
  publicSpki: string
}

export async function generateP256KeyPair(): Promise<SerializedP256KeyPair> {
  const pair = await crypto.subtle.generateKey(P256_ALG, true, ['sign', 'verify'])
  const pkcs8 = await crypto.subtle.exportKey('pkcs8', pair.privateKey)
  const spki = await crypto.subtle.exportKey('spki', pair.publicKey)
  return {
    privatePkcs8: toBase64Url(new Uint8Array(pkcs8)),
    publicSpki: toBase64Url(new Uint8Array(spki))
  }
}

export async function importP256PrivateKey(privatePkcs8: string): Promise<CryptoKey> {
  return crypto.subtle.importKey('pkcs8', fromBase64Url(privatePkcs8), P256_ALG, false, ['sign'])
}

export async function importP256PublicKey(publicSpki: string): Promise<CryptoKey> {
  if (!isValidP256Spki(publicSpki)) {
    throw new Error('Invalid P-256 SPKI public key')
  }
  return crypto.subtle.importKey('spki', fromBase64Url(publicSpki), P256_ALG, false, ['verify'])
}

export async function signP256Transcript(
  privatePkcs8: string,
  transcript: string
): Promise<string> {
  const key = await importP256PrivateKey(privatePkcs8)
  const sig = await crypto.subtle.sign(P256_SIGN, key, new TextEncoder().encode(transcript))
  return toBase64Url(new Uint8Array(sig))
}

export async function verifyP256Transcript(
  publicSpki: string,
  transcript: string,
  signatureB64Url: string
): Promise<boolean> {
  try {
    if (!isValidP256Spki(publicSpki)) return false
    const sig = fromBase64Url(signatureB64Url)
    if (sig.length !== 64) return false
    const key = await importP256PublicKey(publicSpki)
    return await crypto.subtle.verify(P256_SIGN, key, sig, new TextEncoder().encode(transcript))
  } catch {
    return false
  }
}

export function hostAttestationTranscript(
  hostId: string,
  githubUserId: number,
  timestampMs: number
): string {
  return `troupe-connect-host-v1\n${hostId}\n${githubUserId}\n${timestampMs}`
}

export function hostRelayAuthTranscript(hostId: string, timestampMs: number): string {
  return `troupe-connect-relay-host-v1\n${hostId}\n${timestampMs}`
}

export interface DpopClaims {
  jti: string
  htm: string
  htu: string
  iat: number
  publicSpki: string
}

export async function createDpopHeader(privatePkcs8: string, claims: DpopClaims): Promise<string> {
  const encoded = encodeJsonB64Url(claims)
  const sig = await signP256Transcript(privatePkcs8, `troupe-connect-dpop-v1\n${encoded}`)
  return `${encoded}.${sig}`
}

export async function parseAndVerifyDpopHeader(
  headerValue: string,
  expectedMethod: string,
  expectedPath: string,
  nowMs: number,
  skewMs: number
): Promise<DpopClaims | null> {
  const parts = headerValue.split('.')
  if (parts.length !== 2) return null
  const [encoded, sig] = parts
  if (!encoded || !sig) return null
  let claims: DpopClaims
  try {
    claims = decodeJsonB64Url<DpopClaims>(encoded)
  } catch {
    return null
  }
  if (
    !claims ||
    typeof claims.jti !== 'string' ||
    claims.jti.length < 8 ||
    claims.htm !== expectedMethod.toUpperCase() ||
    claims.htu !== expectedPath ||
    typeof claims.iat !== 'number' ||
    Math.abs(nowMs - claims.iat) > skewMs ||
    typeof claims.publicSpki !== 'string'
  ) {
    return null
  }
  const ok = await verifyP256Transcript(
    claims.publicSpki,
    `troupe-connect-dpop-v1\n${encoded}`,
    sig
  )
  return ok ? claims : null
}

export interface EnrollmentGrantClaims {
  version: 1
  issuerUrl: string
  githubUserId: number
  githubLogin: string
  hostId: string
  devicePublicSpki: string
  issuedAtMs: number
  expiresAtMs: number
}

export async function signEnrollmentGrant(
  issuerPrivatePkcs8: string,
  claims: EnrollmentGrantClaims
): Promise<string> {
  const encoded = encodeJsonB64Url(claims)
  const sig = await signP256Transcript(issuerPrivatePkcs8, `troupe-connect-grant-v1\n${encoded}`)
  return `${encoded}.${sig}`
}

export async function verifyEnrollmentGrant(
  issuerPublicSpki: string,
  grantToken: string
): Promise<EnrollmentGrantClaims | null> {
  const parts = grantToken.split('.')
  if (parts.length !== 2) return null
  const [encoded, sig] = parts
  if (!encoded || !sig) return null
  const ok = await verifyP256Transcript(
    issuerPublicSpki,
    `troupe-connect-grant-v1\n${encoded}`,
    sig
  )
  if (!ok) return null
  try {
    return decodeJsonB64Url<EnrollmentGrantClaims>(encoded)
  } catch {
    return null
  }
}

export async function signHmacSha256Hex(secret: string, body: string): Promise<string> {
  const key = await crypto.subtle.importKey(
    'raw',
    new TextEncoder().encode(secret),
    { name: 'HMAC', hash: 'SHA-256' },
    false,
    ['sign']
  )
  const sig = new Uint8Array(await crypto.subtle.sign('HMAC', key, new TextEncoder().encode(body)))
  return Array.from(sig, (b) => b.toString(16).padStart(2, '0')).join('')
}

export async function verifyHmacSha256Hex(
  secret: string,
  body: string,
  expectedHex: string
): Promise<boolean> {
  const computed = await signHmacSha256Hex(secret, body)
  if (computed.length !== expectedHex.length) return false
  let diff = 0
  for (let i = 0; i < computed.length; i++) {
    diff |= computed.charCodeAt(i) ^ expectedHex.charCodeAt(i)
  }
  return diff === 0
}

const AT_REST_PREFIX = 'enc:v1:'

async function deriveAtRestAesKey(secretMaterial: string): Promise<CryptoKey> {
  const rawHash = await crypto.subtle.digest(
    'SHA-256',
    new TextEncoder().encode(`troupe-connect-at-rest-v1:${secretMaterial}`)
  )
  return crypto.subtle.importKey('raw', rawHash, { name: 'AES-GCM' }, false, ['encrypt', 'decrypt'])
}

export async function encryptSecretAtRest(
  plaintext: string | null | undefined,
  secretMaterial: string
): Promise<string | null> {
  if (!plaintext) return null
  if (plaintext.startsWith(AT_REST_PREFIX)) return plaintext
  const key = await deriveAtRestAesKey(secretMaterial)
  const iv = new Uint8Array(12)
  crypto.getRandomValues(iv)
  const ciphertext = await crypto.subtle.encrypt(
    { name: 'AES-GCM', iv },
    key,
    new TextEncoder().encode(plaintext)
  )
  return `${AT_REST_PREFIX}${toBase64Url(iv)}:${toBase64Url(new Uint8Array(ciphertext))}`
}

export async function decryptSecretAtRest(
  stored: string | null | undefined,
  secretMaterial: string
): Promise<string | null> {
  if (!stored) return null
  if (!stored.startsWith(AT_REST_PREFIX)) return stored
  const rest = stored.slice(AT_REST_PREFIX.length)
  const sep = rest.indexOf(':')
  if (sep === -1) throw new Error('Malformed encrypted secret')
  const iv = fromBase64Url(rest.slice(0, sep))
  const ciphertext = fromBase64Url(rest.slice(sep + 1))
  const key = await deriveAtRestAesKey(secretMaterial)
  const plainBuf = await crypto.subtle.decrypt({ name: 'AES-GCM', iv }, key, ciphertext)
  return new TextDecoder().decode(plainBuf)
}

export class KeyedMutex {
  private readonly tails = new Map<string, Promise<void>>()

  async run<T>(key: string, fn: () => Promise<T> | T): Promise<T> {
    const prev = this.tails.get(key) ?? Promise.resolve()
    let release!: () => void
    const current = new Promise<void>((resolve) => {
      release = resolve
    })
    const chain = prev.then(() => current)
    this.tails.set(key, chain)
    await prev
    try {
      return await fn()
    } finally {
      release()
      if (this.tails.get(key) === chain) {
        this.tails.delete(key)
      }
    }
  }
}

// ASN.1 DER header for PKCS#8 PrivateKeyInfo version=0 + rsaEncryption OID (1.2.840.113549.1.1.1) + NULL
const RSA_PKCS8_ALGO_HEADER = new Uint8Array([
  0x02, 0x01, 0x00, 0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01,
  0x05, 0x00
])

function encodeAsn1DerLength(len: number): number[] {
  if (len < 0x80) return [len]
  if (len <= 0xff) return [0x81, len]
  if (len <= 0xffff) return [0x82, (len >> 8) & 0xff, len & 0xff]
  return [0x83, (len >> 16) & 0xff, (len >> 8) & 0xff, len & 0xff]
}

function wrapPkcs1RsaInPkcs8(pkcs1Der: Uint8Array): Uint8Array<ArrayBuffer> {
  const octetLen = encodeAsn1DerLength(pkcs1Der.length)
  const seqContentLen = RSA_PKCS8_ALGO_HEADER.length + 1 + octetLen.length + pkcs1Der.length
  const seqLen = encodeAsn1DerLength(seqContentLen)
  const totalLen = 1 + seqLen.length + seqContentLen
  const out = new Uint8Array(new ArrayBuffer(totalLen))
  let offset = 0
  out[offset++] = 0x30
  for (const b of seqLen) out[offset++] = b
  out.set(RSA_PKCS8_ALGO_HEADER, offset)
  offset += RSA_PKCS8_ALGO_HEADER.length
  out[offset++] = 0x04
  for (const b of octetLen) out[offset++] = b
  out.set(pkcs1Der, offset)
  return out
}

function decodePemToPkcs8Der(privateKeyPem: string): Uint8Array<ArrayBuffer> {
  const normalized = privateKeyPem.replace(/\\n/g, '\n').trim()
  const isPkcs1 = normalized.includes('BEGIN RSA PRIVATE KEY')
  const isPkcs8 = normalized.includes('BEGIN PRIVATE KEY')
  if (!isPkcs1 && !isPkcs8) {
    throw new Error('Unsupported GitHub App RSA private key PEM format')
  }
  const b64 = normalized
    .replace(/-----BEGIN [^-]+-----/g, '')
    .replace(/-----END [^-]+-----/g, '')
    .replace(/\s+/g, '')
  const binary = atob(b64)
  const der = new Uint8Array(new ArrayBuffer(binary.length))
  for (let i = 0; i < binary.length; i++) der[i] = binary.charCodeAt(i)
  return isPkcs1 ? wrapPkcs1RsaInPkcs8(der) : der
}

export async function signGithubAppJwt(
  appId: string,
  privateKeyPem: string,
  nowMs = Date.now()
): Promise<string> {
  const pkcs8Der = decodePemToPkcs8Der(privateKeyPem)
  const key = await crypto.subtle.importKey(
    'pkcs8',
    pkcs8Der,
    { name: 'RSASSA-PKCS1-v1_5', hash: 'SHA-256' },
    false,
    ['sign']
  )
  const nowSec = Math.floor(nowMs / 1000)
  const header = encodeJsonB64Url({ alg: 'RS256', typ: 'JWT' })
  const payload = encodeJsonB64Url({
    iat: nowSec - 60,
    exp: nowSec + 9 * 60,
    iss: appId
  })
  const signingInput = `${header}.${payload}`
  const sig = await crypto.subtle.sign(
    'RSASSA-PKCS1-v1_5',
    key,
    new TextEncoder().encode(signingInput)
  )
  return `${signingInput}.${toBase64Url(new Uint8Array(sig))}`
}
