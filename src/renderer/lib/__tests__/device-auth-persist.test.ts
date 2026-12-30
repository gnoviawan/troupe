import { beforeEach, describe, expect, it, vi } from 'vitest'

const { logFrontendError } = vi.hoisted(() => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))
vi.mock('../log-api', () => ({ logFrontendError }))

import { recordDeviceEnrollment, recordDeviceRefusal } from '../device-auth-persist'

describe('device credential store failures from handshakes', () => {
  beforeEach(() => logFrontendError.mockClear())

  it('logs a rejected enrollment write without the credential and does not reject', async () => {
    const auth = {
      enrolled: vi.fn(() => Promise.reject(new DOMException('tx aborted', 'AbortError')))
    }
    await expect(
      recordDeviceEnrollment(auth, { credential: 'secret-cred' }, 'Test.handshake')
    ).resolves.toBeUndefined()
    expect(logFrontendError).toHaveBeenCalledTimes(1)
    const entry = JSON.stringify(logFrontendError.mock.calls[0])
    expect(entry).toContain('AbortError')
    expect(entry).toContain('Test.handshake')
    expect(entry).not.toContain('secret-cred')
  })

  it('logs a rejected refusal removal and does not reject', async () => {
    const auth = { refused: vi.fn(() => Promise.reject(new Error('quota'))) }
    await expect(
      recordDeviceRefusal(auth, 'DEVICE_REVOKED', 'Test.handshake')
    ).resolves.toBeUndefined()
    expect(logFrontendError).toHaveBeenCalledTimes(1)
  })

  it('stays silent when the store write succeeds', async () => {
    await recordDeviceEnrollment({ enrolled: vi.fn(async () => {}) }, {}, 'Test.handshake')
    expect(logFrontendError).not.toHaveBeenCalled()
  })
})
