import type {
  PushConfigReply,
  PushSubscribePayload,
  PushSubscribeReply,
  PushUnsubscribePayload,
  PushUnsubscribeReply
} from '@shared/types/generated/protocol'
import type { PushState, PushSupportEnv } from './push-support'

export interface PushHostRef {
  hostId: string
  hostName: string
}

export interface PushStatus {
  state: PushState
  hideContent: boolean
  subscriptionId: string | null
  message?: string
  errorCode?: string
  /** Another host currently owns this browser origin's PushManager subscription. */
  activeOtherHost?: PushHostRef
  /** This host's previous subscription was replaced by another host on this browser. */
  supersededBy?: PushHostRef
  /** Subscribing would revoke another host's different-VAPID subscription; confirm first. */
  needsMoveConfirmation?: boolean
  /** A confirmed move failed and the previous host was restored; show a Retry action. */
  retryMove?: boolean
  /** Move and rollback both failed; both hosts are off until the user turns push on again. */
  bothOff?: boolean
}

export interface PushClientTransport {
  pushConfig(): Promise<PushConfigReply>
  pushSubscribe(payload: PushSubscribePayload): Promise<PushSubscribeReply>
  pushUnsubscribe(payload: PushUnsubscribePayload): Promise<PushUnsubscribeReply>
  getAuthenticatedHostId?(): string | null
}

export interface PushEnvironment extends PushSupportEnv {
  transport?: PushClientTransport | null
}
