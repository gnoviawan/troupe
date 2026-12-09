/**
 * One-shot eager migration of a legacy browser device store partition
 * (`device/<localStorage-deviceId>/*`) into the enrolled v2 registry device
 * partition (`device/<authenticatedDeviceId>/*`).
 *
 * Runs once after the first approved v2 store authentication while the legacy
 * shared token still exists:
 * 1. Checks durable completion markers (IndexedDB `legacyStoreMigrated` and
 *    host-store `device/<v2Id>/device-store-migrated`). If either is present,
 *    skips migration immediately so deleted keys can never resurrect across
 *    reloads.
 * 2. Enumerates every device-scoped key across static singletons, all projects
 *    (`GET /projects` + legacy `project-prefs`), all agent configs
 *    (`shared/lww/acp/agents`), and all sessions (`list_persisted_sessions` +
 *    open workspace tabs).
 * 3. Copies every legacy key that does not already exist in the v2 partition
 *    (never overwriting a key the v2 partition already holds).
 * 4. Persists the durable completion marker on the host store and in IndexedDB,
 *    then notifies `markLegacyStoreMigrated(hostId)` so shared-token clearing
 *    can finalize only after migration is durable.
 *
 * If any step fails, no completion marker is written and the shared token is
 * kept so the next boot retries migration cleanly.
 */

import { PersistenceKeys, scopedKey, scopeOf } from '@shared/types/persistence.types'
import type { WsRequestType } from '@shared/types/web-protocol.types'
import { isHostLegacyStoreMigrated, markLegacyStoreMigrated } from './device-session'
import { getJson } from './ipc/http'
import { logFrontendError } from './log-api'
import { STORED_VALUE_VERSION } from './persistence-trim'
import { isTauriContext } from './tauri-runtime'
import { getWebAuthToken } from './web-auth-token'
import { getDeviceId } from './web-client-identity'

export const LEGACY_STORE_MIGRATED_KEY = 'device-store-migrated'

const COPY_CONCURRENCY = 8

const STATIC_LEGACY_DEVICE_KEYS: readonly string[] = [
  PersistenceKeys.activeProject,
  PersistenceKeys.projectPrefs,
  PersistenceKeys.shellLayout,
  PersistenceKeys.windowState,
  PersistenceKeys.recentCommands,
  PersistenceKeys.acpMentionRecentsLegacy,
  PersistenceKeys.sessionsAutoSave,
  PersistenceKeys.sessionsLegacyMigrated,
  PersistenceKeys.lastSelectedAgent,
  'projects'
]

export interface LegacyReadReply {
  value?: unknown
  revision?: number
}

export interface LegacyStoreSocketHandle {
  request<T>(type: WsRequestType, payload: unknown): Promise<T>
  close(): void
}

export interface V2StoreSocketHandle {
  request<T>(type: WsRequestType, payload: unknown): Promise<T>
}

export interface DiscoveredProject {
  id: string
  path?: string
}

export interface LegacyPartitionMigratorOptions {
  /** Explicit test partition overrides skip legacy migration. */
  explicitDeviceId?: string
  /** Legacy shared token override (e.g. from test options); defaults to `getWebAuthToken()`. */
  authToken?: () => string | null
  /** Factory for a silent, read-only legacy `WebStoreSocket`. */
  createLegacySocket: (legacyDeviceId: string, token: string) => LegacyStoreSocketHandle
  /** Test seam: override `GET /projects` discovery. */
  discoverProjects?: () => Promise<DiscoveredProject[]>
}

function unwrapEnvelope(raw: unknown): unknown {
  if (raw && typeof raw === 'object' && '_version' in raw && 'data' in raw) {
    return (raw as { data: unknown }).data
  }
  return raw
}

function mentionRecentsPartitionKey(projectId: string, cwd: string): string {
  return PersistenceKeys.acpMentionRecents(encodeURIComponent(`${projectId}\0${cwd}`))
}

function collectEmbeddedSessionIds(value: unknown, out: Set<string>, depth = 0): void {
  if (depth > 16 || !value || typeof value !== 'object') return
  if (Array.isArray(value)) {
    for (const item of value) collectEmbeddedSessionIds(item, out, depth + 1)
    return
  }
  const record = value as Record<string, unknown>
  if (typeof record.sessionId === 'string' && record.sessionId.length > 0) {
    out.add(record.sessionId)
  }
  for (const child of Object.values(record)) {
    if (child && typeof child === 'object') {
      collectEmbeddedSessionIds(child, out, depth + 1)
    }
  }
}

async function runBatched<T>(
  items: readonly T[],
  limit: number,
  worker: (item: T) => Promise<void>
): Promise<void> {
  for (let i = 0; i < items.length; i += limit) {
    const batch = items.slice(i, i + limit)
    await Promise.all(batch.map((item) => worker(item)))
  }
}

