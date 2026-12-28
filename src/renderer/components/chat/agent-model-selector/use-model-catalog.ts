import type { PersistedModelCatalog } from '@shared/types/persistence.types'
import { useCallback, useEffect, useMemo, useRef } from 'react'
import { toast } from 'sonner'
import { create } from 'zustand'
import { useShallow } from 'zustand/shallow'
import type { PrepareChatError } from '@/lib/agents/acp-spawn-errors'
import { logFrontendError } from '@/lib/log-api'
import { useAcpStore } from '@/stores/acp-store'
import { prepareChatKey } from '@/stores/acp-store/helpers'
import { readModelCatalog } from '@/stores/acp-store/model-catalog'
import { catalogFromPersisted, catalogFromSessionState, type ModelCatalog } from './selector-model'

/**
 * Saved model lists, read on demand. `undefined` = not read yet; `null` = read,
 * nothing saved.
 */
const usePersistedCatalogs = create<{ byConfig: Record<string, PersistedModelCatalog | null> }>(
  () => ({ byConfig: {} })
)
const reading = new Set<string>()

/** Read a config's saved model list once per app run. */
export function loadPersistedCatalog(configId: string): void {
  if (configId in usePersistedCatalogs.getState().byConfig || reading.has(configId)) return
  reading.add(configId)
  void readModelCatalog(configId)
    .then((catalog) => {
      usePersistedCatalogs.setState((s) => ({ byConfig: { ...s.byConfig, [configId]: catalog } }))
    })
    .finally(() => reading.delete(configId))
}

/** Test seam: forget the saved lists read so far. */
export function resetPersistedCatalogsForTests(): void {
  usePersistedCatalogs.setState({ byConfig: {} })
  reading.clear()
}

/**
 * In-memory model state for configs other than the chat's own agent: the
 * prepared (warm) session for this cwd first, then the options cache. Returns
 * a flat tuple per config so `useShallow` keeps the result stable.
 */
function useMemoryState(
  cwd: string,
  configIds: readonly string[]
): Array<{
  models: Parameters<typeof catalogFromSessionState>[0]
  configOptions: Parameters<typeof catalogFromSessionState>[1]
}> {
  const flat = useAcpStore(
    useShallow((s) => {
      const out: unknown[] = []
      for (const configId of configIds) {
        const preparedId = cwd
          ? s.preparedSessions?.[prepareChatKey(configId, cwd, undefined)]
          : null
        const prepared = preparedId ? s.sessions?.[preparedId] : null
        const cache = s.agentOptionsCache?.[configId]
        out.push(
          prepared?.models ?? cache?.models ?? null,
          prepared?.configOptions ?? cache?.configOptions ?? null
        )
      }
      return out
    })
  )
  return useMemo(
    () =>
      configIds.map((_, i) => ({
        models: flat[i * 2] as Parameters<typeof catalogFromSessionState>[0],
        configOptions: flat[i * 2 + 1] as Parameters<typeof catalogFromSessionState>[1]
      })),
    [configIds, flat]
  )
}

/**
 * Model lists for several other agents, from memory or the saved lists only.
 * Never starts an agent (search uses this).
 */
export function useKnownCatalogs(
  cwd: string,
  configIds: readonly string[]
): Array<ModelCatalog | null> {
  const memory = useMemoryState(cwd, configIds)
  const saved = usePersistedCatalogs(useShallow((s) => configIds.map((id) => s.byConfig[id])))
  return useMemo(
    () =>
      configIds.map(
        (_, i) =>
          catalogFromSessionState(memory[i].models, memory[i].configOptions) ??
          catalogFromPersisted(saved[i])
      ),
    [configIds, memory, saved]
  )
}

/** Wait for keyboard navigation to settle before starting an agent. */
export const AUTO_LOAD_SETTLE_MS = 300

/** A cached catalog older than this is re-read when its provider tab opens. */
export const MODEL_CATALOG_STALE_MS = 5 * 60 * 1000

const autoRefreshRequested = new Set<string>()

/** Test seam: forget which catalogs already received one background refresh. */
export function resetModelCatalogRefreshForTests(): void {
  autoRefreshRequested.clear()
  manualRefreshKeys.clear()
}

/**
 * Force the warm prepare for `configId` to run again. The stale cached list
 * stays in `agentOptionsCache`, so the picker keeps showing it while the
 * replacement ephemeral session reads the provider. Cancelling only drops the
 * warm slot; an active chat session is never closed or reused for this.
 */
function prepareCatalogFresh(
  configId: string,
  cwd: string,
  projectId: string,
  silent: boolean,
  manual: boolean
): void {
  const key = prepareChatKey(configId, cwd, undefined)
  const store = useAcpStore.getState()
  if (store.preparingChatKeys?.[key]) return
  store.cancelPreparedChat(key)
  void logFrontendError({
    level: 'info',
    source: 'composer.selector.refreshModels',
    message: `Refreshing ${configId} models in ${cwd}`
  })
  useAcpStore.getState().prepareChat(configId, cwd, undefined, projectId, { silent })
  // Register the manual attempt only once the replacement prepare holds the
  // warm key: the cancellation above publishes synchronously, and a key
  // registered before it would settle away before the prepare even starts.
  // Rune registers the same way in `selector_refresh_prepare`.
  if (manual && useAcpStore.getState().preparingChatKeys?.[key]) {
    manualRefreshKeys.add(key)
    watchManualRefreshes()
  }
}

/**
 * Keys of manual refreshes still in flight. Tracked at module scope — not in
 * the panel's hook — because the picker's close animation unmounts the hook
 * while the warm prepare keeps running, and a non-spawn failure must still
 * toast (`prepareChat` itself only toasts spawn failures). Rune parity: the
 * same settle lives in the persistent app state (`settle_manual_catalog_refreshes`).
 */
