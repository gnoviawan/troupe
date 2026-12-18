import { webcrypto } from 'node:crypto'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  DeviceAuth,
  deviceClientIdentity,
  deviceRefusalKind,
  isPairingCodeRefusal,
  isRouteRaceRefusal,
  pollDeviceApproval
} from './device-auth'
import {
  clearDeviceCredential,
  loadDeviceCredential,
  saveDeviceCredential
} from './device-credential-store'
import { hasConnectSession, requestConnectEnrollmentGrant } from './troupe-connect/client'

vi.mock('./device-credential-store', () => ({
  loadDeviceCredential: vi.fn(),
  saveDeviceCredential: vi.fn(),
  clearDeviceCredential: vi.fn()
}))
vi.mock('./troupe-connect/client', () => ({
  hasConnectSession: vi.fn(() => false),
  requestConnectEnrollmentGrant: vi.fn(async () => null)
}))
const challenge = {
  version: 2,
  hostId: 'host-a',
  publicSpki: 'aG9zdA',
  carrier: 'ws',
  nonce: 'nonce',
  expiresAt: 30000
}
beforeEach(() => {
  vi.stubGlobal('crypto', webcrypto)
  vi.mocked(loadDeviceCredential).mockResolvedValue(undefined)
  vi.clearAllMocks()
})
it('enrolls once then sends only credential on alternate routes', async () => {
  const auth = new DeviceAuth()
  const first = await auth.payload(challenge, 'legacy-secret')
  expect(first.token).toBe('legacy-secret')
  expect(first.version).toBe(2)
  await auth.enrolled({
    credential: 'device-secret',
    device: { id: 'server-device-1' }
  })
  const next = await auth.payload(challenge, 'legacy-secret', true)
  expect(next.credential).toBe('device-secret')
  expect(next.token).toBeUndefined()
  expect(next.deviceId).toBe('server-device-1')
  expect(next.protocolVersion).toEqual(expect.any(Number))
  expect(next.clientInstanceId).toEqual(expect.any(String))
  expect(saveDeviceCredential).toHaveBeenLastCalledWith(
    'host-a',
    expect.objectContaining({
      credential: 'device-secret',
      deviceId: 'server-device-1',
      hostPublicSpki: 'aG9zdA'
    })
  )
  await auth.refused('DEVICE_REVOKED')
  expect(clearDeviceCredential).toHaveBeenCalledWith('host-a')
})
it('never enrolls an alternate route with a token', async () => {
  await expect(new DeviceAuth().payload(challenge, 'legacy-secret', true)).rejects.toThrow(
    'Device credential required'
  )
  expect(saveDeviceCredential).not.toHaveBeenCalled()
})
it('keeps legacy access without WebCrypto', async () => {
  vi.stubGlobal('crypto', {
    getRandomValues: webcrypto.getRandomValues.bind(webcrypto)
  })
  expect(await new DeviceAuth().payload(challenge, 'legacy-secret')).toEqual(
    expect.objectContaining({
      token: 'legacy-secret',
      protocolVersion: expect.any(Number),
      deviceId: expect.any(String),
      clientInstanceId: expect.any(String)
    })
  )
  await expect(new DeviceAuth().payload(challenge, 'legacy-secret', true)).rejects.toThrow(
    'secureContextRequired'
  )
})
it('removes pairing fragment before storage or authentication and refuses a wrong pin', async () => {
  const replaceState = vi.fn()
  vi.stubGlobal('location', { hash: '#pair=code&host=host-a&key=wrong', pathname: '/', search: '' })
  vi.stubGlobal('history', { replaceState })
  const auth = new DeviceAuth()
  expect(replaceState).toHaveBeenCalledWith(null, '', '/')
  expect(loadDeviceCredential).not.toHaveBeenCalled()
  await expect(auth.payload(challenge, null)).rejects.toThrow('HostKeyChanged')
  expect(saveDeviceCredential).not.toHaveBeenCalled()
  vi.stubGlobal('location', undefined)
})
it('refuses a changed host key without sending a credential', async () => {
  const auth = new DeviceAuth()
  await auth.payload(challenge, 'legacy-secret')
  await auth.enrolled({ credential: 'device-secret' })
  await expect(auth.payload({ ...challenge, publicSpki: 'other-key' }, null, true)).rejects.toThrow(
    'HostKeyChanged'
  )
})

