import { useState } from 'react'
import { create } from 'zustand'
import { isProjectExpanded, ownEntry } from '@/lib/sidebar-layout'
import { isTauriContext } from '@/lib/tauri-runtime'
import { useActiveProjectId, useProjectStore } from '@/stores/project-store'
import { useProjectChatsHidden, useShellLayoutStore } from '@/stores/shell-layout-store'
import { dispatchSidebarOp, useSidebarLayout } from '@/stores/sidebar-layout-store'
import { setSSHPanelVisible, useSSHPanelVisible } from '@/stores/ssh-panel-store'
import { logRailEvent } from '../shell-log'
import { useRailCollapsed } from './rail-density'
import { useRailFilterStore } from './rail-filter'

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

/**
 * A Rail section whose header folds its whole list: `groups`, `projects` and
 * `quick-chats` are also its key in the shared layout's `sections`.
 */
export type RailSectionId = 'groups' | 'projects' | 'quick-chats'

/**
 * The section folds this device keeps until the shared record is read (or
 * when it cannot be). Shared by every header and list of one section, so the
 * Projects header outside the list and the list itself agree.
 */
export const useLocalSectionFolds = create<{
  folded: Partial<Record<RailSectionId, boolean>>
  /**
   * The sections the footer's Collapse all folded, which its next press opens
   * again. Empty once a section is folded or unfolded by its own header.
   */
  reopen: FoldableSection[]
}>(() => ({ folded: {}, reopen: [] }))

/** What Collapse all folds: the Rail sections, and the desktop SSH section (its own saved flag). */
type FoldableSection = RailSectionId | 'ssh'

export interface RailSectionFold {
  /** The list shows: not folded, or held open (collapsed Rail, active filter). */
  open: boolean
  /** Held open by the collapsed Rail or the filter: a press saves nothing. */
  forced: boolean
  /** Fold (`false`) or unfold (`true`) the section; nothing while held open. */
  setOpen: (open: boolean) => void
}

/**
 * Whether a Rail section's list shows. The shared layout's
 * `sections[section].collapsed` decides, else this device's own fold. The
 * collapsed (icon) Rail shows every section: its headers are dividers with no
 * button. While the filter is open every section shows its matches, as a
 * folded group does, and a press saves nothing (the fold would show only once
 * the filter clears).
 */
export function useRailSectionFold(section: RailSectionId): RailSectionFold {
  const layout = useSidebarLayout()
  const local = useLocalSectionFolds((state) => state.folded[section])
  const railCollapsed = useRailCollapsed()
  const filtering = useRailFilterStore((state) => state.open) && !railCollapsed
  const shared = layout ? ownEntry(layout.sections, section)?.collapsed : undefined
  const folded = shared ?? local ?? false
  const forced = railCollapsed || filtering
  const setOpen = (next: boolean): void => {
    if (forced) return
    setRailSectionFolded(section, !next)
  }
  return { open: forced || !folded, forced, setOpen }
}

/** Fold or unfold a Rail section, on every device once the shared record is read. */
export function setRailSectionFolded(section: RailSectionId, folded: boolean): void {
  logRailEvent(`${folded ? 'collapse' : 'expand'} section ${section}`)
  const shared = dispatchSidebarOp({
    op: 'setCollapsed',
    target: 'section',
    id: section,
    collapsed: folded
  })
  // Kept here too, so a record that never set the fold keeps this device's choice.
  useLocalSectionFolds.setState((state) => ({
    folded: { ...state.folded, [section]: folded },
    reopen: []
  }))
  if (!shared) logRailEvent(`section ${section} fold kept on this device (no shared layout)`)
}

/** A section folded or unfolded by its own header: Show sections again opens every section. */
export function forgetCollapsedSections(): void {
  useLocalSectionFolds.setState({ reopen: [] })
}

export interface AllRailSectionsFold {
  /** No section is open. */
  folded: boolean
  /** The filter holds every section open: a press would do nothing. */
  disabled: boolean
  /**
   * Fold every open section, or with none open, open the ones the last press
   * folded (every section when that is not known, as after a reload).
   */
  toggle: () => void
}

/** The footer's Collapse all. Projects' chat lists keep their own folds. */
export function useAllRailSectionsFold(): AllRailSectionsFold {
  const layout = useSidebarLayout()
  const { folded: local, reopen } = useLocalSectionFolds()
  const hasGroups = useProjectStore((state) => state.groups.length > 0 && state.projects.length > 0)
  const sshOpen = useSSHPanelVisible()
  const disabled = useRailFilterStore((state) => state.open)

  const sections: FoldableSection[] = ['projects', 'quick-chats']
  if (hasGroups) sections.unshift('groups')
  if (isTauriContext()) sections.push('ssh')
  const isOpen = (section: FoldableSection): boolean =>
    section === 'ssh'
      ? sshOpen
      : !((layout && ownEntry(layout.sections, section)?.collapsed) ?? local[section] ?? false)
  const setOpen = (section: FoldableSection, open: boolean): void => {
    if (section === 'ssh') setSSHPanelVisible(open)
    else setRailSectionFolded(section, !open)
  }
  const open = sections.filter(isOpen)

  const toggle = (): void => {
    if (disabled) return
    if (open.length > 0) {
      logRailEvent(`collapse all sections (${open.length})`)
      for (const section of open) setOpen(section, false)
      // A section can open again without its header: a failed save, or another device.
      useLocalSectionFolds.setState({
        reopen: sections.filter((section) => open.includes(section) || reopen.includes(section))
      })
      return
    }
    const known = reopen.filter((section) => sections.includes(section))
    const again = known.length > 0 ? known : sections
    logRailEvent(`show sections again (${again.length})`)
    for (const section of again) setOpen(section, true)
    useLocalSectionFolds.setState({ reopen: [] })
  }
  return { folded: open.length === 0, disabled, toggle }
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
