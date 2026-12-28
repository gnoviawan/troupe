import type { IpcResult } from '@shared/types/ipc.types'
import type {
  TelemetryChatsOpenedReport,
  TelemetryChoice,
  TelemetryConsentChange,
  TelemetryOnboardingStep,
  TelemetryOnboardingStepReport,
  TelemetryStepOutcome,
  TelemetryView
} from '@shared/types/telemetry.types'
import { hostKey } from './host-context'
import { getJson, postJson, putJson, servedPageAgeMs } from './ipc/http'
import { invokeIpc } from './ipc/tauri'
import { logFrontendError } from './log-api'
import { isTauriContext } from './tauri-runtime'

const ROUTE = '/api/telemetry'

export interface TelemetryApi {
  get(): Promise<IpcResult<TelemetryView>>
  set(change: TelemetryConsentChange): Promise<IpcResult<TelemetryView>>
  reportOnboardingStep(report: TelemetryOnboardingStepReport): Promise<IpcResult<null>>
  reportChatsOpened(report: TelemetryChatsOpenedReport): Promise<IpcResult<null>>
}

export const desktopTelemetryApi: TelemetryApi = {
  get: () => invokeIpc('telemetry_get'),
  set: (change) => invokeIpc('telemetry_set', { change }),
  reportOnboardingStep: (report) => invokeIpc('telemetry_onboarding_step', { report }),
  reportChatsOpened: (report) => invokeIpc('telemetry_chats_opened', { report })
}

export const webTelemetryApi: TelemetryApi = {
  get: () => getJson(ROUTE),
  set: (change) => putJson(ROUTE, change),
  reportOnboardingStep: (report) => postJson(`${ROUTE}/onboarding-step`, report),
  reportChatsOpened: (report) =>
    postJson(`${ROUTE}/chats-opened`, { ...report, page_age_ms: servedPageAgeMs() })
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
  },
  reportOnboardingStep: (report) => transport().reportOnboardingStep(report),
  reportChatsOpened: (report) => transport().reportChatsOpened(report)
}

export function reportOnboardingStep(
  step: TelemetryOnboardingStep,
  outcome: TelemetryStepOutcome
): void {
  void telemetryApi.reportOnboardingStep({ step, outcome }).then((result) => {
    if (result.success) return
    void logFrontendError({
      level: 'warn',
      source: 'telemetry-api',
      message: `onboarding step ${step} not reported: code=${result.code}`
    })
  })
}

export function reportChatsOpened(latenciesMs: number[]): void {
  const client = isTauriContext() ? 'react-desktop' : 'react-web'
  void telemetryApi.reportChatsOpened({ client, latencies_ms: latenciesMs }).then((result) => {
    if (result.success) return
    void logFrontendError({
      level: 'warn',
      source: 'telemetry-api',
      message: `${latenciesMs.length} chat open times not reported: code=${result.code}`
    })
  })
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

/** What may be saved without a user action: the notice and the refusals, never a grant. */
export function refusedAnswers(answers: PrivacyAnswers): TelemetryConsentChange {
  return {
    noticed: true,
    ...(answers.usage ? {} : { usage: 'denied' }),
    ...(answers.errors ? {} : { errors: 'denied' })
  }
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

const UNSAVED_REFUSAL_KEY = 'troupe.telemetry.unsavedUsageRefusal'

/** Refusals that storage did not take. They last until the page reloads. */
const refusalsInMemory = new Set<string>()

function refusalStorage(use: (storage: Storage, key: string) => void): boolean {
  try {
    use(window.localStorage, hostKey(UNSAVED_REFUSAL_KEY))
    return true
  } catch {
    return false
  }
}

/** The user's last usage answer was No and the host has not confirmed it. Survives a reload. */
export const unsavedUsageRefusal = {
  keep(): void {
    const stored = refusalStorage((storage, key) => storage.setItem(key, '1'))
    if (!stored) refusalsInMemory.add(hostKey(UNSAVED_REFUSAL_KEY))
  },
  read(): boolean {
    let kept = refusalsInMemory.has(hostKey(UNSAVED_REFUSAL_KEY))
    refusalStorage((storage, key) => {
      kept ||= storage.getItem(key) !== null
    })
    return kept
  },
  clear(): void {
    refusalsInMemory.delete(hostKey(UNSAVED_REFUSAL_KEY))
    refusalStorage((storage, key) => storage.removeItem(key))
  }
}

export function needsNotice(view: TelemetryView): boolean {
  return view.noticed_at_ms === null && view.disabled_by === null
}