it.each([
  'DEVICE_REVOKED',
  'DEVICE_REJECTED',
  'AUTH_REVOKED',
  'AUTH_NOT_APPROVED',
  'AUTH_WRONG_KEY',
  'AUTH_UNKNOWN_CREDENTIAL'
])('clears the host credential for terminal refusal %s', async (code) => {
  const auth = new DeviceAuth()
  await auth.payload(challenge, 'legacy-secret')
  await auth.refused(code)
  expect(clearDeviceCredential).toHaveBeenCalledWith('host-a')
})

it.each([
  'DEVICE_PENDING',
  'AUTH_EXPIRED',
  'AUTH_REPLAY',
  'AUTH_INVALID_SIGNATURE'
])('keeps the host credential for non-terminal refusal %s', async (code) => {
  const auth = new DeviceAuth()
  await auth.payload(challenge, 'legacy-secret')
  await auth.refused(code)
  expect(clearDeviceCredential).not.toHaveBeenCalled()
})

it('enters waiting and polls until approved', async () => {
  const waiting = vi.fn()
  let calls = 0
  const status = vi.fn(async () => ({ approval: ++calls === 1 ? 'pending' : 'approved' }))
  await pollDeviceApproval(status, waiting, async () => {})
  expect(waiting).toHaveBeenCalledTimes(1)
  expect(status).toHaveBeenCalledTimes(2)
})
it('keeps polling through a transport failure until approval arrives', async () => {
  const waiting = vi.fn()
  let calls = 0
  const status = vi.fn(async () => {
    calls += 1
    if (calls === 1) return { approval: 'pending' }
    if (calls === 2) throw Object.assign(new Error('socket closed'), { code: 'closed' })
    return { approval: 'approved' }
  })
  await pollDeviceApproval(status, waiting, async () => {})
  expect(status).toHaveBeenCalledTimes(3)
})

it('pairs with a matching fingerprint and stores its host credential', async () => {
  vi.stubGlobal('location', {
    hash: '#pair=pair-code&host=host-a&key=R0CuY0ewFywBJU_1W65a_w',
    pathname: '/',
    search: ''
  })
  vi.stubGlobal('history', { replaceState: vi.fn() })
  const auth = new DeviceAuth()
  const payload = await auth.payload(challenge, 'unused-token')
  expect(payload.pairingCode).toBe('pair-code')
  expect(payload.token).toBeUndefined()
  await auth.enrolled({ credential: 'paired-secret' })
  expect(saveDeviceCredential).toHaveBeenLastCalledWith(
    'host-a',
    expect.objectContaining({ credential: 'paired-secret' })
  )
  vi.stubGlobal('location', undefined)
})
it('retries a failed enrollment write instead of losing the issued credential', async () => {
  const auth = new DeviceAuth()
  await auth.payload(challenge, 'legacy-secret')
  vi.mocked(saveDeviceCredential).mockClear()
  vi.mocked(saveDeviceCredential).mockRejectedValueOnce(new DOMException('aborted', 'AbortError'))
  await expect(
    auth.enrolled({ credential: 'device-secret', device: { id: 'server-device-1' } })
  ).rejects.toThrow('aborted')

  // The next handshake writes the memory record again.
  const next = await auth.payload(challenge, 'legacy-secret', true)
  expect(next.credential).toBe('device-secret')
  expect(saveDeviceCredential).toHaveBeenCalledTimes(2)
  expect(saveDeviceCredential).toHaveBeenLastCalledWith(
    'host-a',
    expect.objectContaining({ credential: 'device-secret', deviceId: 'server-device-1' })
  )
  // Once saved, later handshakes do not write again.
  await auth.payload(challenge, 'legacy-secret', true)
  expect(saveDeviceCredential).toHaveBeenCalledTimes(2)
})

it('authenticates the raced relay route with a relay pairing code (#2840 H3)', async () => {
  vi.stubGlobal('location', {
    hash: '#pair=relay-code&host=host-a&key=R0CuY0ewFywBJU_1W65a_w&spki=aG9zdA&relay=https%3A%2F%2Fconnect.example',
    pathname: '/c/host-a/',
    search: ''
  })
  vi.stubGlobal('history', { replaceState: vi.fn() })
  const auth = new DeviceAuth()
  expect(auth.hasRelayPairingFor('host-a')).toBe(true)
  expect(auth.hasRelayPairingFor('host-b')).toBe(false)
  const payload = await auth.payload(challenge, null, true, true)
  expect(payload.pairingCode).toBe('relay-code')
  expect(payload.token).toBeUndefined()
  vi.stubGlobal('location', undefined)
})
it('keeps a direct pairing link off alternate routes', async () => {
  vi.stubGlobal('location', {
    hash: '#pair=lan-code&host=host-a&key=R0CuY0ewFywBJU_1W65a_w',
    pathname: '/',
    search: ''
  })
  vi.stubGlobal('history', { replaceState: vi.fn() })
  const auth = new DeviceAuth()
  expect(auth.hasRelayPairingFor('host-a')).toBe(false)
  await expect(auth.payload(challenge, null, true)).rejects.toThrow('Device credential required')
  vi.stubGlobal('location', undefined)
})

