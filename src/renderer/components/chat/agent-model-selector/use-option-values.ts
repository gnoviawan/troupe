import type { IpcResult } from '@shared/types/ipc.types'
import type { PersistedRejectedOptionValues } from '@shared/types/persistence.types'
import { PersistenceKeys } from '@shared/types/persistence.types'
import { useEffect, useState } from 'react'
import type { SessionConfigOption } from '@/lib/acp-api'
import { isOutcomeUncertainError } from '@/lib/acp-transport/types'
import { persistenceApi } from '@/lib/api'
import { logFrontendError } from '@/lib/log-api'

export const REJECTED_TITLE = 'Not available for this agent'

/**
 * Serialized read-modify-write chain per agent config for persisted option
 * rejections: a closure-local record is NOT a queue — two concurrent
 * persistRejection calls could still race their reads and the last write
 * would lose the first value (review). Mirrors composerOptionQueues.
 */
const rejectionWriteQueues = new Map<string, Promise<void>>()

/** A refusal whose save could not read the stored record yet, per persistence key. */
interface QueuedRejection {
  optionId: string
  value: string
}

/**
 * Refusals waiting to be merged into the stored record, per persistence key.
 * A read that fails must never be written back as the record: doing so would
 * replace every refusal stored for the agent with the value just refused
 * (#2764). The values stay here and merge into the record on the next
 * successful read (the next refusal, or the panel's effect read).
 */
const queuedRejections = new Map<string, QueuedRejection[]>()

function queueRejection(key: string, optionId: string, value: string): void {
  const queued = queuedRejections.get(key) ?? []
  if (!queued.some((r) => r.optionId === optionId && r.value === value)) {
    queued.push({ optionId, value })
  }
  queuedRejections.set(key, queued)
}

/** Hands `taken` back to the queue, keeping any refusals queued meanwhile. */
function requeueRejections(key: string, taken: QueuedRejection[]): void {
  const queued = queuedRejections.get(key) ?? []
  const merged = [...taken]
  for (const rejection of queued) {
    if (!merged.some((r) => r.optionId === rejection.optionId && r.value === rejection.value)) {
      merged.push(rejection)
    }
  }
  queuedRejections.set(key, merged)
}

/** One read-merge-write of everything queued for `key`. A failed read writes nothing. */
async function saveQueuedRejections(key: string): Promise<void> {
  const waiting = queuedRejections.get(key)
  if (!waiting?.length) return
  queuedRejections.delete(key)

  const record: PersistedRejectedOptionValues = {}
  try {
    const result = await persistenceApi.read<PersistedRejectedOptionValues>(key)
    if (!result.success) {
      // Writing the queued values alone would replace the stored record.
      requeueRejections(key, waiting)
      return
    }
    if (result.data) {
      for (const [id, values] of Object.entries(result.data)) record[id] = [...values]
    }
  } catch {
    requeueRejections(key, waiting)
    return
  }

  for (const { optionId, value } of waiting) {
    const values = new Set(record[optionId] ?? [])
    values.add(value)
    record[optionId] = [...values]
  }

  let failed = false
  try {
    const write = await persistenceApi.write(key, record)
    failed = !write.success
  } catch {
    failed = true
  }
  if (failed) {
    requeueRejections(key, waiting)
    void logFrontendError({
      level: 'warn',
      source: 'selector.rejectedOptionValues',
      message: 'failed to persist a rejected option value (details withheld)'
    })
    return
  }
}

function persistRejection(agentConfigId: string, optionId: string, value: string): void {
  const key = PersistenceKeys.agentRejectedOptionValues(agentConfigId)
  queueRejection(key, optionId, value)
  flushRejections(key)
}

/**
 * Runs the queued refusals for `key` through the serialized chain, so the
 * read-modify-write of one save never races another.
 */
function flushRejections(key: string): void {
  if (!queuedRejections.get(key)?.length) return
  const prev = rejectionWriteQueues.get(key) ?? Promise.resolve()
  // Each write reads the CURRENT stored record inside the chain, so two
  // rejections can never race their reads against each other.
  const next = prev.then(() => saveQueuedRejections(key))
  const chained = next.finally(() => {
    if (rejectionWriteQueues.get(key) === chained) rejectionWriteQueues.delete(key)
  })
  rejectionWriteQueues.set(key, chained)
  next.catch(() => {
    // Observed by the chain itself; nothing further to do.
  })
}

const NONE: Record<string, true> = {}

