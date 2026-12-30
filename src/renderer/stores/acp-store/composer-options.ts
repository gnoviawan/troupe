import { type PersistedComposerOptions, PersistenceKeys } from '@shared/types/persistence.types'
import {
  MODE_CATEGORY,
  MODEL_CATEGORY,
  storedConfigValue
} from '@/components/chat/chat-input-bar-config'
import type { SessionConfigOption, SessionId } from '@/lib/acp-api'
import { persistenceApi } from '@/lib/api'
import { logFrontendError } from '@/lib/log-api'
import { ephemeralSessionIds } from './ephemeral-ids'

/** Option values by option id, as stored: booleans are `"true"` / `"false"`. */
export type OptionValues = Record<string, string>

/**
 * Persist composer selections (model/mode/config) per agent-config-id via
 * `persistenceApi` (debounced). Called from the store setters so running-chatbox
 * selection changes are captured regardless of which surface triggered them.
 * Merges the patch into the existing record (not a full overwrite) so a
 * single-field change (e.g. config) doesn't wipe the persisted model. Skips
 * ephemeral/warm-pool sessions so agent defaults don't overwrite the user's
 * real last selection. Best-effort — a persistence failure logs a warn and
 * does not throw (the selection still applied to the live session).
 *
 * ## Concurrency: per-key serialization
 *
 * Each call does read-merge-write. Without serialization, two concurrent
 * calls (e.g. setModel + setMode firing in the same tick) can both read the
 * same prior record, then the second write overwrites the first's field. The
 * `composerOptionQueues` map chains promises per key so each patch reads the
 * latest in-flight record immediately before writing.
 */
export const composerOptionQueues = new Map<string, Promise<void>>()

/**
 * The newest merged record per key until its debounced write flushes: a read
 * right after a pick sees the pick without waiting out the debounce.
 */
const unflushedRecords = new Map<string, PersistedComposerOptions>()

/** `null`: nothing is saved; `undefined`: the record could not be read. */
async function readRecord(key: string): Promise<PersistedComposerOptions | null | undefined> {
  const unflushed = unflushedRecords.get(key)
  if (unflushed) return unflushed
  const result = await persistenceApi.read<PersistedComposerOptions>(key)
  if (result.success) return result.data ?? null
  return result.code === 'KEY_NOT_FOUND' ? null : undefined
}

function warnPersistFailure(configId: string, err: unknown): void {
  void logFrontendError({
    level: 'warn',
    source: 'acp-store.persistComposerOptions',
    message: `persist failed for ${configId}: ${err instanceof Error ? err.message : String(err)}`
  })
}

/** `patch` over `existing`: the picks it doesn't name stay. */
function mergeComposerOptions(
  existing: PersistedComposerOptions,
  patch: PersistedComposerOptions
): PersistedComposerOptions {
  // An undefined patch field is "not part of this pick", never a reset: an
  // armed-switch effort change must not wipe the saved model.
  const merged: PersistedComposerOptions = { ...existing }
  for (const k of Object.keys(patch) as (keyof PersistedComposerOptions)[]) {
    if (patch[k] !== undefined) Object.assign(merged, { [k]: patch[k] })
  }
  // Deep-merge configValues so a single config change doesn't wipe
  // sibling config values persisted from a prior selection.
  if (existing.configValues && patch.configValues) {
    merged.configValues = { ...existing.configValues, ...patch.configValues }
  }
  // Per model too: an effort change on one model keeps the others' values.
  if (existing.modelValues && patch.modelValues) {
    const modelValues = { ...existing.modelValues }
    for (const [modelId, values] of Object.entries(patch.modelValues)) {
      modelValues[modelId] = { ...modelValues[modelId], ...values }
    }
    merged.modelValues = modelValues
  }
  return merged
}

/**
 * What each chat was set to itself: the agent's saved picks when the chat
 * started (`record`, once read), and what was picked in the chat since. The
 * agent's record holds the pick made last in any of its chats, so a chat put
 * back to that would take over another chat's model (#3629). Rune does the
 * same (`own_options.rs`).
 */
const ownOptions = new Map<
  SessionId,
  { record?: PersistedComposerOptions; picked: PersistedComposerOptions }
>()

/** Something was picked in the chat. */
export function noteOwnPick(sessionId: SessionId, patch: PersistedComposerOptions): void {
  const own = ownOptions.get(sessionId) ?? { picked: {} }
  if (own.record) own.record = mergeComposerOptions(own.record, patch)
  else own.picked = mergeComposerOptions(own.picked, patch)
  ownOptions.set(sessionId, own)
}

