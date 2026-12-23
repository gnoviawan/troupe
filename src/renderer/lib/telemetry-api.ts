import type { IpcResult } from '@shared/types/ipc.types'
import type {
  TelemetryChoice,
  TelemetryConsentChange,
  TelemetryView
} from '@shared/types/telemetry.types'
import { getJson, putJson } from './ipc/http'
import { invokeIpc } from './ipc/tauri'
import { logFrontendError } from './log-api'
import { isTauriContext } from './tauri-runtime'

const ROUTE = '/api/telemetry'

export interface TelemetryApi {
  get(): Promise<IpcResult<TelemetryView>>
  set(change: TelemetryConsentChange): Promise<IpcResult<TelemetryView>>
}

export const desktopTelemetryApi: TelemetryApi = {
  get: () => invokeIpc('telemetry_get'),
  set: (change) => invokeIpc('telemetry_set', { change })
}

export const webTelemetryApi: TelemetryApi = {
  get: () => getJson(ROUTE),
  set: (change) => putJson(ROUTE, change)
}

function transport(): TelemetryApi {
  return isTauriContext() ? desktopTelemetryApi : webTelemetryApi
}

export const telemetryApi: TelemetryApi = {
  get: () => transport().get(),
  set: async (change) => {
    const result = await transport().set(change)
    if (!result.success) {
      void logFrontendError({
        level: 'warn',
        source: 'telemetry-api',
        message: `change consent (${Object.keys(change).sort().join(',')}) failed: code=${result.code}`
      })
    }
    return result
  }
}

export interface PrivacyAnswers {
  usage: boolean
  errors: boolean
}

export const DEFAULT_PRIVACY_ANSWERS: PrivacyAnswers = { usage: true, errors: false }

export function answered(yes: boolean): TelemetryChoice {
  return yes ? 'granted' : 'denied'
}

export function answersChange(answers: PrivacyAnswers): TelemetryConsentChange {
  return { noticed: true, usage: answered(answers.usage), errors: answered(answers.errors) }
}

export function recordedAnswers(view: TelemetryView): PrivacyAnswers {
  return { usage: view.usage !== 'denied', errors: view.errors === 'granted' }
}

let unsaved: PrivacyAnswers | null = null

export const unsavedOnboardingAnswers = {
  keep(answers: PrivacyAnswers): void {
    unsaved = answers
  },
  read(): PrivacyAnswers | null {
    return unsaved
  },
  clear(): void {
    unsaved = null
  }
}

export function needsNotice(view: TelemetryView): boolean {
  return view.noticed_at_ms === null && view.disabled_by === null
}
