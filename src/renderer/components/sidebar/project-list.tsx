import { LayoutGroup, Reorder } from 'framer-motion'
import {
  type Dispatch,
  type MutableRefObject,
  type ReactNode,
  type SetStateAction,
  useMemo
} from 'react'
import { openNewChat } from '@/components/chat/new-chat/open-new-chat'
import { ChevronDown, ChevronRight, FolderPlus } from '@/components/icons'
import { useRailCollapsed } from '@/components/shell/rail/rail-density'
import {
  RailFilterButton,
  RailFilterField,
  RailFilterHitsProvider,
  useRailFilterHits,
  useRailFilterStore
} from '@/components/shell/rail/rail-filter'
import { RAIL_BLOCK_FADE_CLASS } from '@/components/shell/rail/rail-motion'
import {
  combineRailHits,
  railOrderHoldHandlers,
  sortProjects,
  useHeldOrder,
  useProjectActivity,
  useQuickChatShowHits,
  useRailShowHits,
  useRailView
} from '@/components/shell/rail/rail-view'
import { RailTooltip } from '@/components/shell/rail-button'
import { logRailEvent } from '@/components/shell/shell-log'
import { useOpenChatSessionId } from '@/components/shell/use-project-chats'
import { CollapseExpandMotion } from '@/components/ui/collapse-expand-motion'
import { FOCUS_RING_CLASS } from '@/components/ui/panel-styles'
import { cn } from '@/lib/utils'
import { useSettingsModalStore } from '@/stores/settings-modal-store'
import type { Project, ProjectGroup } from '@/types/project'
import { AddProjectMenu } from './add-project-menu'
import { ArchivedProjectItem } from './archived-project-item'
import type { ProjectRowStatus } from './indicators'
import { RailGroupRow } from './rail-group-row'
import { RailProjectItem } from './rail-project-item'
import {
  RAIL_SECTION_BUTTON_CLASS,
  RailSectionHeader,
  railSectionListId,
  useProjectsSectionFold
} from './rail-section-header'
import { RailViewMenu } from './rail-view-menu'
import { RailViewEmpty, ReorderHint, useReorderHint } from './rail-view-parts'
import { useDragLift } from './use-drag-lift'

const INSTANT_LAYOUT = { layout: { duration: 0 } } as const

export interface ProjectListProps {
  projects: Project[]
  activeProjectId: string

  // Groups
  groups: ProjectGroup[]
  visibleGroups: { group: ProjectGroup; projects: Project[] }[]
  activeDragOverGroupId: string | null
  activeDragOverGroupIdRef: MutableRefObject<string | null>
  setActiveDragOverGroupId: Dispatch<SetStateAction<string | null>>
  editingGroupId: string | null
  editGroupName: string
  setEditGroupName: Dispatch<SetStateAction<string>>
  setEditingGroupId: Dispatch<SetStateAction<string | null>>
  renameGroup: (id: string, newName: string) => void
  toggleGroupCollapse: (id: string) => void
  reorderGroups: (groupIds: string[]) => void
  reorderProjectInGroup: (groupId: string, projectIds: string[]) => void
  moveProjectToGroup: (projectId: string, targetGroupId: string | null) => void
  renderGroupContextMenu: (group: ProjectGroup) => React.ReactNode

  // Project rows
  ungroupedActiveProjects: Project[]
  editingId: string | null
  editName: string
  projectStatus: (projectId: string) => ProjectRowStatus
  setEditName: Dispatch<SetStateAction<string>>
  handleSaveRename: (projectId: string) => void
  handleCancelRename: () => void
  /** Right-click on a project or group row (captures the pointer). */
  onRowContextMenu: (e: React.MouseEvent) => void
  renderProjectContextMenu: (project: Project) => React.ReactNode
  openNeedsYou: (projectId: string) => void
  /** Select the project and go to the workspace. */
  openProject: (projectId: string) => void
  /** Select the project without navigating (for the settings shortcut). */
  onReorderProjects: (projectIds: string[]) => void

  // Archived section
  archivedProjects: Project[]
  showArchived: boolean
  setShowArchived: Dispatch<SetStateAction<boolean>>
  renderArchivedProjectContextMenu: (project: Project) => React.ReactNode

