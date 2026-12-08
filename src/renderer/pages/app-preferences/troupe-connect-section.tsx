import { SettingsSection } from '@/components/settings/SettingsLayout'
import { TroupeConnectSettings } from '@/components/settings/troupe-connect/TroupeConnectSettings'
import { TROUPE_CONNECT_PAGE_ID } from '@/components/settings/troupe-connect/troupe-connect-copy'

export function TroupeConnectSection(): React.JSX.Element {
  return (
    <SettingsSection id={TROUPE_CONNECT_PAGE_ID}>
      <TroupeConnectSettings />
    </SettingsSection>
  )
}
