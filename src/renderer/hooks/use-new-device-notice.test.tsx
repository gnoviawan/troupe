import { act, renderHook } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { AcpTransport } from '@/lib/acp-transport'
import { newDeviceToastId, useNewDeviceNotice } from './use-new-device-notice'

interface ToastOptions {
  id: string
  description: string
  duration: number
  action: { label: string; onClick: () => void }
  cancel: { label: string; onClick: () => void }
}

const { toast } = vi.hoisted(() => ({
  toast: Object.assign(vi.fn(), { error: vi.fn(), dismiss: vi.fn() })
}))
vi.mock('sonner', () => ({ toast }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

function fakeTransport(currentDeviceId: string | null = null) {
  const listeners = new Map<string, Set<(payload: unknown) => void>>()
  const revokeDevice = vi.fn(async (deviceId: string) => ({ deviceId, revoked: true as const }))
  const transport: Partial<AcpTransport> = {
    revokeDevice,
    getAuthenticatedDeviceId: () => currentDeviceId,
    onEvent<T>(event: string, cb: (payload: T) => void): () => void {
      const set = listeners.get(event) ?? new Set()
      listeners.set(event, set)
      const wrapped = cb as (payload: unknown) => void
      set.add(wrapped)
      return () => set.delete(wrapped)
    }
  }
  const emit = (event: string, payload: unknown): void => {
    for (const cb of listeners.get(event) ?? []) cb(payload)
  }
  return { transport, revokeDevice, emit, listeners }
}

const ENROLLED = {
  deviceId: 'dev-new',
  name: 'Pixel 9',
  platform: 'Android',
  access: 'full-control',
  approval: 'approved'
}

function lastToast(): { title: string; options: ToastOptions } {
  const call = toast.mock.calls.at(-1) as [string, ToastOptions]
  return { title: call[0], options: call[1] }
}

describe('new-device notice', () => {
  afterEach(() => {
    toast.mockReset()
    toast.error.mockReset()
    toast.dismiss.mockReset()
  })

  it('shows "New device signed in" with the name and platform, Revoke and Dismiss, until pressed', () => {
    const { transport, emit } = fakeTransport()
    renderHook(() => useNewDeviceNotice(transport))
    act(() => emit('device.enrolled', ENROLLED))
    expect(toast).toHaveBeenCalledTimes(1)
    const { title, options } = lastToast()
    expect(title).toBe('New device signed in')
    expect(options.description).toBe('Pixel 9 · Android')
    expect(options.id).toBe(newDeviceToastId('dev-new'))
    expect(options.duration).toBe(Number.POSITIVE_INFINITY)
    expect(options.action.label).toBe('Revoke')
    expect(options.cancel.label).toBe('Dismiss')
  })

  it('Revoke calls devices.revoke for that device', async () => {
    const { transport, emit, revokeDevice } = fakeTransport()
    renderHook(() => useNewDeviceNotice(transport))
    act(() => emit('device.enrolled', ENROLLED))
    await act(async () => {
      lastToast().options.action.onClick()
    })
    expect(revokeDevice).toHaveBeenCalledWith('dev-new')
    expect(toast.error).not.toHaveBeenCalled()
  })

  it('a failed revoke says so in place of the notice', async () => {
    const { transport, emit, revokeDevice } = fakeTransport()
    revokeDevice.mockRejectedValueOnce(new Error('offline'))
    renderHook(() => useNewDeviceNotice(transport))
    act(() => emit('device.enrolled', ENROLLED))
    await act(async () => {
      lastToast().options.action.onClick()
    })
    expect(toast.error).toHaveBeenCalledWith(
      "Couldn't revoke Pixel 9. Remove it in Remote access.",
      { id: newDeviceToastId('dev-new') }
    )
  })

  it('Dismiss closes the notice without revoking', () => {
    const { transport, emit, revokeDevice } = fakeTransport()
    renderHook(() => useNewDeviceNotice(transport))
    act(() => emit('device.enrolled', ENROLLED))
    lastToast().options.cancel.onClick()
    expect(toast.dismiss).toHaveBeenCalledWith(newDeviceToastId('dev-new'))
    expect(revokeDevice).not.toHaveBeenCalled()
  })

  it('stays quiet for this device itself and for an unreadable payload', () => {
    const { transport, emit } = fakeTransport('dev-new')
    renderHook(() => useNewDeviceNotice(transport))
    act(() => emit('device.enrolled', ENROLLED))
    act(() => emit('device.enrolled', { name: 'no id' }))
    expect(toast).not.toHaveBeenCalled()
  })

  it('unsubscribes on unmount', () => {
    const { transport, listeners } = fakeTransport()
    const { unmount } = renderHook(() => useNewDeviceNotice(transport))
    expect(listeners.get('device.enrolled')?.size).toBe(1)
    unmount()
    expect(listeners.get('device.enrolled')?.size).toBe(0)
  })
})
