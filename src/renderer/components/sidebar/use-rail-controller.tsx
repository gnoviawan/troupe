import type { DetectedShells } from '@shared/types/ipc.types'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { toast } from 'sonner'
import { shellApi } from '@/lib/api'
import { pickFolderAsProject } from '@/lib/project-folder'
import { useProjectActions, useProjectStore } from '@/stores/project-store'
import type { Project, ProjectColor, ProjectGroup } from '@/types/project'
import { useOpenRailWorktreeSwitcher } from '../shell/rail/worktree-switcher'
import { GroupContextMenuContent } from './group-context-menu'
import {
  ArchivedProjectContextMenuContent,
  ProjectContextMenuContent
} from './project-context-menu'
import type { ProjectListProps } from './project-list'
import type { RailDialogsProps } from './rail-dialogs'
import { layoutRailProjects } from './rail-project-order'
import type { ColorPickerState, ProjectSidebarProps } from './types'
import { useProjectRail } from './use-project-rail'
import { useRailImportChats } from './use-rail-import-chats'

/** The Projects header's `+` menu actions. */
export interface RailHeaderActions {
  onNewProject: () => void
  onNewGroup: () => void
  onImportChats?: () => void
}

export interface RailController {
  /**
   * With groups, "Groups" and "Projects" headers sit inside the list, so the
   * sidebar's own Projects header steps aside.
   */
  railSections: boolean
  header: RailHeaderActions
  /** Everything `ProjectList` takes except the Rail's slots. */
  list: Omit<ProjectListProps, 'renderProjectContent' | 'trailing'>
  dialogs: RailDialogsProps
}

/**
 * The Projects section's state and handlers: inline rename, group edits, the
 * drag-over group, the archived toggle, and the targets of its dialogs. The
 * `ProjectSidebar` view only lays these out.
 */
/** A group's projects by name, in its order (gone ones left out). */
function projectNamesOf(group: ProjectGroup): string[] {
  const { projects } = useProjectStore.getState()
  return group.projectIds.flatMap((id) => {
    const project = projects.find((p) => p.id === id)
    return project ? [project.name] : []
  })
}

