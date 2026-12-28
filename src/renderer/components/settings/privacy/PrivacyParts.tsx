import type { TelemetryView } from '@shared/types/telemetry.types'
import { Lock } from '@/components/icons'
import { TOUCH_HIT_AREA_CLASS } from '@/components/phone-modal-classes'
import { openerApi } from '@/lib/api'
import { logFrontendError } from '@/lib/log-api'
import type { PrivacyAnswers } from '@/lib/telemetry-api'
import { cn } from '@/lib/utils'
import { SettingsCard } from '../SettingsGroup'
import { SettingsSwitchRow } from '../SettingsSwitchRow'
import { StatusWord } from '../StatusWord'
import { PRIVACY_COPY as C, NEVER_SENT } from './privacy-copy'

export function PrivacyDocsLink({ source }: { source: string }): React.JSX.Element {
  const href = C['docs.url']
  return (
    <a
      href={href}
      target="_blank"
      rel="noopener noreferrer"
      className={cn('text-foreground underline underline-offset-2', TOUCH_HIT_AREA_CLASS)}
      onClick={(event) => {
        event.preventDefault()
        void openerApi.openUrlWithSystemBrowser(href).then((result) => {
          if (result.success) return
          void logFrontendError({
            level: 'warn',
            source,
            message: `could not open the telemetry docs: ${result.error}`
          })
        })
      }}
    >
      {C['docs.link']}
    </a>
  )
}

export function NeverSentStrip(): React.JSX.Element {
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 rounded-lg bg-foreground/[0.04] px-3 py-2.5 text-xs">
      <span className="flex items-center gap-1.5 text-muted-foreground">
        <Lock size={12} aria-hidden="true" />
        {C['neverSent.label']}
      </span>
      {NEVER_SENT.map((item) => (
        <span key={item} className="text-foreground">
          {item}
        </span>
      ))}
    </div>
  )
}

export function PrivacyAnswerRows({
  idPrefix,
  answers,
  onChange,
  disabled
}: {
  idPrefix: string
  answers: PrivacyAnswers
  onChange: (answers: PrivacyAnswers) => void
  disabled?: boolean
}): React.JSX.Element {
  return (
    <SettingsCard>
      <SettingsSwitchRow
        id={`${idPrefix}-usage`}
        label={C['answers.usage.label']}
        description={C['answers.usage.description']}
        checked={answers.usage}
        disabled={disabled}
        onToggle={(usage) => onChange({ ...answers, usage })}
      />
      <SettingsSwitchRow
        id={`${idPrefix}-errors`}
        label={C['answers.errors.label']}
        description={C['answers.errors.description']}
        checked={answers.errors}
        disabled={disabled}
        onToggle={(errors) => onChange({ ...answers, errors })}
      />
    </SettingsCard>
  )
}

export function offReason(view: TelemetryView): { code: string; text: string } | null {
  switch (view.disabled_by) {
    case null:
      return null
    case 'env': {
      const variable = view.disabled_by_var ?? 'DO_NOT_TRACK'
      const code = variable === 'TROUPE_TELEMETRY' ? 'TROUPE_TELEMETRY=off' : variable
      return { code, text: C['off.env'] }
    }
    case 'ci':
      return { code: view.disabled_by_var ?? 'CI', text: C['off.ci'] }
    case 'config':
      return { code: 'telemetry.enabled', text: C['off.config'] }
  }
}

export function Code({ children }: { children: string }): React.JSX.Element {
  return (
    <code className="rounded-sm bg-foreground/[0.06] px-1 py-px font-mono text-2xs text-foreground">
      {children}
    </code>
  )
}

export function TelemetryOffRow({
  reason
}: {
  reason: { code: string; text: string }
}): React.JSX.Element {
  return (
    <div
      role="status"
      data-testid="telemetry-off"
      className="flex flex-wrap items-baseline gap-x-3 gap-y-1 px-4 py-3 text-xs"
    >
      <StatusWord tone="warning">{C['off.word']}</StatusWord>{' '}
      <p className="min-w-0 flex-1 leading-relaxed text-secondary-foreground">
        {C['off.before']} <Code>{reason.code}</Code> {reason.text}
      </p>
    </div>
  )
}
