import { SettingsSection } from '@/components/settings/SettingsLayout'
import { TroupeMcpSettings } from '@/components/settings/troupe-mcp/TroupeMcpSettings'

export function TroupeMcpSection(): React.JSX.Element {
  return (
    <SettingsSection id="troupe-mcp">
      <TroupeMcpSettings />
    </SettingsSection>
  )
}