const manualRefreshKeys = new Set<string>()
let watchingManualRefreshes = false

function watchManualRefreshes(): void {
  if (watchingManualRefreshes) return
  watchingManualRefreshes = true
  useAcpStore.subscribe((s) => {
    for (const key of [...manualRefreshKeys]) {
      if (s.preparingChatKeys?.[key]) continue
      manualRefreshKeys.delete(key)
      const error = s.prepareChatErrors?.[key]
      // A spawn failure already toasted in `prepareChat` for this non-silent manual run.
      if (error && error.category !== 'spawn') {
        toast.error(error.detail || error.label)
      }
    }
  })
}

/**
 * Refresh state for the provider tab on screen. A known stale list is shown
 * immediately and re-read once in the background; `refresh` is the manual
 * force. `waitForFocusToSettle` keeps arrow-key traversal from starting every
 * provider it passes.
 */
export function useCatalogRefresh(
  workspace: { cwd: string; projectId: string },
  configId: string | null,
  waitForFocusToSettle: boolean
): { refresh: () => void; refreshing: boolean } {
  const { cwd, projectId } = workspace
  const ids = useMemo(() => (configId ? [configId] : []), [configId])
  const [known] = useKnownCatalogs(cwd, ids)
  const key = configId && cwd ? prepareChatKey(configId, cwd, undefined) : null
  const refreshing = useAcpStore((s) => Boolean(key && s.preparingChatKeys?.[key]))
  const error = useAcpStore((s) => (key ? (s.prepareChatErrors?.[key] ?? null) : null))
  const cacheUpdatedAt = useAcpStore((s) =>
    configId ? s.agentOptionsCache?.[configId]?.updatedAt : undefined
  )
  const saved = usePersistedCatalogs((s) => (configId ? s.byConfig[configId] : undefined))
  const updatedAt = cacheUpdatedAt ?? saved?.updatedAt ?? null
  const startRefresh = useCallback(
    (isManual: boolean): void => {
      if (!configId || !cwd || !key) return
      prepareCatalogFresh(configId, cwd, projectId, !isManual, isManual)
    },
    [configId, cwd, projectId, key]
  )
  const refresh = useCallback(() => startRefresh(true), [startRefresh])

  useEffect(() => {
    if (configId) loadPersistedCatalog(configId)
  }, [configId])

  useEffect(() => {
    if (!configId || !key || !known || refreshing || error) return
    if (updatedAt != null && Date.now() - updatedAt < MODEL_CATALOG_STALE_MS) return
    if (autoRefreshRequested.has(key)) return
    const start = (): void => {
      autoRefreshRequested.add(key)
      startRefresh(false)
    }
    if (!waitForFocusToSettle) return start()
    const timer = setTimeout(start, AUTO_LOAD_SETTLE_MS)
    return () => clearTimeout(timer)
  }, [configId, key, known, refreshing, error, updatedAt, waitForFocusToSettle, startRefresh])

  return { refresh, refreshing }
}

/**
 * The model list for one other agent's tab. Uses memory, then the saved list.
 * A miss starts the agent silently once. Only focus-driven tab changes wait,
 * so arrowing through the list does not start every agent along the way.
 */
export function useOtherAgentCatalog(
  workspace: { cwd: string; projectId: string },
  configId: string | null,
  waitForFocusToSettle: boolean
): {
  catalog: ModelCatalog | null
  loading: boolean
  error: PrepareChatError | null
  retry: () => void
} {
  const ids = useMemo(() => (configId ? [configId] : []), [configId])
  const { cwd, projectId } = workspace
  const [known] = useKnownCatalogs(cwd, ids)
  const savedRead = usePersistedCatalogs((s) => (configId ? configId in s.byConfig : false))
  const key = configId && cwd ? prepareChatKey(configId, cwd, undefined) : null
  const loading = useAcpStore((s) => Boolean(key && s.preparingChatKeys?.[key]))
  const error = useAcpStore((s) => (key ? (s.prepareChatErrors?.[key] ?? null) : null))
  const requested = useRef(new Set<string>())

  const prepare = useCallback(() => {
    if (!configId || !cwd) return
    void logFrontendError({
      level: 'info',
      source: 'composer.selector.loadModels',
      message: `Starting ${configId} silently in ${cwd} to read its models`
    })
    useAcpStore.getState().prepareChat(configId, cwd, undefined, projectId, { silent: true })
  }, [configId, cwd, projectId])

  useEffect(() => {
    if (configId) loadPersistedCatalog(configId)
  }, [configId])

  useEffect(() => {
    if (!configId || known || !savedRead || loading || error) return
    if (requested.current.has(configId)) return
    const start = (): void => {
      requested.current.add(configId)
      prepare()
    }
    if (!waitForFocusToSettle) return start()
    const timer = setTimeout(start, AUTO_LOAD_SETTLE_MS)
    return () => clearTimeout(timer)
  }, [waitForFocusToSettle, configId, known, savedRead, loading, error, prepare])

  useEffect(() => {
    if (!error || !configId) return
    void logFrontendError({
      level: 'warn',
      source: 'composer.selector.loadModels',
      message: `Could not read models for ${configId}: ${error.label}: ${error.detail}`
    })
  }, [error, configId])

  // "Try again" is the user's new intent: drop the recorded failure first so a
  // definite host rejection (AD-5) — which silent seeds never retry — runs again.
  const retry = useCallback(() => {
    if (key) useAcpStore.getState().cancelPreparedChat(key)
    prepare()
  }, [key, prepare])

  return {
    catalog: known ?? null,
    loading: loading && !known,
    error: known ? null : error,
    retry
  }
}