export function useRailController({
  projects,
  activeProjectId,
  onSelectProject,
  onNewProject,
  onUpdateProject,
  onDeleteProject,
  onArchiveProject,
  onRestoreProject,
  onReorderProjects
}: ProjectSidebarProps): RailController {
  const {
    addGroup,
    removeGroup,
    renameGroup,
    toggleGroupCollapse,
    moveProjectToGroup,
    reorderGroups,
    reorderProjectInGroup,
    updateGroup
  } = useProjectActions()
  const storeGroups = useProjectStore((state) => state.groups)
  const groups = useMemo(() => storeGroups ?? [], [storeGroups])

  // Show archived toggle state
  const [showArchived, setShowArchived] = useState(false)

  // Group management states
  const [editingGroupId, setEditingGroupId] = useState<string | null>(null)
  const [editGroupName, setEditGroupName] = useState('')
  // Open when non-null; `projectIdToMove` moves that project into the new group.
  const [newGroupModal, setNewGroupModal] = useState<{ projectIdToMove?: string } | null>(null)
  const [groupDeleteConfirm, setGroupDeleteConfirm] = useState<{
    group: ProjectGroup
    deleteProjects: boolean
    projectNames: string[]
  } | null>(null)

  // Last right-click coordinates, captured so the `ColorPickerPopover` (a
  // Popover, not a Radix context menu) can open near the pointer after a
  // "Change Color" menu item is selected. The Radix `<ContextMenuTrigger>`
  // wrapping each row owns menu open/positioning.
  const contextMenuPosRef = useRef({ x: 0, y: 0 })

  const [activeDragOverGroupId, setActiveDragOverGroupId] = useState<string | null>(null)
  const activeDragOverGroupIdRef = useRef<string | null>(null)

  // Inline editing state
  const [editingId, setEditingId] = useState<string | null>(null)
  const [editName, setEditName] = useState('')

  // Dialog targets: each dialog is open while its target is non-null.
  const [colorPicker, setColorPicker] = useState<ColorPickerState | null>(null)
  const [deleteTarget, setDeleteTarget] = useState<Project | null>(null)
  const [worktreeProjectId, setWorktreeProjectId] = useState<string | null>(null)
  const openWorktreeSwitcher = useOpenRailWorktreeSwitcher()

  // Import chats (the `+` menu) into the open project's working copy.
  const { onImportChats, dialog: importChatsDialog } = useRailImportChats(projects, activeProjectId)

  const handleOpenColorPicker = useCallback(
    (targetId: string, targetType: 'project' | 'group'): void => {
      setColorPicker({ ...contextMenuPosRef.current, targetId, targetType })
    },
    []
  )

  const closeColorPicker = useCallback((): void => {
    setColorPicker(null)
  }, [])

  const handleColorChange = useCallback(
    (color: ProjectColor): void => {
      if (!colorPicker) return
      if (colorPicker.targetType === 'project') {
        onUpdateProject(colorPicker.targetId, { color })
      } else {
        updateGroup(colorPicker.targetId, { color })
      }
    },
    [colorPicker, onUpdateProject, updateGroup]
  )

  // Available shells state
  const [availableShells, setAvailableShells] = useState<DetectedShells | null>(null)

  // Fetch available shells on mount
  useEffect(() => {
    const fetchShells = async () => {
      try {
        const result = await shellApi.getAvailableShells()
        if (result.success) {
          setAvailableShells(result.data)
        }
      } catch {
        // Ignore errors
      }
    }
    void fetchShells()
  }, [])

  const {
    status: projectStatus,
    openProject,
    openNeedsYou
  } = useProjectRail({ activeProjectId, onSelectProject })
  const handleCreateGroupSubmit = useCallback(
    (name: string) => {
      const newGroupId = addGroup(name)
      if (newGroupModal?.projectIdToMove) {
        moveProjectToGroup(newGroupModal.projectIdToMove, newGroupId)
      }
    },
    [addGroup, moveProjectToGroup, newGroupModal]
  )

  const handleAddNewProjectToGroup = useCallback(
    async (groupId: string) => {
      try {
        const result = await pickFolderAsProject()
        if (result.kind === 'cancelled' || result.kind === 'restore-failed') return
        if (!useProjectStore.getState().groups.some((g) => g.id === groupId)) {
          // Another device deleted the group while the folder picker was open.
          toast.error('Group not found', {
            description:
              result.kind === 'added'
                ? `Created project "${result.project.name}", but its group is gone. Move it to another group.`
                : `"${result.project.name}" stays where it is: its group is gone.`
          })
          return
        }
        moveProjectToGroup(result.project.id, groupId)
        toast(
          result.kind === 'added' ? 'Project created' : 'Project moved',
          result.kind === 'added'
            ? { description: `Created project "${result.project.name}" and added to group.` }
            : {
                description: `"${result.project.name}" was already a project. Moved it to the group.`
              }
        )
      } catch (err) {
        console.error('Failed to create project:', err)
        toast.error('Error', {
          description: `Failed to create project from folder: ${err instanceof Error ? err.message : String(err)}`
        })
      }
    },
    [moveProjectToGroup]
  )

  // Shared by project and group rows.
  const handleRowContextMenu = useCallback((e: React.MouseEvent): void => {
    // F1: no preventDefault() — Radix's `<ContextMenuTrigger asChild>` composes
    // this handler ahead of its own handleOpen (checkForDefaultPrevented: true);
    // a preventDefault here would make Radix skip opening the menu. Radix's
    // own handleContextMenu already suppresses the native menu.
    e.stopPropagation()
    // Capture the pointer for the ColorPickerPopover.
    contextMenuPosRef.current = { x: e.clientX, y: e.clientY }
  }, [])

  const handleStartRenameGroup = useCallback((group: ProjectGroup): void => {
    setEditingGroupId(group.id)
    setEditGroupName(group.name)
  }, [])

  const handleConfirmDeleteGroup = useCallback(
    (group: ProjectGroup, deleteProjects: boolean): void => {
      setGroupDeleteConfirm({ group, deleteProjects, projectNames: projectNamesOf(group) })
    },
    []
  )

  const handleDeleteGroup = useCallback((): void => {
    if (groupDeleteConfirm) {
      const { group, deleteProjects } = groupDeleteConfirm
      const now = useProjectStore.getState().groups.find((g) => g.id === group.id)
      // Compared id by id: ids are any text, so a joined string could match two different lists.
      const same =
        now !== undefined &&
        now.projectIds.length === group.projectIds.length &&
        now.projectIds.every((id, index) => id === group.projectIds[index])
      if (deleteProjects && now && !same) {
        // Another device changed the group while its delete was open: show its projects now
        // and ask again.
        setGroupDeleteConfirm({ group: now, deleteProjects, projectNames: projectNamesOf(now) })
        return
      }
      removeGroup(group.id, deleteProjects)
    }
    setGroupDeleteConfirm(null)
  }, [groupDeleteConfirm, removeGroup])

  // Split active and archived projects
  const activeProjects = useMemo(() => projects.filter((p) => !p.isArchived), [projects])
  const archivedProjects = useMemo(() => projects.filter((p) => p.isArchived), [projects])

  const renderGroupContextMenu = useCallback(
    (group: ProjectGroup): React.ReactNode => (
      <GroupContextMenuContent
        group={group}
        activeProjects={activeProjects}
        onStartRename={handleStartRenameGroup}
        onOpenColorPicker={handleOpenColorPicker}
        moveProjectToGroup={moveProjectToGroup}
        onImportProject={(groupId) => void handleAddNewProjectToGroup(groupId)}
        onConfirmDelete={handleConfirmDeleteGroup}
      />
    ),
    [
      activeProjects,
      handleStartRenameGroup,
      handleOpenColorPicker,
      moveProjectToGroup,
      handleAddNewProjectToGroup,
      handleConfirmDeleteGroup
    ]
  )

  const handleStartRename = useCallback((project: Project): void => {
    setEditingId(project.id)
    setEditName(project.name)
  }, [])

  const handleSaveRename = useCallback(
    (projectId: string): void => {
      if (editName.trim()) {
        onUpdateProject(projectId, { name: editName.trim() })
      }
      setEditingId(null)
      setEditName('')
    },
    [editName, onUpdateProject]
  )

  const handleCancelRename = useCallback((): void => {
    setEditingId(null)
    setEditName('')
  }, [])

  const handleDelete = useCallback((): void => {
    if (deleteTarget) {
      onDeleteProject(deleteTarget.id)
    }
    setDeleteTarget(null)
  }, [deleteTarget, onDeleteProject])

  const renderProjectContextMenu = useCallback(
    (project: Project): React.ReactNode => (
      <ProjectContextMenuContent
        project={project}
        groups={groups}
        availableShells={availableShells}
        onStartRename={handleStartRename}
        onOpenColorPicker={handleOpenColorPicker}
        onUpdateProject={onUpdateProject}
        moveProjectToGroup={moveProjectToGroup}
        onCreateGroupForProject={(projectId) => setNewGroupModal({ projectIdToMove: projectId })}
        onNewWorktree={setWorktreeProjectId}
        onSwitchWorktree={openWorktreeSwitcher}
        onArchiveProject={onArchiveProject}
        onConfirmDelete={setDeleteTarget}
      />
    ),
    [
      availableShells,
      handleStartRename,
      handleOpenColorPicker,
      onUpdateProject,
      onArchiveProject,
      groups,
      moveProjectToGroup,
      openWorktreeSwitcher
    ]
  )

  const renderArchivedProjectContextMenu = useCallback(
    (project: Project): React.ReactNode => (
      <ArchivedProjectContextMenuContent
        project={project}
        onRestoreProject={onRestoreProject}
        onConfirmDelete={setDeleteTarget}
      />
    ),
    [onRestoreProject]
  )

  const colorPickerTarget =
    colorPicker?.targetType === 'project'
      ? projects.find((p) => p.id === colorPicker.targetId)
      : groups.find((g) => g.id === colorPicker?.targetId)

  // Groups in group order, then the ungrouped projects (both Rail densities).
  const { groups: visibleGroups, ungrouped: ungroupedActiveProjects } = useMemo(
    () => layoutRailProjects(projects, groups),
    [projects, groups]
  )

  // With groups, "Groups" and "Projects" headers sit inside the list, so the
  // sidebar's own Projects header steps aside. With no group (or nothing to
  // list) it stays, and so does its + menu, the path to the first group.
  const railSections = visibleGroups.length > 0 && projects.length > 0

  const onNewGroup = (): void => setNewGroupModal({})

  return {
    railSections,
    header: { onNewProject, onNewGroup, onImportChats },
    list: {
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
      onRowContextMenu: handleRowContextMenu,
      renderProjectContextMenu,
      openNeedsYou,
      openProject,
      onReorderProjects,
      archivedProjects,
      showArchived,
      setShowArchived,
      renderArchivedProjectContextMenu,
      railSections,
      onNewProject,
      onNewGroup,
      onImportChats
    },
    dialogs: {
      groupDeleteConfirm,
      onConfirmDeleteGroup: handleDeleteGroup,
      onCancelDeleteGroup: () => setGroupDeleteConfirm(null),
      colorPicker,
      colorPickerTarget,
      onSelectColor: handleColorChange,
      onCloseColorPicker: closeColorPicker,
      deleteTarget,
      onConfirmDelete: handleDelete,
      onCancelDelete: () => setDeleteTarget(null),
      worktreeProjectId,
      onCloseWorktree: () => setWorktreeProjectId(null),
      importChatsDialog,
      newGroupOpen: newGroupModal !== null,
      onCloseNewGroup: () => setNewGroupModal(null),
      onSubmitNewGroup: handleCreateGroupSubmit
    }
  }
}
