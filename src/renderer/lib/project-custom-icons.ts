/**
 * Custom project icons (Project settings → Icon), shared by every device of
 * the host. Each project's icon is its own shared key
 * (`PersistenceKeys.projectCustomIcon`, `shared/lww/project-icons/<id>`) so a
 * 128 px PNG per project stays well under the host's per-value cap. The key
 * holds a `ProjectIcon` with `source: 'custom'`; no key means "no custom
 * icon" and the host resolver decides (`useProjectIcon`).
 *
 * `useProjectIcon` mirrors what the keys hold into `project.icon` (persisted
 * with the device's project prefs, so a custom icon shows at once on the next
 * start) and never resolves over a custom icon. A change another device saves
 * arrives through the key's watch.
 */

import type { ProjectIcon } from '@shared/types/ipc.types'
import { PersistenceKeys } from '@shared/types/persistence.types'
import { persistenceApi } from '@/lib/api'
import { logFrontendError } from '@/lib/log-api'
import { syncSharedKey } from '@/lib/shared-key-sync'

/**
 * Per project id: `undefined` while unread (or after a failed read), `null`
 * when the key holds no custom icon, else the icon.
 */
const icons = new Map<string, ProjectIcon | null>()
const stops = new Map<string, () => void>()
const listeners = new Set<() => void>()
let version = 0

function notify(): void {
  version += 1
  for (const listener of Array.from(listeners)) listener()
}

/** A stored value that is a usable custom icon, else null. */
export function asCustomIcon(value: unknown): ProjectIcon | null {
  if (!value || typeof value !== 'object') return null
  const icon = value as Partial<ProjectIcon>
  if (typeof icon.dataUri !== 'string' || !icon.dataUri.startsWith('data:image/')) return null
  return {
    dataUri: icon.dataUri,
    mime: typeof icon.mime === 'string' ? icon.mime : 'image/png',
    source: 'custom'
  }
}

/** What the project's key holds: `undefined` unread, `null` none, else the icon. */
export function customIconOf(projectId: string): ProjectIcon | null | undefined {
  return icons.get(projectId)
}

export function subscribeCustomIcons(listener: () => void): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

export function getCustomIconsVersion(): number {
  return version
}

function store(projectId: string, icon: ProjectIcon | null): void {
  const current = icons.get(projectId)
  if (current === icon || (current && icon && current.dataUri === icon.dataUri)) return
  icons.set(projectId, icon)
  notify()
}

async function readCustomIcon(projectId: string): Promise<void> {
  const key = PersistenceKeys.projectCustomIcon(projectId)
  const result = await persistenceApi.read<unknown>(key)
  if (!stops.has(projectId)) return
  if (result.success) {
    store(projectId, asCustomIcon(result.data))
  } else if (result.code === 'FILE_NOT_FOUND') {
    store(projectId, null)
  } else {
    // Unknown: keep whatever icon the device shows; never clear a custom icon
    // on a read that failed.
    void logFrontendError({
      level: 'warn',
      source: 'project-custom-icons.read',
      message: `reading the custom icon of project ${projectId} failed: ${result.code ?? result.error}`
    })
  }
}

/**
 * Read and watch the custom-icon keys of exactly these projects: keys of new
 * ids are read and watched, keys of ids no longer listed are let go.
 */
export function watchProjectCustomIcons(projectIds: readonly string[]): void {
  const wanted = new Set(projectIds)
  for (const [id, stop] of stops) {
    if (wanted.has(id)) continue
    stop()
    stops.delete(id)
    icons.delete(id)
  }
  for (const id of wanted) {
    if (stops.has(id)) continue
    const stop = syncSharedKey<unknown>(PersistenceKeys.projectCustomIcon(id), (change) => {
      store(id, change.exists ? asCustomIcon(change.data) : null)
    })
    stops.set(id, stop)
    void readCustomIcon(id)
  }
}

/**
 * Save (`icon`) or remove (`null`) a project's custom icon on the host.
 * Returns an error message for the settings field, or null.
 */
export async function setProjectCustomIcon(
  projectId: string,
  icon: ProjectIcon | null
): Promise<string | null> {
  const key = PersistenceKeys.projectCustomIcon(projectId)
  if (!stops.has(projectId)) watchProjectCustomIcons([...stops.keys(), projectId])
  if (icons.get(projectId) === undefined) await readCustomIcon(projectId)
  const stored = icon ? { dataUri: icon.dataUri, mime: icon.mime, source: 'custom' as const } : null
  const result = stored ? await persistenceApi.write(key, stored) : await persistenceApi.delete(key)
  if (!result.success) {
    void logFrontendError({
      level: 'warn',
      source: 'project-custom-icons.write',
      message: `${stored ? 'saving' : 'removing'} the custom icon of project ${projectId} failed: ${result.code ?? result.error}`
    })
    return stored ? 'Could not save the icon. Try again.' : 'Could not reset the icon. Try again.'
  }
  void logFrontendError({
    level: 'info',
    source: 'project-custom-icons.write',
    message: stored
      ? `saved a custom icon for project ${projectId} (${stored.dataUri.length} chars)`
      : `removed the custom icon of project ${projectId}`
  })
  store(projectId, stored)
  return null
}

/** Test seam: forget every key and watch. */
export function resetProjectCustomIconsForTest(): void {
  for (const stop of stops.values()) stop()
  stops.clear()
  icons.clear()
  listeners.clear()
  version = 0
}