interface RejectedState {
  agent: string | null
  /** `${optionId}::${value}` keys, for `agent`. */
  rejected: Record<string, true>
}

/** Adds `keys` for `agent`; the side named by `keep` wins a clash. */
function withRejected(
  prev: RejectedState,
  agent: string | null,
  keys: Record<string, true>,
  keep: 'old' | 'new'
): RejectedState {
  const old = prev.agent === agent ? prev.rejected : NONE
  return { agent, rejected: keep === 'old' ? { ...keys, ...old } : { ...old, ...keys } }
}

/**
 * Values of the agent's config options that the agent has rejected. Setting
 * a value the agent rejects (e.g. a tool advertised as a segment — #1480's
 * `web-fetch`) marks it unavailable for the rest of the panel's life AND, per
 * agent config, across sessions, so the panel opens with unavailable values
 * already hidden (maintainer request on #1489). The record follows the agent:
 * one agent's rejections never show on another's options.
 */
export function useRejectedOptionValues(
  agentConfigId: string | null,
  genericOptions: readonly SessionConfigOption[],
  onSetConfig: (configId: string, valueId: string | boolean) => void | Promise<void>
): {
  isRejected: (optionId: string, value: string) => boolean
  /** Sets the value; the promise still rejects for callers that revert. */
  trySet: (optionId: string, value: string | boolean) => Promise<void>
} {
  const [state, setState] = useState<RejectedState>({ agent: agentConfigId, rejected: NONE })
  const rejected = state.agent === agentConfigId ? state.rejected : NONE

  useEffect(() => {
    if (!agentConfigId) return
    let cancelled = false
    void (async () => {
      const key = PersistenceKeys.agentRejectedOptionValues(agentConfigId)
      let result: IpcResult<PersistedRejectedOptionValues> | null = null
      try {
        result = await persistenceApi.read<PersistedRejectedOptionValues>(key)
      } catch {
        // A throw is a failed read, not an unhandled rejection.
        result = null
      }
      if (cancelled) return
      if (!result?.success) return
      // A refusal whose save read failed merges into the record now that this read
      // succeeded (#2764).
      flushRejections(key)
      if (!result.data) return
      // Drop entries for options the agent no longer advertises.
      const advertised = new Set(genericOptions.map((o) => o.id))
      const flat: Record<string, true> = {}
      for (const [optionId, values] of Object.entries(result.data)) {
        if (!advertised.has(optionId)) continue
        for (const v of values) flat[`${optionId}::${v}`] = true
      }
      // Merge, never replace: this effect re-runs whenever the parent passes a
      // new genericOptions array reference, and a replace would drop
      // rejections already recorded in this panel instance (review).
      setState((prev) => withRejected(prev, agentConfigId, flat, 'old'))
    })()
    return () => {
      cancelled = true
    }
  }, [agentConfigId, genericOptions])

  const trySet = (optionId: string, value: string | boolean): Promise<void> => {
    const agent = agentConfigId
    const attempt = Promise.resolve(onSetConfig(optionId, value))
    // Observe the failure to hide the value (now and on the next open); the
    // rejection still propagates to callers that hold the promise (boolean
    // switch revert).
    void attempt.catch((error: unknown) => {
      // Only an EXPLICIT agent rejection marks the value unavailable. A
      // transport failure (disconnect/timeout/outcome-unknown) says nothing
      // about the value — hiding it would bury a valid pick (review).
      if (isOutcomeUncertainError(error)) return
      setState((prev) =>
        withRejected(prev, agent, { [`${optionId}::${String(value)}`]: true }, 'new')
      )
      if (agent && typeof value === 'string') persistRejection(agent, optionId, value)
    })
    return attempt
  }

  return {
    isRejected: (optionId, value) => rejected[`${optionId}::${value}`] === true,
    trySet
  }
}

/**
 * An on/off value that flips at once and reverts if the set is rejected.
 * The (already-toasted) rejection is swallowed after the revert; a boolean
 * cannot be marked per-value unavailable.
 */
export function useOptimisticSwitch(
  advertised: boolean,
  onToggle: (value: boolean) => void | Promise<void>
): [on: boolean, toggle: (value: boolean) => void] {
  const [optimistic, setOptimistic] = useState<boolean | null>(null)
  const toggle = (value: boolean): void => {
    setOptimistic(value)
    void Promise.resolve(onToggle(value))
      .catch(() => undefined)
      .finally(() => setOptimistic(null))
  }
  return [optimistic ?? advertised, toggle]
}