function stubRelayPairingLink(): void {
  vi.stubGlobal('location', {
    hash: '#pair=relay-code&host=host-a&key=R0CuY0ewFywBJU_1W65a_w&spki=aG9zdA&relay=https%3A%2F%2Fconnect.example',
    pathname: '/pair',
    search: ''
  })
  vi.stubGlobal('history', { replaceState: vi.fn() })
}
it('refuses to send a relay pairing code off a relay route (#2844 review)', async () => {
  stubRelayPairingLink()
  try {
    const auth = new DeviceAuth()
    await expect(auth.payload(challenge, null, true, false)).rejects.toThrow('CredentialRequired')
    // The page-origin socket (not alternate) must not send it either.
    await expect(auth.payload(challenge, 'legacy-secret')).rejects.toThrow('CredentialRequired')
    expect(saveDeviceCredential).not.toHaveBeenCalled()
  } finally {
    vi.stubGlobal('location', undefined)
  }
})
it('a signed-in owner holding a relay code enrolls with that code on the relay only (#2844 review)', async () => {
  stubRelayPairingLink()
  vi.mocked(hasConnectSession).mockReturnValue(true)
  vi.mocked(requestConnectEnrollmentGrant).mockClear()
  vi.mocked(requestConnectEnrollmentGrant).mockResolvedValue('connect-grant')
  try {
    const auth = new DeviceAuth()
    // No Connect-grant enrollment races the relay pairing code on a direct route.
    await expect(auth.payload(challenge, null, true, false)).rejects.toThrow('CredentialRequired')
    expect(requestConnectEnrollmentGrant).not.toHaveBeenCalled()
    const relay = await auth.payload(challenge, null, true, true)
    expect(relay.pairingCode).toBe('relay-code')
    expect(relay.connectGrant).toBeUndefined()
    expect(requestConnectEnrollmentGrant).not.toHaveBeenCalled()
  } finally {
    vi.mocked(hasConnectSession).mockReturnValue(false)
    vi.mocked(requestConnectEnrollmentGrant).mockResolvedValue(null)
    vi.stubGlobal('location', undefined)
  }
})

it('treats a spent pairing code as a re-pair refusal that clears the link (#2844 review)', async () => {
  for (const code of ['PAIRING_EXPIRED', 'PAIRING_INVALID', 'PAIRING_CONSUMED']) {
    expect(deviceRefusalKind(code)).toBe('re-pair')
    expect(isPairingCodeRefusal(code)).toBe(true)
    expect(isRouteRaceRefusal(code)).toBe(true)
  }
  // Network failures stay on the retry path.
  expect(isRouteRaceRefusal('NETWORK_ERROR')).toBe(false)
  expect(isPairingCodeRefusal('AUTH_REVOKED')).toBe(false)

  stubRelayPairingLink()
  try {
    const auth = new DeviceAuth()
    expect(auth.hasRelayPairingFor('host-a')).toBe(true)
    await auth.refused('PAIRING_EXPIRED')
    expect(auth.hasRelayPairingFor('host-a')).toBe(false)
  } finally {
    vi.stubGlobal('location', undefined)
  }
})

describe('deviceClientIdentity', () => {
  it('names the desktop app by its operating system, never web', () => {
    const windows = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36'
    const mac = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/605.1.15'
    const linux = 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36'
    expect(deviceClientIdentity(true, windows)).toEqual({
      name: 'Troupe on Windows',
      platform: 'windows'
    })
    expect(deviceClientIdentity(true, mac)).toEqual({ name: 'Troupe on Mac', platform: 'macos' })
    expect(deviceClientIdentity(true, linux)).toEqual({
      name: 'Troupe on Linux',
      platform: 'linux'
    })
    expect(deviceClientIdentity(true, '')).toEqual({ name: 'Troupe', platform: 'desktop' })
  })

  it('names a browser by what it is, on platform web', () => {
    const chrome =
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36'
    expect(deviceClientIdentity(false, chrome)).toEqual({
      name: 'Chrome on Windows',
      platform: 'web'
    })
  })
})
