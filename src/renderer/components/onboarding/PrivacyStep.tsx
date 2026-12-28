import type { AcquisitionSource, TelemetryStepOutcome } from '@shared/types/telemetry.types'
import { useState } from 'react'
import { ArrowLeft } from '@/components/icons'
import {
  NeverSentStrip,
  offReason,
  PrivacyAnswerRows,
  PrivacyDocsLink,
  TelemetryOffRow
} from '@/components/settings/privacy/PrivacyParts'
import { ACQUISITION_OPTIONS, PRIVACY_COPY as C } from '@/components/settings/privacy/privacy-copy'
import { SettingsCard } from '@/components/settings/SettingsGroup'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { SettingsRow, settingsDescriptionId } from '@/components/settings/SettingsRow'
import { SettingsSelect } from '@/components/settings/SettingsSelect'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { useTelemetryConsent } from '@/hooks/use-telemetry-consent'
import { logFrontendError } from '@/lib/log-api'
import {
  answersChange,
  type PrivacyAnswers,
  recordedAnswers,
  unsavedOnboardingAnswers
} from '@/lib/telemetry-api'
import { useTelemetryConsentStore } from '@/stores/telemetry-consent-store'
import { StepFrame, TOUCH_TARGET_CLASS } from './OnboardingFrame'

const HEARD_FROM_ID = 'onboarding-heard-from'
const ALL_OFF: PrivacyAnswers = { usage: false, errors: false }

type SaveFailure = 'failed' | 'view-only' | null

function log(level: 'info' | 'warn', message: string): void {
  void logFrontendError({ level, source: 'onboarding', message })
}

export function PrivacyStep({
  onBack,
  onNext
}: {
  onBack: () => void
  onNext: (outcome: TelemetryStepOutcome) => void
}): React.JSX.Element {
  const { view, error: readError, reload } = useTelemetryConsent()
  const [edited, setEdited] = useState<PrivacyAnswers | null>(null)
  const answers = edited ?? (view ? recordedAnswers(view) : ALL_OFF)
  const [heardFrom, setHeardFrom] = useState<AcquisitionSource | 'none' | ''>('')
  const [saving, setSaving] = useState(false)
  const [failure, setFailure] = useState<SaveFailure>(null)

  const reading = view === null && readError === null
  const readFailed = view === null && readError !== null
  const off = view ? offReason(view) : null
  const locked = view === null || off !== null || failure === 'view-only'
  const unsaved = readFailed || (failure === 'failed' && !locked)

  const save = async (): Promise<void> => {
    setSaving(true)
    const result = await useTelemetryConsentStore.getState().change({
      ...answersChange(answers),
      ...(answers.usage && heardFrom && heardFrom !== 'none' ? { heard_from: heardFrom } : {})
    })
    setSaving(false)
    if (result.success) {
      unsavedOnboardingAnswers.clear()
      log(
        'info',
        `Privacy: usage=${answers.usage ? 'on' : 'off'} errors=${answers.errors ? 'on' : 'off'}`
      )
      onNext('completed')
      return
    }
    log('warn', `Privacy answers not saved (${result.code})`)
    if (result.code === 'FORBIDDEN') {
      setFailure('view-only')
      return
    }
    unsavedOnboardingAnswers.keep(answers)
    setFailure('failed')
  }

  const next = (): void => {
    if (saving || reading) return
    if (locked || failure === 'failed') {
      if (failure === 'failed') {
        unsavedOnboardingAnswers.keep(answers)
        useTelemetryConsentStore.getState().leaveUnsaved(answersChange(answers))
      }
      const why = readFailed ? 'read failed' : off ? 'telemetry off' : failure
      log('info', `Privacy step left without a save (${why})`)
      onNext('skipped')
      return
    }
    void save()
  }

  return (
    <StepFrame
      step="privacy"
      title={C['onboarding.title']}
      body={C['onboarding.body']}
      footer={
        <>
          <Button variant="ghost" size="sm" className={TOUCH_TARGET_CLASS} onClick={onBack}>
            <ArrowLeft size={14} className="mr-1.5" />
            Back
          </Button>
          <Button
            size="sm"
            className={TOUCH_TARGET_CLASS}
            disabled={saving || reading}
            onClick={next}
          >
            {unsaved ? C['error.continueUnsaved'] : 'Continue'}
          </Button>
        </>
      }
    >
      <NeverSentStrip />
      {reading && (
        <div className="flex items-center gap-2 text-xs text-muted-foreground" role="status">
          <Spinner size={14} decorative />
          Loading privacy settings…
        </div>
      )}
      {readFailed && (
        <SettingsNotice
          tone="danger"
          role="alert"
          action={
            <Button
              variant="secondary"
              size="xs"
              className={TOUCH_TARGET_CLASS}
              onClick={() => void reload()}
            >
              Try again
            </Button>
          }
        >
          {readError}
        </SettingsNotice>
      )}
      {off && (
        <SettingsCard>
          <TelemetryOffRow reason={off} />
        </SettingsCard>
      )}
      {failure === 'view-only' && <SettingsNotice>{C.viewOnly}</SettingsNotice>}
      {failure === 'failed' && !locked && (
        <SettingsNotice
          tone="danger"
          role="alert"
          action={
            <Button
              variant="secondary"
              size="xs"
              className={TOUCH_TARGET_CLASS}
              disabled={saving}
              onClick={() => void save()}
            >
              Try again
            </Button>
          }
        >
          {C['error.save']}
        </SettingsNotice>
      )}
      <PrivacyAnswerRows
        idPrefix="onboarding-privacy"
        answers={off ? ALL_OFF : answers}
        onChange={setEdited}
        disabled={locked}
      />
      {answers.usage && !locked && (
        <SettingsCard>
          <SettingsRow
            htmlFor={HEARD_FROM_ID}
            label={C['acquisition.label']}
            description={C['acquisition.description']}
          >
            <SettingsSelect
              id={HEARD_FROM_ID}
              aria-describedby={settingsDescriptionId(HEARD_FROM_ID)}
              options={ACQUISITION_OPTIONS}
              placeholder={C['acquisition.placeholder']}
              value={heardFrom}
              onValueChange={(value) => setHeardFrom(value as AcquisitionSource | 'none')}
            />
          </SettingsRow>
        </SettingsCard>
      )}
      <p className="text-xs leading-relaxed text-muted-foreground">
        {C['onboarding.ping']} {C['anonymous.description']} <PrivacyDocsLink source="onboarding" />
      </p>
    </StepFrame>
  )
}
