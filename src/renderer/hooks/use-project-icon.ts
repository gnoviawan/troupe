import type { ProjectIcon } from '@shared/types/ipc.types'
import { useEffect, useMemo, useRef, useSyncExternalStore } from 'react'
import { gitApi } from '@/lib/api'
import { logFrontendError } from '@/lib/log-api'
import {
  customIconOf,
  getCustomIconsVersion,
  subscribeCustomIcons,
  watchProjectCustomIcons
} from '@/lib/project-custom-icons'
import { useProjectStore } from '@/stores/project-store'
import type { Project } from '@/types/project'

/**
 * Resolve project icons for every project that has a `path`
 * (spec-project-icon): a shared Rust resolver scans well-known local icon
 * files first, then derives a fetch URL from the parsed `git remote` — the
 * renderer never supplies a URL. `null` means "render the monogram".
 *
 * A custom icon (Project settings → Icon, `source: 'custom'`) wins: it lives in
 * a shared host key per project (`lib/project-custom-icons.ts`), this hook
 * mirrors it into `project.icon`, and the resolver never runs over it. When
 * the key is removed (Reset to default, here or on another device) the stored
 * icon is cleared and the project is resolved again at once.
 *
 * Runs on load and whenever the project list changes (activation refresh —
 * there is intentionally no live invalidation on remote-URL change). Two
 * staleness guards bound re-resolution: a persisted icon fresher than
 * `STALE_MS` (24 h, `icon.fetchedAt`) is skipped, and an in-memory attempt
 * clock skips repeat resolves of misses/errors within the same window so a
 * `null → clear → rescan` loop cannot form.
 *
 * Per-project monotonic tokens discard stale results: a project whose entry
 * is superseded (path change, delete+re-add, unmount) cannot be overwritten
 * by an earlier in-flight request. A RESOLVED `null` clears a stale icon;
 * a THROWN error (transport/path failure) retains the previous icon — the
 * persisted icon keeps rendering while refresh is in flight either way.
 *
 * There is deliberately no effect-cleanup cancel flag: every icon that lands
 * mutates `projects`, which re-runs this effect — a cleanup `cancelled`
 * would drop every slower still-in-flight resolve and the attempt clock
 * would suppress the retry, leaving remote icons permanently unresolved.
 * The keyed token alone decides whether a result still applies; a landing
 * for a deleted project is a harmless `updateProject` no-op.
 *
 * Transport-neutral: `gitApi.getProjectIcon` branches on `isTauriContext()`
 * (`project_icon_resolve` invoke vs `POST /project/icon`), so the hook covers
 * desktop, shared-live web clients, and `termul-server` browser/mobile.
 */

const STALE_MS = 24 * 60 * 60 * 1000

/**
 * What a project's shared custom-icon key (`custom`: unread, none or an icon)
 * asks of its stored `icon`: the custom icon to store, `'clear'` when a custom
 * icon was removed (on this or another device) so the resolver runs again, or
 * null when the stored icon already agrees. An unread key changes nothing.
 */
export function customIconUpdate(
  project: Pick<Project, 'icon'>,
  custom: ProjectIcon | null | undefined
): ProjectIcon | 'clear' | null {
  if (custom === undefined) return null
  if (custom) {
    const icon = project.icon
    return icon?.source === 'custom' && icon.dataUri === custom.dataUri ? null : custom
  }
  return project.icon?.source === 'custom' ? 'clear' : null
}

/** Whether the resolver must leave this project alone: it has a custom icon. */
function hasCustomIcon(project: Pick<Project, 'id' | 'icon'>): boolean {
  return project.icon?.source === 'custom' || Boolean(customIconOf(project.id))
}

export function useProjectIcon(): void {
  const projects = useProjectStore((state) => state.projects)
  const isLoaded = useProjectStore((state) => state.isLoaded)
  const updateProject = useProjectStore((state) => state.updateProject)
  const customVersion = useSyncExternalStore(subscribeCustomIcons, getCustomIconsVersion)
  const projectIds = useMemo(() => projects.map((p) => p.id).join('\n'), [projects])
  // Per-project monotonic request token — same shape as useProjectGitBranch
  // but keyed, since this hook resolves many projects concurrently.
  const tokenRef = useRef(new Map<string, number>())
  // Last resolve attempt per project id (epoch ms) + the path it was for —
  // bounds miss/error re-resolution and detects path changes.
  const attemptRef = useRef(new Map<string, { at: number; path: string }>())

  // Read and watch each listed project's shared custom-icon key.
  useEffect(() => {
    if (!isLoaded) return
    watchProjectCustomIcons(projectIds ? projectIds.split('\n') : [])
  }, [isLoaded, projectIds])

  // Mirror the custom-icon keys into `project.icon`. A removed custom icon
  // clears the stored one and forgets the attempt clock, so the next pass
  // resolves the project's default icon at once ("Reset to default").
  useEffect(() => {
    if (!isLoaded) return
    void customVersion
    for (const project of projects) {
      const update = customIconUpdate(project, customIconOf(project.id))
      if (update === null) continue
      if (update === 'clear') {
        attemptRef.current.delete(project.id)
        tokenRef.current.set(project.id, (tokenRef.current.get(project.id) ?? 0) + 1)
        updateProject(project.id, { icon: undefined })
      } else {
        // A custom icon supersedes any resolve still in flight.
        tokenRef.current.set(project.id, (tokenRef.current.get(project.id) ?? 0) + 1)
        updateProject(project.id, { icon: update })
      }
    }
  }, [isLoaded, customVersion, projects, updateProject])

  useEffect(() => {
    if (!isLoaded) return
    const now = Date.now()

    for (const project of projects) {
      if (!project.path) continue
      // A custom icon (uploaded in Project settings) is never resolved over.
      if (hasCustomIcon(project)) continue
      const last = attemptRef.current.get(project.id)
      if (last && last.path === project.path && now - last.at < STALE_MS) continue
      if (project.icon?.fetchedAt && now - project.icon.fetchedAt < STALE_MS) continue

      const token = (tokenRef.current.get(project.id) ?? 0) + 1
      tokenRef.current.set(project.id, token)
      attemptRef.current.set(project.id, { at: now, path: project.path })
      const { id, path } = project

      gitApi
        .getProjectIcon(path)
        .then((icon) => {
          if (tokenRef.current.get(id) !== token) return
          const current = useProjectStore.getState().projects.find((p) => p.id === id)
          if (current && hasCustomIcon(current)) return
          // A resolved `null` clears a stale icon (→ monogram); a hit stores
          // the payload plus the renderer-side staleness clock.
          updateProject(id, {
            icon: icon ? { ...icon, fetchedAt: Date.now() } : undefined
          })
        })
        .catch((error) => {
          if (tokenRef.current.get(id) !== token) return
          // Transport/path failure — retain whatever icon (if any) is stored.
          // Durable boundary log (no credentials/full URLs): AGENTS.md requires
          // renderer flows log via log-api.
          logFrontendError({
            level: 'warn',
            message: `useProjectIcon: getProjectIcon failed for project ${id}: ${error instanceof Error ? error.message : String(error)}`,
            source: 'useProjectIcon'
          })
        })
    }
  }, [projects, isLoaded, updateProject])
}
