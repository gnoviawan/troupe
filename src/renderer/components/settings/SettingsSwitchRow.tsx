import { rowId } from '@/components/settings/row-id'
import { SettingsRow, settingsDescriptionId } from '@/components/settings/SettingsRow'
import { Switch } from '@/components/ui/switch'
import { useMobileWebShell } from '@/hooks/use-mobile-web-shell'

interface SettingsSwitchRowProps {
  /** Control id; the row's id is `rowId(id)` so search can jump to it. */
  id: string
  label: string
  /** The switch's own name, where several rows share one label. */
  switchLabel?: string
  description?: string
  checked: boolean
  disabled?: boolean
  className?: string
  onToggle: (enabled: boolean) => void
}

/** A {@link SettingsRow} with a labelled, described `Switch` on the right. */
export function SettingsSwitchRow({
  id,
  label,
  switchLabel,
  description,
  checked,
  disabled,
  className,
  onToggle
}: SettingsSwitchRowProps): React.JSX.Element {
  // Phone: the iPhone-size switch (51x31) a thumb can hit; desktop keeps 36x20.
  const isMobileShell = useMobileWebShell()
  return (
    <SettingsRow
      id={rowId(id)}
      htmlFor={id}
      label={label}
      description={description}
      layout="inline"
      disabled={disabled}
      className={className}
    >
      <Switch
        id={id}
        aria-label={switchLabel}
        size={isMobileShell ? 'ios' : 'default'}
        aria-describedby={description ? settingsDescriptionId(id) : undefined}
        checked={checked}
        disabled={disabled}
        onCheckedChange={onToggle}
      />
    </SettingsRow>
  )
}
