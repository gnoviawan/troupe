import { useState } from 'react'
import { isProjectExpanded, ownEntry } from '@/lib/sidebar-layout'
import { useActiveProjectId } from '@/stores/project-store'
import { useProjectChatsHidden, useShellLayoutStore } from '@/stores/shell-layout-store'
import { dispatchSidebarOp, useSidebarLayout } from '@/stores/sidebar-layout-store'
import { logRailEvent } from '../shell-log'

/**
 * Rail folds from the shared sidebar layout (issue #2957). While the record
 * is not read (or cannot be), each one falls back to this device's own state,
 * as the Rail kept it before: `chatsHiddenByProject` and a local Show more.
 */

/** The `sections` key of a project's Show more. */
export const projectChatsSection = (projectId: string): string => `project:${projectId}`

/**
 * Whether a project's chats show: a fold the user set, else focus mode (only
 * the open project's), else every project's.
 */
export function useProjectChatsExpanded(projectId: string): boolean {
  const layout = useSidebarLayout()
  const activeProjectId = useActiveProjectId()
  const hiddenHere = useProjectChatsHidden(projectId)
  return layout ? isProjectExpanded(layout, projectId, activeProjectId) : !hiddenHere
}

/**
 * Fold or unfold one project's chats. `foldProjects` gives a project with no
 * entry one in the same write, so the fold holds.
 */
export function setProjectChatsExpanded(projectId: string, expanded: boolean): void {
  logRailEvent(`${expanded ? 'expand' : 'collapse'} chats ${projectId}`)
  if (dispatchSidebarOp({ op: 'foldProjects', ids: [projectId], collapsed: !expanded })) return
  useShellLayoutStore.getState().setProjectChatsHidden(projectId, !expanded)
}

/** Collapse all (`true`) or Expand all (`false`) of these projects' chats. */
export function foldAllProjects(projectIds: string[], collapsed: boolean): void {
  logRailEvent(`${collapsed ? 'collapse' : 'expand'} all chats (${projectIds.length} projects)`)
  dispatchSidebarOp({ op: 'foldProjects', ids: projectIds, collapsed })
}

/** Turn focus mode on (dropping every fold) or off. */
export function setFocusMode(on: boolean): void {
  logRailEvent(`focus mode ${on ? 'on' : 'off'}`)
  dispatchSidebarOp({ op: 'setFocusMode', on })
}

/**
 * A chat list's Show more: kept in the shared layout under `section`, or on
 * this mount only when there is no section (the peek) or no layout yet. A
 * record that never set it keeps this mount's choice (Show more pressed
 * before the record was read stays pressed).
 */
export function useShowAllChats(section: string | undefined): [boolean, (next: boolean) => void] {
  const layout = useSidebarLayout()
  const [local, setLocal] = useState(false)
  const shared = section && layout ? ownEntry(layout.sections, section)?.showAll : undefined
  const set = (next: boolean): void => {
    if (section && dispatchSidebarOp({ op: 'setShowAll', section, showAll: next })) return
    setLocal(next)
  }
  return [shared ?? local, set]
}

/** The `sections` key of a project's Archived shelf. */
export const archivedSection = (projectId: string): string => `archived:${projectId}`

/**
 * Whether a project's Archived shelf is open: shut unless the user opened it
 * (`collapsed: false` in the shared layout), and kept for every device.
 */
export function useArchivedShelfOpen(projectId: string): [boolean, () => void] {
  const layout = useSidebarLayout()
  const section = archivedSection(projectId)
  const open = layout ? ownEntry(layout.sections, section)?.collapsed === false : false
  const toggle = (): void => {
    logRailEvent(`${open ? 'close' : 'open'} archived chats ${projectId}`)
    dispatchSidebarOp({ op: 'setCollapsed', target: 'section', id: section, collapsed: open })
  }
  return [open, toggle]
}
