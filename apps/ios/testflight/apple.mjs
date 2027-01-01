import { createPrivateKey, sign } from 'node:crypto'

const API = 'https://api.appstoreconnect.apple.com'
// Apple refuses tokens that live longer than 20 minutes.
const TOKEN_SECONDS = 15 * 60
const GET_ATTEMPTS = 4

/** An answer from Apple that is not a success. The message is safe for a public log. */
export class AppleError extends Error {
  constructor(status, errors = []) {
    super(
      `Apple answered ${status}: ${
        errors.map((e) => `${e.code}: ${withoutEmails(e.detail ?? e.title ?? '')}`).join('; ') ||
        'no details'
      }`
    )
    this.status = status
    this.codes = errors.map((e) => e.code ?? '')
  }
}

export function withoutEmails(text) {
  return text.replace(/[^\s'"<>()]+@[^\s'"<>()]+/g, '(email)')
}

/** Reads the text of a .p8 file. Throws when it is not a P-256 private key. */
export function readKey(p8) {
  const key = createPrivateKey(p8)
  if (key.asymmetricKeyDetails?.namedCurve !== 'prime256v1') throw new Error('not a P-256 key')
  return key
}

/** A team key signs with its issuer. Without an `issuerId` this is the token of an individual key. */
export function createToken({ keyId, issuerId, key }, nowSeconds) {
  const part = (value) => Buffer.from(JSON.stringify(value)).toString('base64url')
  const head = part({ alg: 'ES256', kid: keyId, typ: 'JWT' })
  const body = part({
    ...(issuerId === undefined ? { sub: 'user' } : { iss: issuerId }),
    iat: nowSeconds,
    exp: nowSeconds + TOKEN_SECONDS,
    aud: 'appstoreconnect-v1'
  })
  const signature = sign('sha256', Buffer.from(`${head}.${body}`), {
    key,
    dsaEncoding: 'ieee-p1363'
  })
  return `${head}.${body}.${signature.toString('base64url')}`
}

export function createClient({ keyId, issuerId, p8 }, { fetch, now, sleep }) {
  const key = readKey(p8)
  let token = { value: '', renewAt: 0 }

  function bearer() {
    const seconds = Math.floor(now() / 1000)
    if (seconds >= token.renewAt) {
      token = {
        value: createToken({ keyId, issuerId, key }, seconds),
        renewAt: seconds + TOKEN_SECONDS / 2
      }
    }
    return `Bearer ${token.value}`
  }

  async function send(method, url, body) {
    const response = await fetch(url, {
      method,
      headers: {
        Authorization: bearer(),
        ...(body && { 'Content-Type': 'application/json' })
      },
      ...(body && { body: JSON.stringify(body) })
    })
    const text = await response.text()
    const json = parseJson(text)
    if (!response.ok) throw new AppleError(response.status, json?.errors)
    return json
  }

  async function get(path, query = {}) {
    const url = new URL(path, API)
    for (const [name, value] of Object.entries(query)) url.searchParams.set(name, String(value))
    for (let attempt = 1; ; attempt++) {
      try {
        return await send('GET', url)
      } catch (error) {
        const temporary =
          !(error instanceof AppleError) || error.status === 429 || error.status >= 500
        if (!temporary || attempt === GET_ATTEMPTS) throw error
        await sleep(attempt * 5_000)
      }
    }
  }

  return {
    get,
    post: (path, body) => send('POST', new URL(path, API), body),
    patch: (path, body) => send('PATCH', new URL(path, API), body)
  }
}

function parseJson(text) {
  try {
    return JSON.parse(text)
  } catch {
    return undefined
  }
}
