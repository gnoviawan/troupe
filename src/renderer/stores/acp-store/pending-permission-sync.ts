/**
 * Issue #1595: install the host's still-pending approvals, questions and
 * elicitations of a session after a (re)subscribe. A `permission_request` is
 * not in the durable log, and a replayed question or elicitation below the
 * history watermark is dropped as history, so a client that reconnects or
 * reopens mid-turn would otherwise never render the prompt again while the
 * turn waits on it.
 *
 * Each host list is authoritative for its kind and session: a listed request
 * missing from the store is added, and a stored one the host no longer lists
 * (answered from another client, or released) is dropped. A kind the reply
 * carried no list for is left alone.
 */

import type { SessionId } from '@/lib/acp-api'
import type { PendingPromptKind, PendingPrompts } from '@/lib/acp-transport/pending-permissions'
import { logFrontendError } from '@/lib/log-api'
import type { AcpState } from './types'

/** Browser and Computer Use requests have a list and stores of their own. */
type AnsweringKind = PendingPromptKind | 'consents'

/**
 * Per kind, the ids whose answer is on its way to the host. The store drops a
 * request optimistically when it is answered; a pending list taken before the
 * host processed that answer must not bring it back.
 */
const answering: Record<AnsweringKind, Set<string>> = {
  permissions: new Set(),
  questions: new Set(),
  elicitations: new Set(),
  mcpInstalls: new Set(),
  consents: new Set()
}

/** Requests the host closed while their answer was on its way. */
const closedMeanwhile = new Set<string>()
/**
 * Requests the host closed, newest last. Its close can overtake a list it was
 * still in, and an id is never used again.
 */
const closedRequests = new Set<string>()
const MAX_CLOSED_REQUESTS = 512
/** The session of each request whose answer is on its way. */
const answeringSession: Record<AnsweringKind, Map<string, SessionId>> = {
  permissions: new Map(),
  questions: new Map(),
  elicitations: new Map(),
  mcpInstalls: new Map(),
  consents: new Map()
}

export function isAnswering(kind: AnsweringKind, id: string): boolean {
  return answering[kind].has(id)
}

export function isRequestClosed(id: string): boolean {
  return closedRequests.has(id)
}

export function resetClosedRequestsForTesting(): void {
  closedRequests.clear()
}

export function noteAnswering(kind: AnsweringKind, id: string, sessionId?: SessionId): void {
  answering[kind].add(id)
  if (sessionId !== undefined) answeringSession[kind].set(id, sessionId)
}

export function forgetAnswering(kind: AnsweringKind, id: string): void {
  answering[kind].delete(id)
  answeringSession[kind].delete(id)
  closedMeanwhile.delete(id)
}

/** The host no longer waits for a request: an answer that fails leaves it gone. */
export function noteRequestClosed(kind: AnsweringKind, id: string): void {
  closedRequests.delete(id)
  closedRequests.add(id)
  if (closedRequests.size > MAX_CLOSED_REQUESTS) {
    for (const oldest of closedRequests) {
      closedRequests.delete(oldest)
      break
    }
  }
  if (answering[kind].has(id)) closedMeanwhile.add(id)
}

/** The host's list leaves these out: an answer that fails brings none back. */
export function noteUnlistedClosed(
  kind: AnsweringKind,
  sessionId: SessionId,
  listed: ReadonlySet<string>
): void {
  for (const [id, session] of answeringSession[kind]) {
    if (session === sessionId && !listed.has(id)) noteRequestClosed(kind, id)
  }
}

/** Whether the host closed this request while its answer was on its way. */
export function closedWhileAnswering(id: string): boolean {
  return closedMeanwhile.has(id)
}

type StoreGet = () => AcpState
type StoreSet = (fn: (state: AcpState) => Partial<AcpState>) => void

const STORE_KEY = {
  permissions: 'pendingPermissions',
  questions: 'pendingQuestions',
  elicitations: 'pendingElicitations',
  mcpInstalls: 'pendingMcpInstalls'
} as const satisfies Record<PendingPromptKind, keyof AcpState>

/** Drop the session's stored requests of `kind` whose ids the host list leaves out. */
function dropUnlisted(
  set: StoreSet,
  sessionId: SessionId,
  kind: PendingPromptKind,
  listed: ReadonlySet<string>
): void {
  const key = STORE_KEY[kind]
  let dropped = 0
  set((state) => {
    const stored: Record<string, { sessionId: string; result?: unknown }> = state[key] ?? {}
    const stale = Object.keys(stored).filter((id) => {
      const entry = stored[id]
      if (entry.sessionId !== sessionId || listed.has(id)) return false
      // A finished install card keeps its next steps until the user dismisses it.
      if (kind === 'mcpInstalls' && entry.result != null) return false
      return true
    })
    if (stale.length === 0) return {}
    dropped = stale.length
    const next = { ...stored }
    for (const id of stale) delete next[id]
    return { [key]: next }
  })
  if (dropped > 0) {
    void logFrontendError({
      level: 'info',
      source: 'acp.pendingPrompts',
      message: `Session ${sessionId} dropped ${dropped} pending ${kind} the host no longer holds`
    })
  }
}

function syncKind<T>(
  set: StoreSet,
  sessionId: SessionId,
  kind: PendingPromptKind,
  requests: readonly T[],
  idOf: (request: T) => string,
  install: (request: T) => void
): void {
  const listed = new Set(requests.map(idOf))
  dropUnlisted(set, sessionId, kind, listed)
  noteUnlistedClosed(kind, sessionId, listed)
  for (const request of requests) {
    if (answering[kind].has(idOf(request)) || isRequestClosed(idOf(request))) continue
    // No event seq: the host list is current, so the history watermark must
    // not read it as already covered. An existing entry is kept as is.
    install(request)
  }
}

export function syncPendingPrompts(
  get: StoreGet,
  set: StoreSet,
  sessionId: SessionId,
  prompts: PendingPrompts
): void {
  if (prompts.permissions) {
    syncKind(
      set,
      sessionId,
      'permissions',
      prompts.permissions,
      (request) => request.requestId,
      (request) => get()._onPermissionRequest(request)
    )
  }
  if (prompts.questions) {
    syncKind(
      set,
      sessionId,
      'questions',
      prompts.questions,
      (request) => request.questionId,
      (request) => get()._onQuestionRequest(request)
    )
  }
  if (prompts.elicitations) {
    syncKind(
      set,
      sessionId,
      'elicitations',
      prompts.elicitations,
      (request) => request.requestId,
      (request) => get()._onElicitationRequest(request)
    )
  }
  if (prompts.mcpInstalls) {
    syncKind(
      set,
      sessionId,
      'mcpInstalls',
      prompts.mcpInstalls,
      (request) => request.requestId,
      (request) => get()._onMcpInstallRequest(request)
    )
  }
}