/** The chat's own picks, once the agent's record it starts from was read. */
export function ownComposerOptions(sessionId: SessionId): PersistedComposerOptions | undefined {
  return ownOptions.get(sessionId)?.record
}

/** The chat starts from the agent's record `saved`; the first one counts. */
export function startOwnOptions(
  sessionId: SessionId,
  saved: PersistedComposerOptions | null
): PersistedComposerOptions {
  const own = ownOptions.get(sessionId) ?? { picked: {} }
  const record = own.record ?? mergeComposerOptions(saved ?? {}, own.picked)
  ownOptions.set(sessionId, { ...own, record })
  return record
}

export function persistComposerOptions(
  configId: string,
  patch: PersistedComposerOptions,
  sessionId?: SessionId
): void {
  if (sessionId && ephemeralSessionIds.has(sessionId)) return
  const key = PersistenceKeys.lastComposerOptions(configId)
  const prev = composerOptionQueues.get(key) ?? Promise.resolve()
  const next = prev.then(async () => {
    const existing = (await readRecord(key)) ?? {}
    const merged = mergeComposerOptions(existing, patch)
    unflushedRecords.set(key, merged)
    void Promise.resolve()
      .then(() => persistenceApi.writeDebounced(key, merged))
      .catch((err: unknown) => warnPersistFailure(configId, err))
      .finally(() => {
        if (unflushedRecords.get(key) === merged) unflushedRecords.delete(key)
      })
  })
  composerOptionQueues.set(key, next)
  next.catch((err) => warnPersistFailure(configId, err))
  // Clean up the queue entry once settled to avoid unbounded growth.
  next.finally(() => {
    if (composerOptionQueues.get(key) === next) composerOptionQueues.delete(key)
  })
}

/**
 * The saved record for an agent config, including queued and unflushed picks;
 * `undefined` when it could not be read.
 */
export async function readComposerOptions(
  configId: string
): Promise<PersistedComposerOptions | null | undefined> {
  const key = PersistenceKeys.lastComposerOptions(configId)
  const queued = composerOptionQueues.get(key)
  if (queued) await queued.catch(() => {})
  return readRecord(key)
}

/**
 * Effort, Fast and the like: an option whose value belongs to the model it was
 * set on. The model itself and mode (Claude's permission mode is a
 * `mode`-category option) stay agent-wide.
 */
export function isScopedOption(option: SessionConfigOption): boolean {
  return option.category !== MODEL_CATEGORY && option.category !== MODE_CATEGORY
}

/** The entries of `values` whose option `options` lists as scoped; unknown ones are dropped. */
export function scopedValues(
  values: OptionValues,
  options: readonly SessionConfigOption[]
): OptionValues {
  return Object.fromEntries(
    Object.entries(values).filter(([optionId]) => {
      const option = options.find((o) => o.id === optionId)
      return option != null && isScopedOption(option)
    })
  )
}

/**
 * The entries of `values` that stay put across a model pick: mode-category
 * ones. With no options known yet every entry stays, and the live apply skips
 * what the session does not advertise.
 */
export function agentWideValues(
  values: OptionValues,
  options: readonly SessionConfigOption[]
): OptionValues {
  if (options.length === 0) return { ...values }
  return Object.fromEntries(
    Object.entries(values).filter(
      ([optionId]) => options.find((o) => o.id === optionId)?.category === MODE_CATEGORY
    )
  )
}

/**
 * The values saved for `modelId`. A model never tuned, or a record from before
 * per-model values, has none. Entries `options` lists as the model or a mode
 * are agent-wide: an older launcher also saved them per model, where they
 * would undo a later agent-wide pick.
 */
export function savedModelValues(
  saved: PersistedComposerOptions | null | undefined,
  modelId: string | null | undefined,
  options: readonly SessionConfigOption[]
): OptionValues {
  const values = (modelId ? saved?.modelValues?.[modelId] : undefined) ?? {}
  return Object.fromEntries(
    Object.entries(values).filter(([optionId]) => {
      const option = options.find((o) => o.id === optionId)
      return option == null || isScopedOption(option)
    })
  )
}

