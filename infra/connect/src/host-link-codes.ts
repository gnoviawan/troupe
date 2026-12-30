import { atRestSecretMaterial, type ConnectRuntime, jsonResponse, requireSessionUser } from './app'
import { mapHostConflictError } from './app-hosts'
import { encryptSecretAtRest, randomToken, sha256B64Url } from './crypto'
import { linkRequestAllowsLogin } from './store-core'
import { recordConnectEvent } from './telemetry'
import type { ConnectUser, HostLinkRequestRecord } from './types'
import { HOST_LINK_CODE_TTL_MS, MAX_HOST_REQUEST_ATTEMPTS } from './types'

const MAX_LINK_CODE_LENGTH = 128

/**
 * Failed link-code lookups per account, in memory on the control-plane object.
 * The same budget as a 6-digit request's wrong-code attempts, over one code lifetime.
 */
export class LinkCodeFailureLimiter {
  private readonly failures = new Map<number, number[]>()

  constructor(
    private readonly maxFailures = MAX_HOST_REQUEST_ATTEMPTS,
    private readonly windowMs = HOST_LINK_CODE_TTL_MS
  ) {}

  isBlocked(githubUserId: number, nowMs: number): boolean {
    return this.recent(githubUserId, nowMs).length >= this.maxFailures
  }

  recordFailure(githubUserId: number, nowMs: number): void {
    this.failures.set(githubUserId, [...this.recent(githubUserId, nowMs), nowMs])
  }

  private recent(githubUserId: number, nowMs: number): number[] {
    const kept = (this.failures.get(githubUserId) ?? []).filter((t) => nowMs - t < this.windowMs)
    if (kept.length === 0) this.failures.delete(githubUserId)
    else this.failures.set(githubUserId, kept)
    return kept
  }
}

type ResolvedLinkCode =
  | { ok: true; user: ConnectUser; req: HostLinkRequestRecord; linkCodeHash: string }
  | { ok: false; response: Response }

/**
 * Shared gate for lookup and redeem: a session, the failure budget, then a
 * code that names a request this account may redeem. A code meant for another
 * account answers exactly like an unknown one.
 */
async function resolveLinkCode(
  rt: ConnectRuntime,
  request: Request,
  nowMs: number
): Promise<ResolvedLinkCode> {
  const user = await requireSessionUser(rt, request, nowMs)
  if (!user) {
    return {
      ok: false,
      response: jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })
    }
  }
  if (rt.linkCodeFailures.isBlocked(user.githubUserId, nowMs)) {
    console.warn(`host link code attempts throttled for account ${user.githubUserId}`)
    return {
      ok: false,
      response: jsonResponse(request, 429, {
        error: 'Too many invalid link codes; wait a few minutes and try again',
        code: 'TOO_MANY_ATTEMPTS'
      })
    }
  }
  const body = (await request.json().catch(() => ({}))) as { code?: unknown }
  const code = typeof body.code === 'string' ? body.code.trim() : ''
  if (!code || code.length > MAX_LINK_CODE_LENGTH) {
    return {
      ok: false,
      response: jsonResponse(request, 400, { error: 'Missing link code', code: 'CODE_REQUIRED' })
    }
  }
  const linkCodeHash = await sha256B64Url(code)
  const req = rt.store.getHostLinkRequestByLinkCodeHash(linkCodeHash)
  if (!req || !linkRequestAllowsLogin(req, user.githubLogin)) {
    rt.linkCodeFailures.recordFailure(user.githubUserId, nowMs)
    return {
      ok: false,
      response: jsonResponse(request, 404, { error: 'Link not found', code: 'NOT_FOUND' })
    }
  }
  if (req.status !== 'pending' || req.expiresAtMs < nowMs) {
    return { ok: false, response: expiredResponse(request) }
  }
  return { ok: true, user, req, linkCodeHash }
}

function expiredResponse(request: Request): Response {
  return jsonResponse(request, 410, {
    error: 'This link expired or was already used',
    code: 'REQUEST_EXPIRED'
  })
}

/** What the confirmation page shows before the explicit Link click. Never links. */
export async function handleLookupHostLinkCode(
  rt: ConnectRuntime,
  request: Request,
  nowMs: number
): Promise<Response> {
  const resolved = await resolveLinkCode(rt, request, nowMs)
  if (!resolved.ok) return resolved.response
  const { req } = resolved
  return jsonResponse(request, 200, {
    hostId: req.hostId,
    displayName: req.displayName,
    expiresAtMs: req.expiresAtMs,
    targetGithubLogin: req.targetGithubLogin
  })
}

export async function handleRedeemHostLinkCode(
  rt: ConnectRuntime,
  request: Request,
  nowMs: number
): Promise<Response> {
  const resolved = await resolveLinkCode(rt, request, nowMs)
  if (!resolved.ok) return resolved.response
  const { user, req, linkCodeHash } = resolved

  const hostLinkToken = `thl_${randomToken(32)}`
  const hostLinkTokenHash = await sha256B64Url(hostLinkToken)
  const encryptedHostLinkToken =
    (await encryptSecretAtRest(hostLinkToken, atRestSecretMaterial(rt))) ?? hostLinkToken

  return rt.hostLocks.run(req.hostId, async () => {
    try {
      const res = rt.store.redeemHostLinkCode({
        linkCodeHash,
        githubUserId: user.githubUserId,
        githubLogin: user.githubLogin,
        hostLinkTokenHash,
        encryptedHostLinkToken,
        nowMs,
        defaultMaxHosts: rt.config.defaultMaxHosts
      })
      switch (res.outcome) {
        case 'not_found':
          return jsonResponse(request, 404, { error: 'Link not found', code: 'NOT_FOUND' })
        case 'expired':
          return expiredResponse(request)
        case 'approved':
          console.info(`host ${res.hostId} linked by one-click code for ${user.githubUserId}`)
          recordConnectEvent(rt, 'connect_host_linked', user.githubUserId)
          return jsonResponse(request, 200, {
            ok: true,
            hostId: res.hostId,
            displayName: res.displayName
          })
      }
    } catch (err) {
      const mapped = mapHostConflictError(request, err)
      if (mapped) return mapped
      throw err
    }
  })
}
