import type { IpcResult } from '@shared/types/ipc.types'
import type { TelemetryConsentChange, TelemetryView } from '@shared/types/telemetry.types'

export interface FakeTelemetryHost {
  view: TelemetryView
  get(): Promise<IpcResult<TelemetryView>>
  set(change: TelemetryConsentChange): Promise<IpcResult<TelemetryView>>
}

export const RESET_INSTALL_ID = 'a1b2c3d4-0000-4000-8000-000000000000'
export const NOTICED_AT_MS = 1_700_000_000_001

export function fakeTelemetryHost(initial: TelemetryView): FakeTelemetryHost {
  const host: FakeTelemetryHost = {
    view: { ...initial },
    get: async () => ({ success: true, data: { ...host.view } }),
    set: async (change) => {
      const v = host.view
      host.view = {
        ...v,
        anonymous: change.anonymous ?? v.anonymous,
        usage: change.usage ?? v.usage,
        errors: change.errors ?? v.errors,
        noticed_at_ms: change.noticed ? (v.noticed_at_ms ?? NOTICED_AT_MS) : v.noticed_at_ms,
        install_id: change.reset_install_id ? RESET_INSTALL_ID : v.install_id
      }
      return { success: true, data: { ...host.view } }
    }
  }
  return host
}