/**
 * The flat saved values that do not follow the model: mode-category ones, or
 * every non-model value on a record from before per-model values. Before any
 * option is known (a cold start) the kinds are guessed: the model's own entry
 * holds the saved model, and a per-model record lists its scoped ids under
 * `modelValues`. The live apply skips what the session does not advertise.
 */
export function savedAgentWideValues(
  saved: PersistedComposerOptions | null | undefined,
  options: readonly SessionConfigOption[]
): OptionValues {
  const scopedIds = new Set(Object.values(saved?.modelValues ?? {}).flatMap(Object.keys))
  const values: OptionValues = {}
  for (const [optionId, value] of Object.entries(saved?.configValues ?? {})) {
    if (options.length === 0) {
      if (value !== saved?.modelId && !scopedIds.has(optionId)) values[optionId] = value
      continue
    }
    const option = options.find((o) => o.id === optionId)
    if (!option || option.category === MODEL_CATEGORY) continue
    if (saved?.modelValues && isScopedOption(option)) continue
    values[optionId] = value
  }
  return values
}

/** `values` without the entries `options` lists as scoped; unknown ones stay. */
export function unscopedValues(
  values: OptionValues,
  options: readonly SessionConfigOption[]
): OptionValues {
  return Object.fromEntries(
    Object.entries(values).filter(([optionId]) => {
      const option = options.find((o) => o.id === optionId)
      return option == null || !isScopedOption(option)
    })
  )
}

/** The `modelValues` patch that remembers the scoped entries of `values` for `modelId`. */
export function modelValuesPatch(
  modelId: string | null | undefined,
  values: OptionValues,
  options: readonly SessionConfigOption[]
): Pick<PersistedComposerOptions, 'modelValues'> {
  const own = scopedValues(values, options)
  if (!modelId || Object.keys(own).length === 0) return {}
  return { modelValues: { [modelId]: own } }
}

/** The current value of every scoped option: what a favorite snapshots. */
export function liveOptionValues(options: readonly SessionConfigOption[]): OptionValues {
  const values: OptionValues = {}
  for (const option of options) {
    if (!isScopedOption(option)) continue
    const stored = storedConfigValue(option)
    if (stored != null) values[option.id] = stored
  }
  return values
}

/**
 * Reopened chats put back on their own model and values. The agent-wide
 * reapply leaves a chat alone while its restore runs and once it succeeded.
 */
export const reopenRestores = new Map<SessionId, 'restoring' | 'restored'>()

/**
 * Options the user set on a chat while its reopen restore ran: the restore
 * leaves them as the user set them.
 */
const restoreUserPicks = new Map<SessionId, Set<string>>()

/**
 * By chat, the user's picks its agent hasn't answered, in the order sent; a
 * model pick with its model. No reapply runs beside one: it would start from
 * the values before the pick and undo it (#3637). Rune: `picks_on_the_way.rs`.
 */
const picksOnTheWay = new Map<SessionId, SentPick[]>()

/** What a pick sets: a model, an option, or the option of the model. */
export interface SentPick {
  modelId?: string
  optionId?: string
  /**
   * The app sent it by itself, as a restore or a reapply does with a model. It
   * holds up nothing, but the chat will be on its model.
   */
  own?: true
}

/** A user pick is sent; call the result once it has its answer. */
export function notePickSent(sessionId: SessionId, pick: SentPick): () => void {
  picksOnTheWay.set(sessionId, [...(picksOnTheWay.get(sessionId) ?? []), pick])
  return () => {
    const rest = (picksOnTheWay.get(sessionId) ?? []).filter((other) => other !== pick)
    if (rest.length > 0) picksOnTheWay.set(sessionId, rest)
    else picksOnTheWay.delete(sessionId)
  }
}

export function pickOnTheWay(sessionId: SessionId): boolean {
  return (picksOnTheWay.get(sessionId) ?? []).some((pick) => !pick.own)
}

/** The chat doesn't show yet what the user set the option to. */
export function optionOnTheWay(sessionId: SessionId, optionId: string): boolean {
  return (picksOnTheWay.get(sessionId) ?? []).some(
    (pick) => !pick.own && pick.optionId === optionId
  )
}

/** The models of the picks on the way, in the order the agent gets them. */
export function modelsOnTheWay(sessionId: SessionId): string[] {
  return (picksOnTheWay.get(sessionId) ?? []).flatMap((pick) => pick.modelId ?? [])
}

