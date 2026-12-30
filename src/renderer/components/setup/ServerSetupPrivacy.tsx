import type { SetupPrivacyAnswers } from '@shared/types/server-setup.types'
import { PrivacyAnswerRows } from '@/components/settings/privacy/PrivacyParts'
import { PRIVACY_COPY } from '@/components/settings/privacy/privacy-copy'
import type { PrivacyAnswers } from '@/lib/telemetry-api'

export function setupPrivacyBody(answers: PrivacyAnswers): SetupPrivacyAnswers {
  return { usageStats: answers.usage, errorReports: answers.errors }
}

export function ServerSetupPrivacy({
  answers,
  onChange,
  disabled
}: {
  answers: PrivacyAnswers
  onChange: (answers: PrivacyAnswers) => void
  disabled: boolean
}): React.JSX.Element {
  return (
    <section aria-labelledby="server-setup-privacy-title" className="flex flex-col gap-2">
      <div className="flex flex-col gap-1">
        <h2 id="server-setup-privacy-title" className="text-sm font-medium text-foreground">
          {PRIVACY_COPY['wizard.title']}
        </h2>
        <p className="text-xs text-muted-foreground">{PRIVACY_COPY['wizard.body']}</p>
      </div>
      <PrivacyAnswerRows
        idPrefix="server-setup-privacy"
        answers={answers}
        onChange={onChange}
        disabled={disabled}
      />
    </section>
  )
}
