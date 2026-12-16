import { useState } from 'react'
import { isProjectExpanded, ownEntry } from '@/lib/sidebar-layout'
import { useActiveProjectId } from '@/stores/project-store'
import { useProjectChatsHidden, useShellLayoutStore } from '@/stores/shell-layout-store'
import {
  dispatchSidebarOp,
  useSidebarLayout,
  useSidebarLayoutStore
} from '@/stores/sidebar-layout-store'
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

/** A project the layout has no entry for gets one first, or its fold would not hold. */
function ensurePlaced(projectIds: string[]): void {
  const layout = useSidebarLayoutStore.getState().layout
  const missing = projectIds.filter((id) => !layout?.projects[id])
  if (missing.length > 0) dispatchSidebarOp({ op: 'placeProjects', ids: missing })
}

/** Fold or unfold one project's chats. */
export function setProjectChatsExpanded(projectId: string, expanded: boolean): void {
  logRailEvent(`${expanded ? 'expand' : 'collapse'} chats ${projectId}`)
  if (useSidebarLayoutStore.getState().layout) {
    ensurePlaced([projectId])
    dispatchSidebarOp({
      op: 'setCollapsed',
      target: 'project',
      id: projectId,
      collapsed: !expanded
    })
    return
  }
  useShellLayoutStore.getState().setProjectChatsHidden(projectId, !expanded)
}

/** Collapse all (`true`) or Expand all (`false`) of these projects' chats. */
export function foldAllProjects(projectIds: string[], collapsed: boolean): void {
  logRailEvent(`${collapsed ? 'collapse' : 'expand'} all chats (${projectIds.length} projects)`)
  ensurePlaced(projectIds)
  dispatchSidebarOp({ op: 'foldProjects', ids: projectIds, collapsed })
}

/** Turn focus mode on (dropping every fold) or off. */
export function setFocusMode(on: boolean): void {
  logRailEvent(`focus mode ${on ? 'on' : 'off'}`)
  dispatchSidebarOp({ op: 'setFocusMode', on })
}

/**
 * A chat list's Show more: kept in the shared layout under `section`, or on
 * this mount only when there is no section (the peek) or no layout yet.
 */
export function useShowAllChats(section: string | undefined): [boolean, (next: boolean) => void] {
  const layout = useSidebarLayout()
  const [local, setLocal] = useState(false)
  const shared =
    section && layout ? ownEntry(layout.sections, section)?.showAll === true : undefined
  const set = (next: boolean): void => {
    if (section && dispatchSidebarOp({ op: 'setShowAll', section, showAll: next })) return
    setLocal(next)
  }
  return [shared ?? local, set]
}
