vi.mock('./log-api', () => ({ logFrontendError: vi.fn() }))

import { webcrypto } from 'node:crypto'
import { beforeEach, expect, it, vi } from 'vitest'
import { DeviceAuth, pollDeviceApproval } from './device-auth'
import {
  clearDeviceCredential,
  loadDeviceCredential,
  saveDeviceCredential
} from './device-credential-store'

vi.mock('./device-credential-store', () => ({
  loadDeviceCredential: vi.fn(),
  saveDeviceCredential: vi.fn(),
  clearDeviceCredential: vi.fn()
}))
vi.mock('./web-client-identity', () => ({
  buildAuthenticatePayload: (token?: string) => (token ? { token } : {})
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
  await auth.enrolled({ credential: 'device-secret' })
  const next = await auth.payload(challenge, 'legacy-secret', true)
  expect(next.credential).toBe('device-secret')
  expect(next.token).toBeUndefined()
  expect(saveDeviceCredential).toHaveBeenLastCalledWith(
    'host-a',
    expect.objectContaining({ credential: 'device-secret', hostPublicSpki: 'aG9zdA' })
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
  vi.stubGlobal('crypto', {})
  expect(await new DeviceAuth().payload(challenge, 'legacy-secret')).toEqual({
    token: 'legacy-secret'
  })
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

it('enters waiting and polls until approved', async () => {
  const waiting = vi.fn()
  const status = vi
    .fn()
    .mockResolvedValueOnce({ approval: 'pending' })
    .mockResolvedValueOnce({ approval: 'approved' })
  await pollDeviceApproval(status, waiting, async () => {})
  expect(waiting).toHaveBeenCalledTimes(1)
  expect(status).toHaveBeenCalledTimes(2)
})