async function defaultDiscoverProjects(): Promise<DiscoveredProject[]> {
  const res = await getJson<{ projects?: Array<{ id?: unknown; path?: unknown }> }>('/projects')
  if (!res.success) {
    throw new Error(`failed to enumerate projects (${res.code})`)
  }
  const list = Array.isArray(res.data?.projects) ? res.data.projects : []
  const out: DiscoveredProject[] = []
  for (const entry of list) {
    if (entry && typeof entry.id === 'string' && entry.id.length > 0) {
      out.push({
        id: entry.id,
        path: typeof entry.path === 'string' && entry.path.length > 0 ? entry.path : undefined
      })
    }
  }
  return out
}

export class LegacyPartitionMigrator {
  private completed = false
  private failedThisBoot = false
  private inFlight: Promise<void> | null = null

  constructor(private readonly opts: LegacyPartitionMigratorOptions) {}

  /**
   * Ensure one-shot eager migration has run for `(hostId, authenticatedDeviceId)`
   * before serving device-scoped store operations. Concurrent callers share one
   * in-flight pass. Never throws (a failure leaves the completion marker absent
   * and keeps the legacy token so the next boot retries).
   */
  async ensureMigrated(params: {
    hostId: string | null
    authenticatedDeviceId: string | null
    v2Socket: V2StoreSocketHandle
  }): Promise<void> {
    if (
      this.completed ||
      this.failedThisBoot ||
      isTauriContext() ||
      this.opts.explicitDeviceId ||
      !params.hostId ||
      params.hostId === 'local' ||
      !params.authenticatedDeviceId
    ) {
      return
    }
    if (this.inFlight) return this.inFlight
    const run = this.runOnce(params.hostId, params.authenticatedDeviceId, params.v2Socket).finally(
      () => {
        if (this.inFlight === run) this.inFlight = null
      }
    )
    this.inFlight = run
    return run
  }

