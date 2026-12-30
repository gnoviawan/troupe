import type { SidebarArrangement } from '@shared/types/sidebar-layout.types'
import { useEffect } from 'react'
import { persistenceApi } from '@/lib/api'
import { logFrontendError } from '@/lib/log-api'
import { projectGroupsReady } from '@/lib/project-prefs'
import { arrangementFromGroups } from '@/lib/sidebar-layout'
import { createSidebarLayoutSync, type SidebarStoreView } from '@/lib/sidebar-layout-sync'
import { isTauriContext } from '@/lib/tauri-runtime'
import { useWebAuthGateOk } from '@/lib/web-auth-gate'
import { useProjectStore } from '@/stores/project-store'
import { useSidebarLayoutStore } from '@/stores/sidebar-layout-store'
import type { Project, ProjectColor, ProjectGroup } from '@/types/project'

/** The project store as the sync reads it; `null` before its first project list. */
export function readProjectStoreView(): SidebarStoreView | null {
  const { isLoaded, projects, groups } = useProjectStore.getState()
  if (!isLoaded) return null
  const projectIds = projects.map((project) => project.id)
  return { projectIds, arrangement: arrangementFromGroups(groups, projectIds) }
}

/**
 * Show `arrangement` in the project store: its groups replace the store's,
 * and the projects take its order (the ungrouped ones first, as the Rail
 * lists them; a project it does not list keeps its place after).
 */
export function applyArrangementToProjectStore(arrangement: SidebarArrangement): void {
  const { projects } = useProjectStore.getState()
  const groups: ProjectGroup[] = arrangement.groups.map((group) => ({
    id: group.id,
    name: group.name,
    projectIds: group.projectIds,
    isCollapsed: group.collapsed,
    ...(group.color !== undefined ? { color: group.color as ProjectColor } : {})
  }))
  const byId = new Map(projects.map((project) => [project.id, project]))
  const ordered: Project[] = []
  for (const id of [...arrangement.ungrouped, ...arrangement.groups.flatMap((g) => g.projectIds)]) {
    const project = byId.get(id)
    if (!project) continue
    ordered.push(project)
    byId.delete(id)
  }
  ordered.push(...byId.values())
  useProjectStore.setState({ groups, projects: ordered })
}

/**
 * Boot wiring of the shared sidebar layout (issue #2957), mounted on both
 * renderer roots next to `useProjectRegistry`: once the project store has its
 * first list, groups and project order follow `sidebar/layout`.
 */
export function useSidebarLayoutSync(): void {
  const webAuthGateOk = useWebAuthGateOk()
  const isLoaded = useProjectStore((state) => state.isLoaded)

  useEffect(() => {
    if ((!isTauriContext() && !webAuthGateOk) || !isLoaded) return
    const sync = createSidebarLayoutSync({
      persistence: persistenceApi,
      readStore: readProjectStoreView,
      applyToStore: applyArrangementToProjectStore,
      // The import waits for this device's saved groups: once prefs recover late, their
      // groups join the store and the store change tries the import again.
      importReady: projectGroupsReady,
      log: (level, message) =>
        void logFrontendError({ level, source: 'use-sidebar-layout-sync', message }),
      onLayout: (layout) => useSidebarLayoutStore.setState({ layout })
    })
    useSidebarLayoutStore.setState({ dispatch: sync.apply })
    let previous = useProjectStore.getState()
    const unsubscribe = useProjectStore.subscribe((state) => {
      // Only a change to what the arrangement covers: selection and worktrees do not count.
      if (state.groups === previous.groups && state.projects === previous.projects) return
      previous = state
      sync.storeChanged()
    })
    void sync.start()
    return () => {
      unsubscribe()
      sync.stop()
      useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
    }
  }, [webAuthGateOk, isLoaded])
}
