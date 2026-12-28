import { UNASSIGNED_PROJECT_ID } from '@shared/types/web-projects.types'
import { logFrontendError } from '@/lib/log-api'
import { useProjectStore } from '@/stores/project-store'
import { useQuickChatStore } from '@/stores/quick-chat-store'
import { type ShellLastColumnTab, useShellLayoutStore } from '@/stores/shell-layout-store'
import { useSSHStore } from '@/stores/ssh-store'

/** Frames to wait for the tool strip button to mount. */
const FOCUS_FRAMES = 10

/** DOM id of a tool strip view button (`ShellToolStrip`). */
export function toolStripButtonId(tab: ShellLastColumnTab): string {
  return `tool-strip-${tab}`
}

/** Focuses the tool strip button for `tab` once it is in the document. */
function focusStripButton(tab: ShellLastColumnTab): void {
  let frames = 0
  const attempt = (): void => {
    const el = document.getElementById(toolStripButtonId(tab))
    if (el) el.focus()
    else if (++frames < FOCUS_FRAMES) requestAnimationFrame(attempt)
  }
  attempt()
}

/**
 * Shows Changes in the right panel for the chat's working copy and moves
 * focus to the tool strip Changes button. Used by "Review changes" in the chat.
 */
export function openChangesTab(projectId: string, cwd: string): void {
  // The SSH workspace replaces the project view, so leave it first.
  useSSHStore.getState().selectProfile(null)
  const layout = useShellLayoutStore.getState()
  layout.setWorktreePick(projectId, cwd)
  layout.setLastColumnTab(projectId, 'changes')
  layout.setSidePanelVisible(true)
  void logFrontendError({
    level: 'info',
    message: `openChangesTab: show Changes in the right panel for project ${projectId}`,
    source: 'column-tab-focus'
  })
  focusStripButton('changes')
}

/**
 * Shows Notes in the right panel. Save to Notes keeps focus in the chat
 * (`focus: false`); other callers move it to the tool strip Notes button.
 */
export function openNotesTab(projectId: string, { focus = true }: { focus?: boolean } = {}): void {
  useSSHStore.getState().selectProfile(null)
  const layout = useShellLayoutStore.getState()
  layout.setLastColumnTab(projectId, 'notes')
  layout.setSidePanelVisible(true)
  void logFrontendError({
    level: 'info',
    message: `openNotesTab: show Notes in the right panel for project ${projectId}`,
    source: 'column-tab-focus'
  })
  if (focus) focusStripButton('notes')
}

/**
 * What the right panel's view is remembered under while a quick chat shows:
 * the active project, else the unassigned sentinel (no project yet).
 */
export function quickPanelKey(activeProjectId: string | undefined): string {
  return activeProjectId || UNASSIGNED_PROJECT_ID
}

/** Shows Notes beside the open quick chat, keeping focus where it is. */
export function openQuickNotesTab(): void {
  const { projects, activeProjectId } = useProjectStore.getState()
  openNotesTab(quickPanelKey(projects.find((p) => p.id === activeProjectId)?.id), { focus: false })
}

/**
 * The side panel shortcut in a quick chat. Notes is the only view there, so
 * when another view is remembered the panel is not on screen, and the shortcut
 * shows Notes. `false` when the caller should flip the panel's visibility.
 */
export function revealQuickNotes(): boolean {
  if (useQuickChatStore.getState().view.mode !== 'chat') return false
  const { projects, activeProjectId } = useProjectStore.getState()
  const key = quickPanelKey(projects.find((p) => p.id === activeProjectId)?.id)
  if (useShellLayoutStore.getState().lastColumnTabByProject[key] === 'notes') return false
  openQuickNotesTab()
  return true
}
