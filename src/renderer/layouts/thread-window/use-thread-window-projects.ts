import type { ProjectListPayload } from '@shared/types/web-projects.types'
import { useEffect } from 'react'
import { getAcpTransport } from '@/lib/acp-transport'
import { logFrontendError } from '@/lib/log-api'
import { loadProjectPrefs } from '@/lib/project-prefs'
import { useWebAuthGateOk } from '@/lib/web-auth-gate'
import { applyRegistryList } from '@/stores/project-registry-feed'

const LOG_SOURCE = 'thread-window.projects'

/**
 * The project list for a thread window (#2476), read only.
 *
 * The chat panel reads the project store (the breadcrumb's project name, the
 * chat's root path for file mentions), so the window follows the host's
 * `projects` watch like the workspace does. Unlike `useProjectRegistry`, it
 * never saves the project prefs, never writes this device's active project
 * and never reconciles worktrees: the main window owns all of that, and a
 * second writer would race it.
 */
export function useThreadWindowProjects(): void {
  const webAuthGateOk = useWebAuthGateOk()
  useEffect(() => {
    if (!webAuthGateOk) return
    let cancelled = false
    let unwatch: (() => void) | undefined
    void (async () => {
      // Client-only fields (icons, worktrees) come from the prefs the main
      // window saved. A failed read only leaves them out.
      await loadProjectPrefs().catch((error: unknown) => {
        void logFrontendError({
          level: 'warn',
          source: LOG_SOURCE,
          message: `reading the project prefs failed: ${error instanceof Error ? error.message : String(error)}`
        })
      })
      if (cancelled) return
      const watches = getAcpTransport().watches
      if (!watches) {
        void logFrontendError({
          level: 'warn',
          source: LOG_SOURCE,
          message: 'the transport has no watches; the thread window shows no project names'
        })
        return
      }
      const onList = (list: ProjectListPayload): void => {
        if (cancelled || !Array.isArray(list?.projects)) return
        applyRegistryList(list, null)
      }
      unwatch = watches.subscribe<ProjectListPayload, ProjectListPayload>('projects', {
        onState: onList,
        onDelta: onList
      })
    })()
    return () => {
      cancelled = true
      unwatch?.()
    }
  }, [webAuthGateOk])
}
