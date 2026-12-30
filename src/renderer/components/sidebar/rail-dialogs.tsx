import type { ReactNode } from 'react'
import type { Project, ProjectColor, ProjectGroup } from '@/types/project'
import { ColorPickerPopover } from '../ColorPickerPopover'
import { ConfirmDialog } from '../ConfirmDialog'
import { NewGroupModal } from '../NewGroupModal'
import { NewWorktreeModal } from '../NewWorktreeModal'
import type { ColorPickerState } from './types'

export interface RailDialogsProps {
  groupDeleteConfirm: {
    group: ProjectGroup
    deleteProjects: boolean
    /** The group's projects by name, so a swap for another one (the same count) shows too. */
    projectNames: string[]
  } | null
  onConfirmDeleteGroup: () => void
  onCancelDeleteGroup: () => void
  colorPicker: ColorPickerState | null
  colorPickerTarget: Project | ProjectGroup | undefined
  onSelectColor: (color: ProjectColor) => void
  onCloseColorPicker: () => void
  deleteTarget: Project | null
  onConfirmDelete: () => void
  onCancelDelete: () => void
  worktreeProjectId: string | null
  onCloseWorktree: () => void
  importChatsDialog: ReactNode
  newGroupOpen: boolean
  onCloseNewGroup: () => void
  onSubmitNewGroup: (name: string) => void
}

/** The Projects section's dialogs, each open while its target is set. */
export function RailDialogs({
  groupDeleteConfirm,
  onConfirmDeleteGroup,
  onCancelDeleteGroup,
  colorPicker,
  colorPickerTarget,
  onSelectColor,
  onCloseColorPicker,
  deleteTarget,
  onConfirmDelete,
  onCancelDelete,
  worktreeProjectId,
  onCloseWorktree,
  importChatsDialog,
  newGroupOpen,
  onCloseNewGroup,
  onSubmitNewGroup
}: RailDialogsProps): React.JSX.Element {
  return (
    <>
      {/* Group Delete Confirmation Dialog */}
      <ConfirmDialog
        isOpen={groupDeleteConfirm !== null}
        title="Delete group folder"
        message={
          groupDeleteConfirm?.deleteProjects
            ? `Delete the group folder "${groupDeleteConfirm.group.name}" and ${groupProjectsPhrase(groupDeleteConfirm.projectNames)}? This action cannot be undone.`
            : `Delete the group folder "${groupDeleteConfirm?.group.name ?? ''}"? Projects inside this group will be moved to the root folder list.`
        }
        confirmLabel="Delete"
        cancelLabel="Cancel"
        variant="danger"
        onConfirm={onConfirmDeleteGroup}
        onCancel={onCancelDeleteGroup}
      />

      {/* Color Picker Popover */}
      {colorPicker && colorPickerTarget && (
        <ColorPickerPopover
          x={colorPicker.x}
          y={colorPicker.y}
          currentColor={colorPickerTarget.color || 'blue'}
          onSelectColor={onSelectColor}
          onClose={onCloseColorPicker}
        />
      )}

      {/* Delete Confirmation Dialog */}
      <ConfirmDialog
        isOpen={deleteTarget !== null}
        title="Delete project"
        message={`Delete "${deleteTarget?.name ?? ''}"? This action cannot be undone.`}
        confirmLabel="Delete"
        cancelLabel="Cancel"
        variant="danger"
        onConfirm={onConfirmDelete}
        onCancel={onCancelDelete}
      />

      {/* New Worktree Modal */}
      <NewWorktreeModal
        isOpen={worktreeProjectId !== null}
        onClose={onCloseWorktree}
        projectId={worktreeProjectId ?? ''}
      />

      {importChatsDialog}

      {/* New Group Modal */}
      <NewGroupModal isOpen={newGroupOpen} onClose={onCloseNewGroup} onSubmit={onSubmitNewGroup} />
    </>
  )
}

/** "its project Alpha", "its 2 projects (Alpha, Beta)", or "no projects" (Rune: `group_projects_phrase`). */
export function groupProjectsPhrase(names: readonly string[]): string {
  if (names.length === 0) return 'no projects'
  if (names.length === 1) return `its project ${names[0]}`
  return `its ${names.length} projects (${names.join(', ')})`
}