  private async runOnce(
    hostId: string,
    v2Id: string,
    v2Socket: V2StoreSocketHandle
  ): Promise<void> {
    const legacyId = getDeviceId()
    if (!legacyId || legacyId === v2Id) {
      await markLegacyStoreMigrated(hostId).catch(() => undefined)
      this.completed = true
      return
    }

    if (await isHostLegacyStoreMigrated(hostId)) {
      this.completed = true
      return
    }

    const legacyToken = this.opts.authToken ? this.opts.authToken() : getWebAuthToken()
    if (!legacyToken) {
      this.completed = true
      return
    }

    const markerHostKey = scopedKey(LEGACY_STORE_MIGRATED_KEY, v2Id)
    try {
      const markerReply = await v2Socket.request<LegacyReadReply>('store_read', {
        key: markerHostKey
      })
      if (markerReply?.value != null) {
        const persisted = await markLegacyStoreMigrated(hostId)
        if (!persisted) {
          this.failedThisBoot = true
          return
        }
        this.completed = true
        return
      }
    } catch {
      this.failedThisBoot = true
      return
    }

    const legacySocket = this.opts.createLegacySocket(legacyId, legacyToken)
    try {
      const candidateKeys = new Set<string>(STATIC_LEGACY_DEVICE_KEYS)
      const projectPaths = new Map<string, Set<string>>()
      const addProject = (id: string, path?: string) => {
        let paths = projectPaths.get(id)
        if (!paths) {
          paths = new Set()
          projectPaths.set(id, paths)
        }
        if (path) paths.add(path)
      }

      // 1. Discover projects from the host registry.
      const projects = await (this.opts.discoverProjects ?? defaultDiscoverProjects)()
      for (const project of projects) {
        addProject(project.id, project.path)
      }

      // 2. Inspect legacy project-prefs for additional project IDs and worktree paths.
      const legacyPrefsReply = await legacySocket.request<LegacyReadReply>('store_read', {
        key: scopedKey(PersistenceKeys.projectPrefs, legacyId)
      })
      const prefsData = unwrapEnvelope(legacyPrefsReply?.value)
      if (prefsData && typeof prefsData === 'object' && 'projects' in prefsData) {
        const projectsMap = (prefsData as { projects?: unknown }).projects
        if (projectsMap && typeof projectsMap === 'object') {
          for (const [projectId, entry] of Object.entries(projectsMap as Record<string, unknown>)) {
            if (!projectId) continue
            addProject(projectId)
            if (
              entry &&
              typeof entry === 'object' &&
              Array.isArray((entry as { worktrees?: unknown }).worktrees)
            ) {
              for (const wt of (entry as { worktrees: Array<{ path?: unknown }> }).worktrees) {
                if (typeof wt?.path === 'string' && wt.path.length > 0) {
                  addProject(projectId, wt.path)
                }
              }
            }
          }
        }
      }

      // 3. Add all per-project device-scoped keys.
      for (const [projectId, paths] of projectPaths) {
        candidateKeys.add(PersistenceKeys.workspace(projectId))
        candidateKeys.add(PersistenceKeys.terminals(projectId))
        candidateKeys.add(PersistenceKeys.snapshots(projectId))
        candidateKeys.add(PersistenceKeys.commandHistory(projectId))
        candidateKeys.add(PersistenceKeys.lastLaunchDraft(projectId))
        candidateKeys.add(PersistenceKeys.githubChatLinks(projectId))
        candidateKeys.add(PersistenceKeys.mobileFileExplorerFolder(projectId))
        for (const cwd of paths) {
          candidateKeys.add(mentionRecentsPartitionKey(projectId, cwd))
        }
      }

      // 4. Discover agent config IDs from shared/lww/acp/agents.
      const agentsReply = await v2Socket.request<LegacyReadReply>('store_read', {
        key: scopedKey(PersistenceKeys.acpAgents, v2Id)
      })
      const agentsData = unwrapEnvelope(agentsReply?.value)
      if (Array.isArray(agentsData)) {
        for (const agent of agentsData) {
          const id = (agent as { id?: unknown } | null)?.id
          if (typeof id === 'string' && id.length > 0) {
            candidateKeys.add(PersistenceKeys.lastComposerOptions(id))
            candidateKeys.add(PersistenceKeys.agentModelCatalog(id))
            candidateKeys.add(PersistenceKeys.agentRejectedOptionValues(id))
          }
        }
      }

      // 5. Discover persisted sessions from the host (live-only hosts answer `unsupported`).
      let sessions: Array<{ id?: unknown; projectId?: unknown }> = []
      try {
        const reply = await v2Socket.request<unknown>('list_persisted_sessions', {})
        if (Array.isArray(reply)) {
          sessions = reply as Array<{ id?: unknown; projectId?: unknown }>
        }
      } catch (err) {
        const code = (err as { code?: unknown } | null)?.code
        if (code !== 'unsupported') throw err
      }
      for (const session of sessions) {
        const sid = typeof session?.id === 'string' && session.id.length > 0 ? session.id : null
        if (!sid) continue
        candidateKeys.add(PersistenceKeys.threadNotes(sid))
        const pid =
          typeof session?.projectId === 'string' && session.projectId.length > 0
            ? session.projectId
            : null
        if (pid) {
          candidateKeys.add(PersistenceKeys.chatDraft(pid, sid))
        }
      }

      // 6. Copy every enumerated legacy key into v2 without overwriting existing v2 keys.
      const extraSessionKeys = new Set<string>()
      const copyKey = async (logicalKey: string): Promise<void> => {
        if (scopeOf(logicalKey) !== 'device') return
        const v2HostKey = scopedKey(logicalKey, v2Id)
        const existing = await v2Socket.request<LegacyReadReply>('store_read', { key: v2HostKey })
        if (existing?.value != null) return
        const legacyReply = await legacySocket.request<LegacyReadReply>('store_read', {
          key: scopedKey(logicalKey, legacyId)
        })
        if (legacyReply?.value == null) return
        if (logicalKey.startsWith('workspace/')) {
          const projectId = logicalKey.slice('workspace/'.length)
          const embedded = new Set<string>()
          collectEmbeddedSessionIds(unwrapEnvelope(legacyReply.value), embedded)
          for (const sid of embedded) {
            const notesKey = PersistenceKeys.threadNotes(sid)
            const draftKey = PersistenceKeys.chatDraft(projectId, sid)
            if (!candidateKeys.has(notesKey)) extraSessionKeys.add(notesKey)
            if (!candidateKeys.has(draftKey)) extraSessionKeys.add(draftKey)
          }
        }
        await v2Socket.request('store_write', { key: v2HostKey, value: legacyReply.value })
      }

      await runBatched(Array.from(candidateKeys), COPY_CONCURRENCY, copyKey)
      if (extraSessionKeys.size > 0) {
        await runBatched(Array.from(extraSessionKeys), COPY_CONCURRENCY, copyKey)
      }

      // 7. Persist durable completion markers (host store first, then IndexedDB).
      await v2Socket.request('store_write', {
        key: markerHostKey,
        value: {
          _version: STORED_VALUE_VERSION,
          data: { fromDeviceId: legacyId, completedAt: Date.now() }
        }
      })
      const persisted = await markLegacyStoreMigrated(hostId)
      if (!persisted) {
        throw new Error('failed to persist legacyStoreMigrated marker in device credential store')
      }
      this.completed = true
    } catch (err) {
      this.failedThisBoot = true
      void logFrontendError({
        level: 'warn',
        source: 'LegacyPartitionMigrator',
        message: `legacy device store migration did not complete and will retry on next boot: ${
          err instanceof Error ? err.message : String(err)
        }`
      })
    } finally {
      try {
        legacySocket.close()
      } catch {
        /* already closing */
      }
    }
  }
}
