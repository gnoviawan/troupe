import {
  Code,
  offReason,
  PrivacyDocsLink,
  TelemetryOffRow
} from '@/components/settings/privacy/PrivacyParts'
import {
  PRIVACY_ANCHORS as A,
  PRIVACY_COPY as C,
  PRIVACY_PAGE_ID
} from '@/components/settings/privacy/privacy-copy'
import { rowId } from '@/components/settings/row-id'
import { SettingsCard, SettingsGroup } from '@/components/settings/SettingsGroup'
import { SettingsSection, useSettingsSectionVisible } from '@/components/settings/SettingsLayout'
import { SettingsNotice } from '@/components/settings/SettingsNotice'
import { SettingsRow } from '@/components/settings/SettingsRow'
import { SettingsSwitchRow } from '@/components/settings/SettingsSwitchRow'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { useTelemetryConsent } from '@/hooks/use-telemetry-consent'

export function PrivacyPage(): React.JSX.Element {
  const { view, error, viewOnly, change, reload } = useTelemetryConsent(useSettingsSectionVisible())

  if (!view) {
    return error ? (
      <SettingsNotice
        tone="danger"
        action={
          <Button variant="secondary" size="xs" onClick={() => void reload()}>
            Try again
          </Button>
        }
      >
        {error}
      </SettingsNotice>
    ) : (
      <div className="flex items-center gap-2 text-xs text-muted-foreground" role="status">
        <Spinner size={14} decorative />
        Loading privacy settings…
      </div>
    )
  }

  const off = offReason(view)
  const locked = off !== null || viewOnly
  return (
    <div className="flex flex-col gap-8">
      {viewOnly && <SettingsNotice>{C.viewOnly}</SettingsNotice>}
      {error && (
        <SettingsNotice tone="danger" role="alert">
          {error}
        </SettingsNotice>
      )}
      <SettingsGroup title={C['sharing.title']} description={C['sharing.description']}>
        <SettingsCard>
          {off && <TelemetryOffRow reason={off} />}
          <SettingsSwitchRow
            id={A.anonymous}
            label={C['anonymous.label']}
            description={C['anonymous.description']}
            checked={off === null && view.anonymous}
            disabled={locked}
            onToggle={(anonymous) => void change({ anonymous })}
          />
          <SettingsSwitchRow
            id={A.usage}
            label={C['usage.label']}
            description={C['usage.description']}
            checked={off === null && view.noticed_at_ms !== null && view.usage !== 'denied'}
            disabled={locked}
            onToggle={(on) => void change({ usage: on ? 'granted' : 'denied', noticed: true })}
          />
          <SettingsSwitchRow
            id={A.errors}
            label={C['errors.label']}
            description={C['errors.description']}
            checked={off === null && view.errors === 'granted'}
            disabled={locked}
            onToggle={(on) => void change({ errors: on ? 'granted' : 'denied', noticed: true })}
          />
        </SettingsCard>
      </SettingsGroup>
      {off === null && (
        <SettingsGroup title={C['install.title']} description={C['install.description']}>
          <SettingsCard>
            <SettingsRow
              id={rowId(A.installId)}
              label={C['install.label']}
              layout="inline"
              describes={A.installId}
              description={
                <span className="select-all break-all font-mono text-secondary-foreground">
                  {view.install_id}
                </span>
              }
            >
              <Button
                variant="secondary"
                size="xs"
                className="pointer-coarse:min-h-11"
                disabled={locked}
                onClick={() => void change({ reset_install_id: true })}
              >
                {C['install.reset']}
              </Button>
            </SettingsRow>
          </SettingsCard>
        </SettingsGroup>
      )}
      {off === null && (
        <p className="border-t-[0.5px] border-border pt-6 text-xs leading-relaxed text-muted-foreground">
          {C['footnote.before']} <Code>DO_NOT_TRACK=1</Code> {C['footnote.or']}{' '}
          <Code>TROUPE_TELEMETRY=off</Code> {C['footnote.after']}{' '}
          <PrivacyDocsLink source="privacy-settings" />
        </p>
      )}
    </div>
  )
}

export function PrivacySection(): React.JSX.Element {
  return (
    <SettingsSection id={PRIVACY_PAGE_ID}>
      <PrivacyPage />
    </SettingsSection>
  )
}
