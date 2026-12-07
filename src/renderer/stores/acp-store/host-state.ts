import type { StoreApi } from 'zustand'
import { getActiveHostId, onHostChange } from '@/lib/host-context'
import { logFrontendError } from '@/lib/log-api'
import {
  activeWirePromptTurns,
  busyQueueRetries,
  echoedWirePromptTurns,
  historySeqWatermarks,
  sessionReopenGenerations
} from './shared-state'
import type { AcpState } from './types'

/** ACP data belongs to its host; actions and the external terminal store do not. */
export function isolateAcpHostState(
  store: Pick<StoreApi<AcpState>, 'getState' | 'setState'>,
  hooks: { suspendHistory?: () => void; resumeBusyRetry?: (id: string) => void } = {}
): () => void {
  const data = (state: AcpState): Partial<AcpState> =>
    Object.fromEntries(Object.entries(state).filter(([, value]) => typeof value !== 'function'))
  const empty = data(store.getState())
  const snapshots = new Map<string, Partial<AcpState>>()
  const maps = [
    activeWirePromptTurns,
    echoedWirePromptTurns,
    historySeqWatermarks,
    sessionReopenGenerations
  ]
  const mapSnapshots = new Map<string, Array<Map<string, string | number>>>()
  const retries = new Map<string, Map<string, { attempts: number; timer: null }>>()
  let host = getActiveHostId()
  return onHostChange(() => {
    const next = getActiveHostId()
    hooks.suspendHistory?.()
    snapshots.set(host, data(store.getState()))
    mapSnapshots.set(
      host,
      maps.map((map) => new Map<string, string | number>(map))
    )
    // These timers close over session ids. An old timer must never flush a
    // colliding id on the newly selected host.
    retries.set(
      host,
      new Map(
        [...busyQueueRetries].map(([id, retry]) => [id, { attempts: retry.attempts, timer: null }])
      )
    )
    for (const retry of busyQueueRetries.values()) {
      if (retry.timer) clearTimeout(retry.timer)
    }
    busyQueueRetries.clear()
    maps.forEach((map, index) => {
      map.clear()
      for (const [id, value] of mapSnapshots.get(next)?.[index] ?? []) {
        // Each slot restores only the same map's entries.
        ;(map as Map<string, string | number>).set(id, value)
      }
    })
    host = next
    store.setState(snapshots.get(next) ?? empty)
    for (const [id, retry] of retries.get(next) ?? []) {
      busyQueueRetries.set(id, retry)
      hooks.resumeBusyRetry?.(id)
    }
    void logFrontendError({
      level: 'info',
      source: 'acp.hostState',
      message: 'Switched host-scoped ACP live state'
    })
  })
}
