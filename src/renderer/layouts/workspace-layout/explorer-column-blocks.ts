import type { SSHWorkspaceState } from '@/layouts/workspace-layout/use-ssh-workspace'
import type { Project } from '@/types/project'

/**
 * Whether the right panel shows its project body (`SidePanelColumn`).
 */
function showsFileColumn({
  isExplorerVisible,
  activeProject,
  workspaceOpen,
  hasSidePanel,
  quickPanel
}: {
  isExplorerVisible: boolean
  activeProject: Project | undefined
  workspaceOpen: boolean
  hasSidePanel: boolean
  quickPanel: boolean
}): boolean {
  return Boolean(
    isExplorerVisible && (activeProject?.path || quickPanel) && !(hasSidePanel && workspaceOpen)
  )
}

/**
 * Which blocks the Side panel column shows. Both `false` means the column is
 * gone and the main card sits next to the Rail.
 */
export function getExplorerColumnBlocks({
  isExplorerVisible,
  activeProject,
  ssh,
  hasSidePanel,
  quickPanel = false
}: {
  isExplorerVisible: boolean
  activeProject: Project | undefined
  ssh: SSHWorkspaceState
  hasSidePanel: boolean
  /** The body is a quick chat's Notes, which needs no project folder. */
  quickPanel?: boolean
}): { showFileColumn: boolean; sftpSession: SSHWorkspaceState['activeSSHSession'] | null } {
  const { workspaceOpen, activeSSHSession } = ssh
  const showFileColumn = showsFileColumn({
    isExplorerVisible,
    activeProject,
    workspaceOpen,
    hasSidePanel,
    quickPanel
  })
  // Remote files of the active, connected session tab.
  const sftpSession =
    workspaceOpen && isExplorerVisible && activeSSHSession?.status === 'connected'
      ? activeSSHSession
      : null
  return { showFileColumn, sftpSession }
}
