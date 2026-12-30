import { useEffect } from 'react'
import { toast } from 'sonner'
import {
  fillCopy,
  REMOTE_ACCESS_COPY
} from '@/components/settings/remote-access/remote-access-copy'
import { type AcpTransport, getAcpTransport } from '@/lib/acp-transport'
import { logFrontendError } from '@/lib/log-api'

/** The `device.enrolled` fields the notice shows; the host also sends `access` and `approval`. */
export interface EnrolledDevice {
  deviceId: string
  name: string
  platform: string
}

/** One toast per device, so a repeated event replaces it instead of stacking. */
export function newDeviceToastId(deviceId: string): string {
  return `device-enrolled:${deviceId}`
}

function parseEnrolled(payload: unknown): EnrolledDevice | null {
  if (typeof payload !== 'object' || payload === null) return null
  const { deviceId, name, platform } = payload as Record<string, unknown>
  if (typeof deviceId !== 'string' || !deviceId || typeof name !== 'string') return null
  return { deviceId, name, platform: typeof platform === 'string' ? platform : '' }
}

/** Two buttons: let the text keep the full width and put the buttons on their own row. */
const TWO_BUTTON_CLASS_NAMES = {
  toast: 'flex-wrap content-start',
  content: 'min-w-0 grow basis-[calc(100%-28px)]',
  description: '[overflow-wrap:anywhere]',
  actionButton: 'ml-2!'
}

async function revokeFromNotice(
  device: EnrolledDevice,
  transport: Partial<AcpTransport>
): Promise<void> {
  try {
    if (typeof transport.revokeDevice !== 'function') throw new Error('devices.revoke unavailable')
    await transport.revokeDevice(device.deviceId)
    void logFrontendError({
      level: 'info',
      source: 'NewDeviceNotice',
      message: 'devices.revoke from the new-device notice succeeded'
    })
  } catch {
    void logFrontendError({
      level: 'warn',
      source: 'NewDeviceNotice',
      message: 'devices.revoke from the new-device notice failed'
    })
    toast.error(fillCopy('notice.enrolled.revokeFailed', { device: device.name }), {
      id: newDeviceToastId(device.deviceId)
    })
  }
}

/** "New device signed in" with Revoke and Dismiss. It stays until one is pressed. */
export function showNewDeviceNotice(
  device: EnrolledDevice,
  transport: Partial<AcpTransport>
): void {
  const id = newDeviceToastId(device.deviceId)
  toast(REMOTE_ACCESS_COPY['notice.enrolled.title'], {
    id,
    description: fillCopy('notice.enrolled.body', {
      device: device.name,
      platform: device.platform
    }),
    duration: Number.POSITIVE_INFINITY,
    classNames: TWO_BUTTON_CLASS_NAMES,
    action: {
      label: REMOTE_ACCESS_COPY['notice.enrolled.revoke'],
      onClick: () => void revokeFromNotice(device, transport)
    },
    cancel: {
      label: REMOTE_ACCESS_COPY['notice.enrolled.dismiss'],
      onClick: () => toast.dismiss(id)
    }
  })
}

/**
 * Show the new-device notice on `device.enrolled`. The host sends that event
 * only to devices that may manage devices (full control or host-local), so
 * every client that receives it shows the notice, except for its own device.
 * Mounted in both renderer roots.
 */
export function useNewDeviceNotice(transport?: Partial<AcpTransport>): void {
  useEffect(() => {
    const resolved = transport ?? getAcpTransport()
    if (typeof resolved.onEvent !== 'function') return
    return resolved.onEvent<unknown>('device.enrolled', (payload) => {
      const device = parseEnrolled(payload)
      if (!device) {
        void logFrontendError({
          level: 'warn',
          source: 'NewDeviceNotice',
          message: 'device.enrolled payload unreadable'
        })
        return
      }
      if (resolved.getAuthenticatedDeviceId?.() === device.deviceId) return
      void logFrontendError({
        level: 'info',
        source: 'NewDeviceNotice',
        message: 'new-device notice shown'
      })
      showNewDeviceNotice(device, resolved)
    })
  }, [transport])
}