/**
 * The options the user set while a model pick runs: it doesn't bring their
 * saved values back. `early` ones were set before `modelDone`. `newer`
 * values the agent took from the user on the picked model meanwhile; they go
 * before the saved ones. Rune: `Kind::Pick` in `restore.rs`.
 */
export interface KeptFromPick {
  modelId: string
  /** The user chose the pick's values too. */
  favorite: boolean
  /** Its model is sent, or the chat was on it already. */
  modelDone: boolean
  options: Set<string>
  early: Set<string>
  newer: Record<string, string>
}

const keptFromModelPicks = new Map<SessionId, Set<KeptFromPick>>()

export async function keepingUserPicks(
  sessionId: SessionId,
  pick: Pick<KeptFromPick, 'modelId' | 'favorite'>,
  run: (kept: KeptFromPick) => Promise<void>
): Promise<void> {
  const kept: KeptFromPick = {
    ...pick,
    modelDone: false,
    options: new Set(),
    early: new Set(),
    newer: {}
  }
  const running = keptFromModelPicks.get(sessionId) ?? new Set()
  keptFromModelPicks.set(sessionId, running.add(kept))
  try {
    await run(kept)
  } finally {
    running.delete(kept)
    if (running.size === 0 && keptFromModelPicks.get(sessionId) === running) {
      keptFromModelPicks.delete(sessionId)
    }
  }
}

/** Note a user pick for the model picks and the reopen restore that run on the chat. */
export function noteUserPick(sessionId: SessionId, optionId: string): void {
  for (const kept of keptFromModelPicks.get(sessionId) ?? []) {
    ;(kept.modelDone ? kept.options : kept.early).add(optionId)
  }
  if (reopenRestores.get(sessionId) !== 'restoring') return
  const picks = restoreUserPicks.get(sessionId) ?? new Set<string>()
  picks.add(optionId)
  restoreUserPicks.set(sessionId, picks)
}

/**
 * The agent took a value of the user that is saved for a model. A pick of that
 * model brings it, not the older one it read; a favorite's own is newer, unless
 * the user set the option after it.
 */
export function noteNewerValues(
  sessionId: SessionId,
  modelValues: PersistedComposerOptions['modelValues']
): void {
  for (const kept of keptFromModelPicks.get(sessionId) ?? []) {
    for (const [optionId, stored] of Object.entries(modelValues?.[kept.modelId] ?? {})) {
      if (!kept.favorite || kept.early.has(optionId)) kept.newer[optionId] = stored
    }
  }
}

export function userPickedDuringRestore(sessionId: SessionId, optionId: string): boolean {
  return restoreUserPicks.get(sessionId)?.has(optionId) ?? false
}

export function endRestoreUserPicks(sessionId: SessionId): void {
  restoreUserPicks.delete(sessionId)
}

/**
 * Each chat's newest in-flight model pick (`pickModel`) and armed-switch
 * model pick: an older pick stops at its next step. An entry exists only
 * while its pick runs.
 */
export const latestModelPick = new Map<SessionId, number>()
export const latestArmedPick = new Map<SessionId, number>()
let pickSeq = 0

export function nextPickSeq(): number {
  pickSeq += 1
  return pickSeq
}

/** Warn keys already logged, so reapply (run on every options event) logs once. */
const warnedOnce = new Set<string>()

export function warnOnce(sessionId: SessionId, key: string, source: string, message: string): void {
  const warnKey = `${sessionId}\0${key}`
  if (warnedOnce.has(warnKey)) return
  warnedOnce.add(warnKey)
  void logFrontendError({ level: 'warn', source, message })
}

/** Drop a removed session's restore mark, pick marks and warn keys. */
export function forgetComposerSession(sessionId: SessionId): void {
  reopenRestores.delete(sessionId)
  ownOptions.delete(sessionId)
  restoreUserPicks.delete(sessionId)
  picksOnTheWay.delete(sessionId)
  keptFromModelPicks.delete(sessionId)
  latestModelPick.delete(sessionId)
  latestArmedPick.delete(sessionId)
  const prefix = `${sessionId}\0`
  for (const key of warnedOnce) if (key.startsWith(prefix)) warnedOnce.delete(key)
}

export function _resetComposerSessionsForTesting(): void {
  reopenRestores.clear()
  ownOptions.clear()
  restoreUserPicks.clear()
  picksOnTheWay.clear()
  keptFromModelPicks.clear()
  latestModelPick.clear()
  latestArmedPick.clear()
  unflushedRecords.clear()
  warnedOnce.clear()
}
