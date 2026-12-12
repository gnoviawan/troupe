import { act, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { DeviceChangesBanner } from '@/components/DeviceChangesBanner'
import {
  _resetDeviceChangesRequestForTesting,
  getDeviceChangesRequest,
  noteDeviceAuthenticated
} from '@/lib/device-changes-request'

const { toastSuccess } = vi.hoisted(() => ({ toastSuccess: vi.fn() }))
vi.mock('sonner', () => ({ toast: { success: toastSuccess } }))
vi.mock('@/lib/log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

afterEach(() => {
  _resetDeviceChangesRequestForTesting()
  toastSuccess.mockReset()
})

describe('DeviceChangesBanner', () => {
  it('renders nothing for a device that is not asking to make changes', () => {
    render(<DeviceChangesBanner />)
    expect(screen.queryByTestId('device-changes-banner')).toBeNull()
  })

  it('shows view only for now with the code to show on the computer', async () => {
    render(<DeviceChangesBanner />)
    await act(async () => {
      await noteDeviceAuthenticated({
        device: { access: 'view-only' },
        host: { displayName: 'HOME' },
        changesRequested: true,
        approvalCode: '482913'
      })
    })
    const banner = screen.getByTestId('device-changes-banner')
    expect(banner).toHaveTextContent('View only for now · show this code to make changes')
    expect(banner).toHaveTextContent('482 913')
  })

  it('toasts once when the owner approved, then hides', async () => {
    render(<DeviceChangesBanner />)
    await act(async () => {
      await noteDeviceAuthenticated({
        device: { access: 'view-only' },
        host: { displayName: 'HOME' },
        changesRequested: true,
        approvalCode: '482913'
      })
    })
    await act(async () => {
      await noteDeviceAuthenticated({
        device: { access: 'full-control' },
        host: { displayName: 'HOME' }
      })
    })
    expect(toastSuccess).toHaveBeenCalledTimes(1)
    expect(toastSuccess).toHaveBeenCalledWith('You can make changes on HOME now.')
    expect(screen.queryByTestId('device-changes-banner')).toBeNull()
    expect(getDeviceChangesRequest().status).toBe('none')
  })
})
