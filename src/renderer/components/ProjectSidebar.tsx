import { OlderChatsGroup } from '@/components/shell/OlderChatsGroup'
import { QuickChatsGroup } from '@/components/shell/QuickChatsGroup'
import { cn } from '@/lib/utils'
import { useRailCollapsed } from './shell/rail/rail-density'
import { RailFilterButton } from './shell/rail/rail-filter'
import { RAIL_BLOCK_FADE_CLASS } from './shell/rail/rail-motion'
import { AddProjectMenu } from './sidebar/add-project-menu'
import { ProjectList } from './sidebar/project-list'
import { RailDialogs } from './sidebar/rail-dialogs'
import { RailFoldMenu } from './sidebar/rail-fold-menu'
import {
  RAIL_SECTION_BUTTON_CLASS,
  RailSectionHeader,
  useProjectsSectionFold
} from './sidebar/rail-section-header'
import { SSHResizableSection } from './sidebar/ssh-section'
import type { ProjectSidebarProps } from './sidebar/types'
import { useRailController } from './sidebar/use-rail-controller'

/**
 * The shell Rail's Projects section: header with one `+` menu, the project
 * list (each project's row, then the chats `renderProjectContent` puts under
 * it), Quick chats, the SSH section and Older chats. State and handlers live
 * in `useRailController`; this view only lays them out. The Rail container
 * runs the worktree reconciler itself so it keeps running while collapsed,
 * and owns the footer.
 */
export function ProjectSidebar(props: ProjectSidebarProps): React.JSX.Element {
  const { onSSHConnect, onSelectSSHProfile, activeSSHProfileId, renderProjectContent } = props
  const collapsed = useRailCollapsed()
  const { railSections, header, list, dialogs } = useRailController(props)
  const projectIds = list.ungroupedActiveProjects.map((project) => project.id)
  // With no group, this header folds the whole project list (`ProjectList`
  // reads the same `projects` fold).
  const projectsFold = useProjectsSectionFold(
    'projects',
    projectIds,
    projectIds.length,
    list.projectStatus,
    list.openNeedsYou
  )

  return (
    <div className="flex min-h-0 w-full flex-1 flex-col">
      {/* Header with inline + button. Collapsed Rail: a divider at its y. In
          the list's 8px inset like the Groups and Quick chats headers, so its
          label, its + and its collapsed divider line up with theirs. */}
      {!railSections && (
        <div className="px-2">
          <RailSectionHeader label="Projects" fold={projectsFold}>
            {/* No project: no list to filter, so no field would open. */}
            {list.projects.length > 0 && <RailFilterButton className={RAIL_SECTION_BUTTON_CLASS} />}
            <RailFoldMenu buttonClassName={RAIL_SECTION_BUTTON_CLASS} />
            <AddProjectMenu
              onNewProject={header.onNewProject}
              onNewGroup={header.onNewGroup}
              onImportChats={header.onImportChats}
              buttonClassName={RAIL_SECTION_BUTTON_CLASS}
            />
          </RailSectionHeader>
        </div>
      )}

      {/* Project List */}
      <ProjectList
        {...list}
        renderProjectContent={renderProjectContent}
        trailing={<QuickChatsGroup />}
      />

      {/* SSH Connections - Resizable. Hidden on the collapsed Rail. */}
      {!collapsed && (
        <div className={cn('flex shrink-0 flex-col', RAIL_BLOCK_FADE_CLASS)}>
          <SSHResizableSection
            onSSHConnect={onSSHConnect}
            onSelectProfile={onSelectSSHProfile}
            activeProfileId={activeSSHProfileId}
          />
        </div>
      )}

      <OlderChatsGroup />

      <RailDialogs {...dialogs} />
    </div>
  )
}
