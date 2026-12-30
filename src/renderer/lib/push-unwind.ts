import { hasOtherEndpointOwner, type PushStorage } from './push-storage'
import type { PushBrowserSubscription } from './push-support'

export interface PushUnwindTransport {
  pushUnsubscribe(payload: { id: string }): Promise<unknown>
}

/**
 * Compensate for a browser subscription that was registered with a host but
 * could not be recorded locally: revoke the host registration and drop the
 * browser endpoint, so push cannot keep delivering after the UI reports off.
 *
 * The browser endpoint is only unsubscribed when no other host record owns it;
 * same-VAPID hosts can share one endpoint and must keep receiving.
 */
export async function unwindUnsavedSubscription(input: {
  transport: PushUnwindTransport
  storage: PushStorage | null
  hostId: string
  registeredId: string
  endpoint: string
  browserSub: PushBrowserSubscription
}): Promise<void> {
  try {
    await input.transport.pushUnsubscribe({ id: input.registeredId })
  } catch {
    // Host registration already gone or unreachable; still clean the browser.
  }
  if (hasOtherEndpointOwner(input.storage, input.hostId, input.endpoint)) return
  try {
    await input.browserSub.unsubscribe()
  } catch {
    // Best effort; the host no longer has a record for this endpoint.
  }
}
