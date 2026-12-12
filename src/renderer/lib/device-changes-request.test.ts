import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  _resetDeviceChangesRequestForTesting,
  acknowledgeChangesApproved,
  formatApprovalCode,
  getDeviceChangesRequest,
  noteDeviceAuthenticated
} from './device-changes-request'

vi.mock('@/lib/log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

afterEach(() => {
  _resetDeviceChangesRequestForTesting()
})

describe('device changes request (this device)', () => {
  it('formats a six-digit code as two groups of three', () => {
    expect(formatApprovalCode('482913')).toBe('482 913')
    expect(formatApprovalCode('12')).toBe('12')
  })

  it('stays idle for a device that is not asking to make changes', async () => {
    await noteDeviceAuthenticated({ device: { access: 'view-only' } })
    expect(getDeviceChangesRequest().status).toBe('none')
    await noteDeviceAuthenticated({ device: { access: 'full-control' } })
    expect(getDeviceChangesRequest().status).toBe('none')
  })

  it('shows the code from the enrollment reply without asking again', async () => {
    const requestChanges = vi.fn()
    await noteDeviceAuthenticated(
      {
        device: { access: 'view-only' },
        host: { displayName: 'HOME' },
        changesRequested: true,
        approvalCode: '482913'
      },
      requestChanges
    )
    expect(getDeviceChangesRequest()).toEqual({
      status: 'requested',
      code: '482913',
      hostName: 'HOME'
    })
    expect(requestChanges).not.toHaveBeenCalled()
  })

  it('gets a fresh code with devices.request_changes after a sign-in that carried none', async () => {
    const requestChanges = vi.fn(async () => ({ deviceId: 'dev-1', approvalCode: '105377' }))
    await noteDeviceAuthenticated(
      { device: { access: 'view-only' }, host: { displayName: 'HOME' }, changesRequested: true },
      requestChanges
    )
    expect(requestChanges).toHaveBeenCalledTimes(1)
    expect(getDeviceChangesRequest()).toEqual({
      status: 'requested',
      code: '105377',
      hostName: 'HOME'
    })
  })

  it('keeps the request without a code when asking again fails', async () => {
    const requestChanges = vi.fn(async () => {
      throw new Error('PAIRING_PENDING_LIMIT')
    })
    await noteDeviceAuthenticated(
      { device: { access: 'view-only' }, changesRequested: true },
      requestChanges
    )
    expect(getDeviceChangesRequest()).toEqual({ status: 'requested', code: null, hostName: null })
  })

  it('reports approval once when a requesting device comes back with full control', async () => {
    await noteDeviceAuthenticated({
      device: { access: 'view-only' },
      host: { displayName: 'HOME' },
      changesRequested: true,
      approvalCode: '482913'
    })
    await noteDeviceAuthenticated({
      device: { access: 'full-control' },
      host: { displayName: 'HOME' }
    })
    expect(getDeviceChangesRequest()).toEqual({ status: 'approved', code: null, hostName: 'HOME' })
    acknowledgeChangesApproved()
    expect(getDeviceChangesRequest().status).toBe('none')
  })

  it('drops the request when the owner declined it (a later view-only sign-in without it)', async () => {
    await noteDeviceAuthenticated({
      device: { access: 'view-only' },
      changesRequested: true,
      approvalCode: '482913'
    })
    await noteDeviceAuthenticated({ device: { access: 'view-only' } })
    expect(getDeviceChangesRequest().status).toBe('none')
  })
})
