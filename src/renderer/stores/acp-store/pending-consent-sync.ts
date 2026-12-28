/**
 * Install the host's open browser and Computer Use requests of a session after
 * a (re)subscribe (issue #3596), as `syncPendingPrompts` does for the agent's
 * approvals. They ride `permission_request` too, but their cards live in other
 * stores and the host lists them apart.
 */

import type { SessionId } from '@/lib/acp-api'
import type { HostConsentRequest } from '@/lib/acp-transport/pending-permissions'
import { logFrontendError } from '@/lib/log-api'
import { useComuControlStore } from '../comu-control-store'
import { isAnswering, isRequestClosed, noteUnlistedClosed } from './pending-permission-sync'
import type { AcpState } from './types'

type StoreGet = () => AcpState
type StoreSet = (fn: (state: AcpState) => Partial<AcpState>) => void

export function syncPendingConsents(
  get: StoreGet,
  set: StoreSet,
  sessionId: SessionId,
  requests: readonly HostConsentRequest[]
): void {
  const listed = new Set(requests.map((request) => request.requestId))
  const stale = (tickets: Readonly<Record<string, { sessionId: string }>>): string[] =>
    Object.keys(tickets).filter((id) => tickets[id].sessionId === sessionId && !listed.has(id))

  const staleBrowser = stale(get().pendingBrowserConsents)
  if (staleBrowser.length > 0) {
    set((state) => {
      const pendingBrowserConsents = { ...state.pendingBrowserConsents }
      for (const id of staleBrowser) delete pendingBrowserConsents[id]
      return { pendingBrowserConsents }
    })
  }
  const comu = useComuControlStore.getState()
  const staleComu = stale(comu.pendingConsents)
  for (const id of staleComu) comu.removePendingConsent(id)
  noteUnlistedClosed('consents', sessionId, listed)

  const shown = {
    ...get().pendingBrowserConsents,
    ...useComuControlStore.getState().pendingConsents
  }
  const missing = requests.filter(
    ({ requestId }) =>
      !shown[requestId] && !isAnswering('consents', requestId) && !isRequestClosed(requestId)
  )
  // No event seq: the host list is current, so the history watermark must not
  // read it as already covered.
  for (const request of missing) get()._onPermissionRequest(request)

  const dropped = staleBrowser.length + staleComu.length
  if (dropped > 0 || missing.length > 0) {
    void logFrontendError({
      level: 'info',
      source: 'acp.pendingConsents',
      message: `Session ${sessionId} restored ${missing.length} and dropped ${dropped} browser or Computer Use requests`
    })
  }
}