  /**
   * Label the grouped rows "Groups" and the ungrouped ones "Projects", each
   * with a `+`. Off when there is no group (the sidebar then keeps its own
   * Projects header above the list).
   */
  railSections?: boolean
  /** Sits in the project scroll, directly under the project rows. */
  trailing?: ReactNode
  onNewProject?: () => void
  onNewGroup?: () => void
  /** Import chats into the open project (the `+` menu); absent hides the item. */
  onImportChats?: () => void
  /** Shown under each project's row, inside its drag item (the Rail's chats). */
  renderProjectContent?: (project: Project, isActive: boolean) => ReactNode
}

export function ProjectList({
  projects,
  activeProjectId,
  groups,
  visibleGroups,
  activeDragOverGroupId,
  activeDragOverGroupIdRef,
  setActiveDragOverGroupId,
  editingGroupId,
  editGroupName,
  setEditGroupName,
  setEditingGroupId,
  renameGroup,
  toggleGroupCollapse,
  reorderGroups,
  reorderProjectInGroup,
  moveProjectToGroup,
  renderGroupContextMenu,
  ungroupedActiveProjects,
  editingId,
  editName,
  projectStatus,
  setEditName,
  handleSaveRename,
  handleCancelRename,
  onRowContextMenu,
  renderProjectContextMenu,
  openNeedsYou,
  openProject,
  onReorderProjects,
  archivedProjects,
  showArchived,
  setShowArchived,
  renderArchivedProjectContextMenu,
  railSections = false,
  trailing,
  onNewProject,
  onNewGroup,
  onImportChats,
  renderProjectContent
}: ProjectListProps): React.JSX.Element {
  // One draggable active-project row, shared by grouped and ungrouped lists.
  // Dropping on a folder header or group container moves the project there.
  // The row also watches git for its diff stat.
  const showSections = railSections
  const collapsed = useRailCollapsed()
  // The lifted row's shadow is a CSS transition keyed off data-dragging:
  // Motion can't interpolate a var() shadow, so whileDrag would snap it.
  // The lift (opaque bg) holds until the row lands, and `relative` lets
  // Reorder's own zIndex apply, so neighbours never show through it.
  const { liftedId, lift, release, settle } = useDragLift()
  const groupLift = useDragLift()
  // Rows slide only during a reorder drag. On a project switch the chat list
  // moves in one frame, so a sliding row would paint over the new chats.
  const layoutTransition =
    liftedId !== null || groupLift.liftedId !== null ? undefined : INSTANT_LAYOUT
  // The inline filter (expanded Rail only) and the view's Show only: the projects they keep,
  // by id (both must keep a chat). While they filter, rows do not drag (a reorder of a
  // filtered list would drop the rest).
  const filterOpen = useRailFilterStore((state) => state.open) && !collapsed
  const textHits = useRailFilterHits(projects, groups, !collapsed)
  const view = useRailView()
  const showHits = useRailShowHits(projects, view.show, useOpenChatSessionId())
  const hits = useMemo(() => combineRailHits(textHits, showHits), [textHits, showHits])
  const filtering = hits !== null
  // A project sort other than Manual orders each group's projects and the ungrouped ones
  // (groups keep their manual order); rows then do not drag either.
  const sorted = view.projectSort !== 'manual'
  const activity = useProjectActivity(projects)
  const reorderHint = useReorderHint(sorted && !filtering)
  const canDrag = !filtering && !sorted
  const keptGroups = (
    hits
      ? visibleGroups.flatMap((entry) => {
          const kept = entry.projects.filter((project) => hits.has(project.id))
          return kept.length > 0 ? [{ ...entry, projects: kept }] : []
        })
      : visibleGroups
  ).map((entry) => ({
    ...entry,
    projects: sortProjects(entry.projects, view.projectSort, activity)
  }))
  const keptUngrouped = sortProjects(
    hits
      ? ungroupedActiveProjects.filter((project) => hits.has(project.id))
      : ungroupedActiveProjects,
    view.projectSort,
    activity
  )
  // While the pointer is on the list, activity does not move a project from under it.
  const heldIds = useHeldOrder(
    [...keptGroups.flatMap((entry) => entry.projects), ...keptUngrouped].map((p) => p.id),
    [view.projectSort, hits === null, groups]
  )
  const heldAt = new Map(heldIds.map((id, at) => [id, at]))
  const byHeld = (list: Project[]): Project[] =>
    sorted ? [...list].sort((a, b) => (heldAt.get(a.id) ?? 0) - (heldAt.get(b.id) ?? 0)) : list
  const shownGroups = keptGroups.map((entry) => ({ ...entry, projects: byHeld(entry.projects) }))
  const shownUngrouped = byHeld(keptUngrouped)
  // Show only matched nothing anywhere (no project's chat, no quick chat): said under the
  // Projects header, in the list's place.
  const quickHits = useQuickChatShowHits(view.show)
  const showEmpty =
    view.show !== 'all' && hits !== null && hits.size === 0 && (quickHits?.size ?? 0) === 0
  // Section folds (the filter and the collapsed Rail hold them open). With no
  // group the sidebar draws the Projects header itself, from the same fold.
  const groupsFold = useProjectsSectionFold(
    'groups',
    shownGroups.flatMap((entry) => entry.projects.map((project) => project.id)),
    shownGroups.length,
    projectStatus,
    openNeedsYou
  )
  const projectsFold = useProjectsSectionFold(
    'projects',
    shownUngrouped.map((project) => project.id),
    shownUngrouped.length,
    projectStatus,
    openNeedsYou
  )
  const groupsOpen = !showSections || groupsFold.open
  const renderProjectRow = (project: Project): React.JSX.Element => {
    return (
      <Reorder.Item
        key={project.id}
        value={project}
        drag={canDrag ? 'y' : false}
        onPointerDown={(event) => reorderHint.start(project.id, event)}
        layout="position"
        transition={layoutTransition}
        data-dragging={liftedId === project.id || undefined}
        // `gap-px`: the project's chats sit 1px under its row.
        className="relative flex list-none flex-col gap-px rounded-lg transition-shadow duration-[110ms] ease-out motion-reduce:transition-none data-[dragging]:bg-sidebar data-[dragging]:shadow-md data-[dragging]:duration-150"
        whileDrag={{
          scale: 1.02,
          pointerEvents: 'none'
        }}
        onDragStart={() => lift(project.id)}
        onDrag={(_event, info) => {
          const element = document.elementFromPoint(info.point.x, info.point.y)
          const container = element?.closest('[data-group-container-id]')
          const folderHeader = element?.closest('[data-group-id]')
          const groupId =
            container?.getAttribute('data-group-container-id') ||
            folderHeader?.getAttribute('data-group-id') ||
            null
          if (groupId !== activeDragOverGroupId) {
            setActiveDragOverGroupId(groupId)
            activeDragOverGroupIdRef.current = groupId
          }
        }}
        onDragEnd={() => {
          const targetGroupId = activeDragOverGroupIdRef.current
          if (targetGroupId) {
            const nextGroupId = targetGroupId === 'root' ? null : targetGroupId
            const currentGroup = groups.find((g) => g.projectIds.includes(project.id))
            const currentGroupId = currentGroup?.id ?? null
            if (nextGroupId !== currentGroupId) {
              // The row changes lists, so its snap-back (and settle) never runs.
              settle(project.id)
              moveProjectToGroup(project.id, nextGroupId)
            }
          }
          setActiveDragOverGroupId(null)
          activeDragOverGroupIdRef.current = null
          release(project.id)
        }}
        onDragTransitionEnd={() => settle(project.id)}
      >
        <RailProjectItem
          project={project}
          isActive={project.id === activeProjectId}
          isEditing={editingId === project.id}
          editName={editName}
          status={projectStatus(project.id)}
          onOpenNeedsYou={() => openNeedsYou(project.id)}
          onClick={() => openProject(project.id)}
          onNewChat={() => {
            logRailEvent(`new chat in project ${project.id}`)
            // Open the project first: its panes are the ones the chat goes to.
            openProject(project.id)
            requestAnimationFrame(
              () => void openNewChat({ projectId: project.id, reason: 'project-row' })
            )
          }}
          onContextMenu={onRowContextMenu}
          renderContextMenu={renderProjectContextMenu}
          onEditNameChange={setEditName}
          onSaveRename={() => handleSaveRename(project.id)}
          onCancelRename={handleCancelRename}
          onSettingsClick={() =>
            useSettingsModalStore.getState().openProject(undefined, project.id)
          }
        />
        {renderProjectContent?.(project, project.id === activeProjectId)}
        {reorderHint.hintId === project.id && <ReorderHint />}
      </Reorder.Item>
    )
  }

  return (
    <div
      className={cn('flex-1 overflow-y-auto px-2 pt-0.5 pb-1', collapsed && 'scrollbar-hide')}
      data-group-id="root"
      data-rail-rows
      {...railOrderHoldHandlers}
    >
      {projects.length === 0 ? (
        collapsed ? null : (
          <div
            className={cn(
              'flex flex-col items-center justify-center p-6 text-center opacity-60',
              RAIL_BLOCK_FADE_CLASS
            )}
          >
            <p className="text-sm text-muted-foreground">No projects yet</p>
            <p className="text-xs text-muted-foreground mt-1">
              Create your first project to get started
            </p>
          </div>
        )
      ) : (
        <div data-testid="active-projects-container">
          {filterOpen && (
            <RailFilterField matches={view.show === 'all' && hits ? hits.size : null} />
          )}
          <RailFilterHitsProvider value={hits}>
            {/* LayoutGroup keeps Reorder layout measurements in sync when an item's
          own height changes (e.g. expanding/collapsing a project's chat list via the
          chevron). Without it, the group caches stale item boxes after a
          height change and drag-to-reorder stops working. */}
            <LayoutGroup>
              {showSections && (!filtering || shownGroups.length > 0) && (
                <RailSectionHeader label="Groups" fold={groupsFold}>
                  <RailTooltip label="New group">
                    <button
                      type="button"
                      onClick={onNewGroup}
                      className={RAIL_SECTION_BUTTON_CLASS}
                      aria-label="New group"
                      data-testid="rail-new-group"
                    >
                      <FolderPlus size={14} />
                    </button>
                  </RailTooltip>
                </RailSectionHeader>
              )}

              {/* Grouped Projects */}
              <div id={railSectionListId('groups')}>
                <CollapseExpandMotion open={groupsOpen} clipOnlyWhileMoving>
                  <Reorder.Group
                    axis="y"
                    values={shownGroups}
                    onReorder={(reordered) => {
                      reorderGroups(reordered.map((gp) => gp.group.id))
                    }}
                    className="flex flex-col gap-px"
                    data-testid="grouped-projects-container"
                  >
                    {shownGroups.map((groupEntry) => {
                      const { group, projects: gpProjects } = groupEntry
                      // A group the filter keeps shows its projects, whatever its saved fold.
                      const isCollapsed = filtering ? false : group.isCollapsed
                      return (
                        <Reorder.Item
                          key={group.id}
                          value={groupEntry}
                          drag={canDrag ? 'y' : false}
                          onPointerDown={(event) => reorderHint.start(`group:${group.id}`, event)}
                          layout="position"
                          transition={layoutTransition}
                          onDragStart={() => groupLift.lift(group.id)}
                          onDragEnd={() => groupLift.release(group.id)}
                          onDragTransitionEnd={() => groupLift.settle(group.id)}
                          className="relative list-none"
                        >
                          {reorderHint.hintId === `group:${group.id}` && <ReorderHint />}
                          <div
                            className={cn(
                              'flex flex-col gap-px',
                              // Rail: an expanded group and its projects share one
                              // soft surface; the rows keep the shared icon column.
                              !isCollapsed && '-mx-1 rounded-lg bg-foreground/[0.03] px-1 pb-1'
                            )}
                            data-testid={`rail-group-${group.id}`}
                          >
                            {/* Folder Header */}
                            <RailGroupRow
                              group={group}
                              isCollapsed={Boolean(isCollapsed)}
                              isDragOver={activeDragOverGroupId === group.id}
                              isEditing={editingGroupId === group.id}
                              editName={editGroupName}
                              onEditNameChange={setEditGroupName}
                              onCommitRename={() => {
                                if (editGroupName.trim()) {
                                  renameGroup(group.id, editGroupName.trim())
                                }
                                setEditingGroupId(null)
                              }}
                              onCancelRename={() => setEditingGroupId(null)}
                              // Held open by the filter: a press would save a fold
                              // that shows only once the filter clears.
                              onToggle={() => {
                                if (!filtering) toggleGroupCollapse(group.id)
                              }}
                              onContextMenu={onRowContextMenu}
                              menu={renderGroupContextMenu(group)}
                            />

                            {/* Projects in Group */}
                            <CollapseExpandMotion open={!isCollapsed && gpProjects.length > 0}>
                              <Reorder.Group
                                axis="y"
                                values={gpProjects}
                                onReorder={(reordered) => {
                                  reorderProjectInGroup(
                                    group.id,
                                    reordered.map((p) => p.id)
                                  )
                                }}
                                className="flex flex-col gap-px"
                                data-group-container-id={group.id}
                              >
                                {gpProjects.map(renderProjectRow)}
                              </Reorder.Group>
                            </CollapseExpandMotion>
                          </div>
                        </Reorder.Item>
                      )
                    })}
                  </Reorder.Group>
                </CollapseExpandMotion>
              </div>

              {/* Ungrouped Projects. The header stays even when every project is
                grouped: its + is how the next project gets added. */}
              {showSections && (
                <RailSectionHeader label="Projects" className="mt-1" fold={projectsFold}>
                  <RailFilterButton className={RAIL_SECTION_BUTTON_CLASS} />
                  <RailViewMenu buttonClassName={RAIL_SECTION_BUTTON_CLASS} />
                  <AddProjectMenu
                    onNewProject={() => onNewProject?.()}
                    onNewGroup={() => onNewGroup?.()}
                    onImportChats={onImportChats}
                    buttonClassName={RAIL_SECTION_BUTTON_CLASS}
                  />
                </RailSectionHeader>
              )}
              {showEmpty && view.show !== 'all' && !collapsed && <RailViewEmpty show={view.show} />}
              <div id={railSectionListId('projects')}>
                <CollapseExpandMotion
                  open={projectsFold.open && shownUngrouped.length > 0}
                  clipOnlyWhileMoving
                >
                  <Reorder.Group
                    axis="y"
                    values={shownUngrouped}
                    onReorder={(reordered) => {
                      onReorderProjects(reordered.map((p) => p.id))
                    }}
                    className="flex flex-col gap-px"
                    data-testid="ungrouped-projects-container"
                  >
                    {shownUngrouped.map(renderProjectRow)}
                  </Reorder.Group>
                </CollapseExpandMotion>
              </div>
            </LayoutGroup>
          </RailFilterHitsProvider>

          {/* Archived Projects Section (not on the collapsed Rail, nor while filtering) */}
          {!collapsed && !filtering && archivedProjects.length > 0 && (
            <div
              className={cn('mt-2 flex flex-col gap-0.5 whitespace-nowrap', RAIL_BLOCK_FADE_CLASS)}
            >
              <button
                onClick={() => setShowArchived(!showArchived)}
                className={`label-panel flex h-8 w-full items-center gap-1.5 rounded-md pl-1 pr-1.5 transition-colors duration-150 ease-out hover:bg-foreground/[0.03] hover:text-foreground focus-visible:ring-inset disabled:cursor-default disabled:hover:bg-transparent ${FOCUS_RING_CLASS}`}
                aria-expanded={showArchived}
                aria-label={`Archived projects (${archivedProjects.length})`}
              >
                <span className="inline-flex size-4 shrink-0 items-center justify-center text-muted-foreground/70">
                  {showArchived ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                </span>
                Archived ({archivedProjects.length})
              </button>
              {showArchived &&
                archivedProjects.map((project) => (
                  <ArchivedProjectItem
                    key={project.id}
                    project={project}
                    status={projectStatus(project.id)}
                    onOpenNeedsYou={() => openNeedsYou(project.id)}
                    onClick={() => openProject(project.id)}
                    onContextMenu={onRowContextMenu}
                    renderContextMenu={renderArchivedProjectContextMenu}
                  />
                ))}
            </div>
          )}
        </div>
      )}
      {trailing}
    </div>
  )
}
