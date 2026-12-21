import { ColorSwatchGroup } from '@/components/settings/ColorSwatchGroup'
import { rowId } from '@/components/settings/row-id'
import { SettingsCard, SettingsGroup } from '@/components/settings/SettingsGroup'
import { SettingsSection } from '@/components/settings/SettingsLayout'
import { SettingsRow, settingsDescriptionId } from '@/components/settings/SettingsRow'
import { Button } from '@/components/ui/button'
import { PANEL_FIELD_CLASS } from '@/components/ui/panel-styles'
import { cn } from '@/lib/utils'
import type { Project, ProjectColor } from '@/types/project'
import { ProjectIconField } from './icon-field'

/** Sized like `SettingsSelect`: full width when narrow, 15rem in a row. */
const FIELD_SIZE_CLASS = 'h-8 pointer-coarse:h-11 w-full px-2.5 @[35rem]:w-60'

interface GeneralSectionProps {
  name: string
  rootPath: string
  color: ProjectColor
  /** The edited project's id and stored icon; without an id the Icon row is hidden. */
  projectId?: string
  icon?: Project['icon']
  onNameChange: (name: string) => void
  onRootPathChange: (path: string) => void
  onBrowseRootPath: () => void
  onColorChange: (color: ProjectColor) => void
}

export function GeneralSection({
  name,
  rootPath,
  color,
  projectId,
  icon,
  onNameChange,
  onRootPathChange,
  onBrowseRootPath,
  onColorChange
}: GeneralSectionProps): React.JSX.Element {
  return (
    <SettingsSection id="general">
      <SettingsGroup
        title="Project"
        description="Name, folder on disk, and how the sidebar marks it."
      >
        <SettingsCard>
          <SettingsRow id={rowId('project-name')} htmlFor="project-name" label="Name">
            <input
              id="project-name"
              type="text"
              autoComplete="off"
              spellCheck={false}
              value={name}
              onChange={(event) => onNameChange(event.target.value)}
              className={cn(PANEL_FIELD_CLASS, FIELD_SIZE_CLASS)}
            />
          </SettingsRow>
          <SettingsRow
            id={rowId('project-root-directory')}
            htmlFor="project-root-directory"
            label="Root directory"
            description="Changing it only affects new terminals."
          >
            <input
              id="project-root-directory"
              type="text"
              autoComplete="off"
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              aria-describedby={settingsDescriptionId('project-root-directory')}
              value={rootPath}
              onChange={(event) => onRootPathChange(event.target.value)}
              className={cn(PANEL_FIELD_CLASS, FIELD_SIZE_CLASS, 'min-w-0 font-mono')}
            />
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 pointer-coarse:h-11 shrink-0"
              onClick={onBrowseRootPath}
            >
              Browse
            </Button>
          </SettingsRow>
          <SettingsRow
            id={rowId('project-color')}
            describes="project-color"
            label="Color"
            description="Marks this project in the sidebar."
          >
            <ColorSwatchGroup
              aria-label="Project color"
              aria-describedby={settingsDescriptionId('project-color')}
              value={color}
              onValueChange={onColorChange}
            />
          </SettingsRow>
          {projectId && (
            <SettingsRow
              id={rowId('project-icon')}
              describes="project-icon"
              label="Icon"
              description="PNG, JPG, WebP, SVG or ICO, up to 1 MB. Shown on every device."
            >
              <ProjectIconField
                projectId={projectId}
                name={name}
                color={color}
                icon={icon}
                errorId="project-icon-error"
              />
            </SettingsRow>
          )}
        </SettingsCard>
      </SettingsGroup>
    </SettingsSection>
  )
}
