export type TelemetryChoice = 'undecided' | 'granted' | 'denied'

export type TelemetryDisabledBy = 'env' | 'ci' | 'config'

export interface TelemetryView {
  install_id: string
  anonymous: boolean
  usage: TelemetryChoice
  errors: TelemetryChoice
  noticed_at_ms: number | null
  /** Consent changes the host has taken. Absent on an older host. */
  consent_count?: number
  disabled_by: TelemetryDisabledBy | null
  disabled_by_var: string | null
}

export type AcquisitionSource =
  | 'github'
  | 'x'
  | 'youtube'
  | 'friend'
  | 'search'
  | 'newsletter'
  | 'other'

export interface TelemetryConsentChange {
  anonymous?: boolean
  usage?: TelemetryChoice
  errors?: TelemetryChoice
  noticed?: boolean
  reset_install_id?: boolean
  /** The count of the view a grant acted on. An older host rejects this field. */
  consent_count?: number
  heard_from?: AcquisitionSource
}

export type TelemetryOnboardingStep = 'welcome' | 'agents' | 'privacy' | 'project'

export type TelemetryStepOutcome = 'completed' | 'skipped'

export interface TelemetryOnboardingStepReport {
  step: TelemetryOnboardingStep
  outcome: TelemetryStepOutcome
}

export interface TelemetryChatsOpenedReport {
  client: 'react-web' | 'react-desktop'
  /** At most 50. The host only counts them by range. */
  latencies_ms: number[]
}
