import {
  atRestSecretMaterial,
  bearerToken,
  type ConnectRuntime,
  jsonResponse,
  requireSessionUser
} from './app'
import {
  decryptSecretAtRest,
  encryptSecretAtRest,
  hostAttestationTranscript,
  isValidP256Spki,
  randomSixDigitCode,
  randomToken,
  sha256B64Url,
  verifyP256Transcript
} from './crypto'
import { ownerHashFor } from './owner-hash'
import {
  HostKeyConflictError,
  HostLimitExceededError,
  HostOwnershipConflictError
} from './store-core'
import { recordConnectEvent } from './telemetry'
import {
  type AdvertisedRouteKind,
  type AdvertisedRouteRecord,
  DPOP_SKEW_MS,
  HOST_LINK_CODE_BYTES,
  HOST_LINK_CODE_TTL_MS,
  HOST_REQUEST_TTL_MS,
  type HostRecord,
  type HostRepoEntry,
  MAX_HOST_REQUEST_ATTEMPTS,
  type ManagedTunnelAllocation
} from './types'

const ALLOWED_ROUTE_KINDS = new Set<AdvertisedRouteKind>([
  'lan',
  'tailnet',
  'tunnel',
  'relay',
  'custom',
  'cloudflared',
  'connect_relay'
])

export function parseValidatedRoutes(
  raw: unknown
): { ok: true; value: AdvertisedRouteRecord[] | undefined } | { ok: false } {
  if (raw === undefined) return { ok: true, value: undefined }
  if (!Array.isArray(raw)) return { ok: false }
  const normalized: AdvertisedRouteRecord[] = []
  for (const item of raw) {
    if (typeof item !== 'object' || item === null || Array.isArray(item)) return { ok: false }
    const candidate = item as { url?: unknown; kind?: unknown; source?: unknown }
    if (typeof candidate.url !== 'string' || candidate.url.trim().length === 0) {
      return { ok: false }
    }
    if (
      typeof candidate.kind !== 'string' ||
      !ALLOWED_ROUTE_KINDS.has(candidate.kind as AdvertisedRouteKind)
    ) {
      return { ok: false }
    }
    if (candidate.source !== undefined && typeof candidate.source !== 'string') {
      return { ok: false }
    }
    normalized.push({
      url: candidate.url.trim(),
      kind: candidate.kind as AdvertisedRouteKind,
      source: 'advertised'
    })
  }
  return { ok: true, value: normalized }
}

export function parseValidatedRepos(
  raw: unknown
): { ok: true; value: HostRepoEntry[] | undefined } | { ok: false } {
  if (raw === undefined) return { ok: true, value: undefined }
  if (!Array.isArray(raw)) return { ok: false }
  const normalized: HostRepoEntry[] = []
  for (const item of raw) {
    if (typeof item === 'string') {
      const trimmed = item.trim()
      if (!trimmed) return { ok: false }
      normalized.push(trimmed)
      continue
    }
    if (typeof item !== 'object' || item === null || Array.isArray(item)) return { ok: false }
    const rec = item as Record<string, unknown>
    const idFields = ['fullName', 'repoFullName', 'name', 'path'] as const
    let hasPrimaryIdentifier = false
    for (const f of idFields) {
      const val = rec[f]
      if (val !== undefined) {
        if (typeof val !== 'string' || !val.trim()) return { ok: false }
        hasPrimaryIdentifier = true
      }
    }
    if (!hasPrimaryIdentifier) return { ok: false }
    for (const f of ['branch', 'defaultBranch'] as const) {
      if (rec[f] !== undefined && typeof rec[f] !== 'string') return { ok: false }
    }
    normalized.push({
      ...(typeof rec.fullName === 'string' ? { fullName: rec.fullName.trim() } : {}),
      ...(typeof rec.repoFullName === 'string' ? { repoFullName: rec.repoFullName.trim() } : {}),
      ...(typeof rec.name === 'string' ? { name: rec.name.trim() } : {}),
      ...(typeof rec.path === 'string' ? { path: rec.path.trim() } : {}),
      ...(typeof rec.branch === 'string' ? { branch: rec.branch } : {}),
      ...(typeof rec.defaultBranch === 'string' ? { defaultBranch: rec.defaultBranch } : {})
    })
  }
  return { ok: true, value: normalized }
}

export function mapHostConflictError(request: Request, err: unknown): Response | null {
  if (err instanceof HostOwnershipConflictError || err instanceof HostKeyConflictError) {
    return jsonResponse(request, 409, { error: err.message, code: err.code })
  }
  if (err instanceof HostLimitExceededError) {
    return jsonResponse(request, 403, {
      error: err.message,
      code: err.code,
      details: { plan: err.plan, maxHosts: err.maxHosts, activeHosts: err.activeHosts }
    })
  }
  return null
}

async function cleanupUnattachedAllocation(
  rt: ConnectRuntime,
  alloc: ManagedTunnelAllocation,
  nowMs: number
): Promise<void> {
  try {
    await rt.tunnels.deprovision({ tunnelId: alloc.tunnelId, dnsRecordId: alloc.dnsRecordId })
  } catch (err) {
    const remainingDns = (err as { dnsDeleted?: boolean })?.dnsDeleted ? null : alloc.dnsRecordId
    rt.store.enqueueOrphanTunnel({ tunnelId: alloc.tunnelId, dnsRecordId: remainingDns }, nowMs)
  }
}

async function encryptTunnelAllocation(
  rt: ConnectRuntime,
  alloc: ManagedTunnelAllocation
): Promise<ManagedTunnelAllocation> {
  const encryptedToken = await encryptSecretAtRest(alloc.tunnelToken, atRestSecretMaterial(rt))
  if (!encryptedToken) {
    throw new Error('Failed to encrypt managed tunnel token')
  }
  return { ...alloc, tunnelToken: encryptedToken }
}

async function deprovisionHostTunnel(
  rt: ConnectRuntime,
  request: Request,
  host: HostRecord,
  nowMs: number,
  clearInStore: boolean
): Promise<Response | null> {
  if (!host.managedTunnelId) return null
  try {
    await rt.tunnels.deprovision({
      tunnelId: host.managedTunnelId,
      dnsRecordId: host.managedDnsRecordId
    })
  } catch (err) {
    if ((err as { dnsDeleted?: boolean })?.dnsDeleted) {
      rt.store.clearManagedDnsRecord(host.hostId, host.managedTunnelId)
    }
    return jsonResponse(request, 502, {
      error: err instanceof Error ? err.message : 'Failed to deprovision managed tunnel',
      code: 'TUNNEL_DEPROVISION_FAILED'
    })
  }
  if (clearInStore) {
    rt.store.clearManagedTunnel(host.hostId, nowMs, host.managedTunnelId)
  }
  return null
}

export async function handleHostLink(
  rt: ConnectRuntime,
  request: Request,
  nowMs: number
): Promise<Response> {
  const user = await requireSessionUser(rt, request, nowMs)
  if (!user) return jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })

  const body = (await request.json().catch(() => ({}))) as Record<string, unknown>
  if (
    typeof body.hostId !== 'string' ||
    !body.hostId.trim() ||
    typeof body.displayName !== 'string' ||
    !body.displayName.trim() ||
    typeof body.publicSpki !== 'string' ||
    !body.publicSpki.trim() ||
    typeof body.timestampMs !== 'number' ||
    !Number.isFinite(body.timestampMs) ||
    typeof body.signature !== 'string' ||
    !body.signature.trim()
  ) {
    return jsonResponse(request, 400, {
      error: 'Missing host link fields',
      code: 'INVALID_REQUEST'
    })
  }

  const parsedRoutes = parseValidatedRoutes(body.routes)
  const parsedRepos = parseValidatedRepos(body.repos)
  if (!parsedRoutes.ok || !parsedRepos.ok) {
    return jsonResponse(request, 400, {
      error: 'Malformed host routes or repos payload',
      code: 'INVALID_REQUEST'
    })
  }

  const hostId = body.hostId
  const displayName = body.displayName
  const publicSpki = body.publicSpki
  const originPort = typeof body.originPort === 'number' ? body.originPort : undefined
  const e2eeOnly = Boolean(body.e2eeOnly)

  if (Math.abs(nowMs - body.timestampMs) > DPOP_SKEW_MS || !isValidP256Spki(publicSpki)) {
    return jsonResponse(request, 401, {
      error: 'Expired or invalid host key proof',
      code: 'HOST_PROOF_INVALID'
    })
  }

  const valid = await verifyP256Transcript(
    publicSpki,
    hostAttestationTranscript(hostId, user.githubUserId, body.timestampMs),
    body.signature
  )
  if (!valid) {
    return jsonResponse(request, 401, {
      error: 'Host attestation signature invalid',
      code: 'HOST_SIGNATURE_INVALID'
    })
  }

  const hostLinkToken = `thl_${randomToken(32)}`
  const hostLinkTokenHash = await sha256B64Url(hostLinkToken)

  return rt.hostLocks.run(hostId, async () => {
    try {
      const existing = rt.store.assertCanLinkHost({
        hostId,
        githubUserId: user.githubUserId,
        publicSpki,
        defaultMaxHosts: rt.config.defaultMaxHosts
      })

      let managedHostname: string | null = null
      let managedTunnelToken: string | null = null

      if (existing !== null) {
        if (e2eeOnly && existing.managedTunnelId) {
          const deprovErr = await deprovisionHostTunnel(rt, request, existing, nowMs, true)
          if (deprovErr) return deprovErr
        }

        const existingTunnelToken = e2eeOnly
          ? null
          : await decryptSecretAtRest(existing.managedTunnelToken, atRestSecretMaterial(rt))

        let newAlloc: ManagedTunnelAllocation | null = null
        if (!e2eeOnly && !existingTunnelToken) {
          try {
            newAlloc = await rt.tunnels.provision({
              githubUserId: user.githubUserId,
              hostId,
              originPort
            })
          } catch (err) {
            return jsonResponse(request, 502, {
              error: err instanceof Error ? err.message : 'Failed to provision managed tunnel',
              code: 'TUNNEL_PROVISION_FAILED'
            })
          }
        }

        const stillPresent = rt.store.getHost(hostId)
        if (
          !stillPresent ||
          stillPresent.githubUserId !== user.githubUserId ||
          stillPresent.publicSpki !== publicSpki
        ) {
          if (newAlloc) await cleanupUnattachedAllocation(rt, newAlloc, nowMs)
          return jsonResponse(request, 409, {
            error: 'Host was unlinked during relink',
            code: 'HOST_UNLINKED'
          })
        }

        let host: HostRecord
        try {
          const encryptedAlloc = newAlloc ? await encryptTunnelAllocation(rt, newAlloc) : null
          host = rt.store.transaction(() => {
            const updatedHost = rt.store.linkHostWithCapacity({
              hostId,
              githubUserId: user.githubUserId,
              displayName,
              publicSpki,
              hostLinkTokenHash,
              e2eeOnly,
              routes: parsedRoutes.value ?? [],
              repos: parsedRepos.value ?? [],
              nowMs,
              defaultMaxHosts: rt.config.defaultMaxHosts
            })
            if (
              encryptedAlloc &&
              !rt.store.saveManagedTunnel(hostId, encryptedAlloc, hostLinkTokenHash)
            ) {
              throw new Error('Failed to attach managed tunnel during relink')
            }
            return rt.store.getHost(updatedHost.hostId)!
          })
        } catch (err) {
          if (newAlloc) await cleanupUnattachedAllocation(rt, newAlloc, nowMs)
          const mapped = mapHostConflictError(request, err)
          if (mapped) return mapped
          if (!rt.store.getHost(hostId)) {
            return jsonResponse(request, 409, {
              error: 'Host was unlinked during relink',
              code: 'HOST_UNLINKED'
            })
          }
          return jsonResponse(request, 502, {
            error: err instanceof Error ? err.message : 'Failed to persist managed tunnel',
            code: 'TUNNEL_PROVISION_FAILED'
          })
        }

        if (!e2eeOnly) {
          managedHostname = newAlloc ? newAlloc.hostname : host.managedHostname
          managedTunnelToken = newAlloc ? newAlloc.tunnelToken : existingTunnelToken
        }
      } else {
        const host = rt.store.linkHostWithCapacity({
          hostId,
          githubUserId: user.githubUserId,
          displayName,
          publicSpki,
          hostLinkTokenHash,
          e2eeOnly,
          routes: parsedRoutes.value ?? [],
          repos: parsedRepos.value ?? [],
          nowMs,
          defaultMaxHosts: rt.config.defaultMaxHosts
        })

        if (!host.e2eeOnly) {
          let alloc: ManagedTunnelAllocation | null = null
          try {
            alloc = await rt.tunnels.provision({
              githubUserId: user.githubUserId,
              hostId: host.hostId,
              originPort
            })
          } catch (err) {
            rt.store.removeHostIfTokenHash(host.hostId, hostLinkTokenHash)
            return jsonResponse(request, 502, {
              error: err instanceof Error ? err.message : 'Failed to provision managed tunnel',
              code: 'TUNNEL_PROVISION_FAILED'
            })
          }

          if (alloc) {
            let saved = false
            try {
              const encryptedAlloc = await encryptTunnelAllocation(rt, alloc)
              saved = rt.store.saveManagedTunnel(host.hostId, encryptedAlloc, hostLinkTokenHash)
            } catch (err) {
              await cleanupUnattachedAllocation(rt, alloc, nowMs)
              rt.store.removeHostIfTokenHash(host.hostId, hostLinkTokenHash)
              return jsonResponse(request, 502, {
                error: err instanceof Error ? err.message : 'Failed to persist managed tunnel',
                code: 'TUNNEL_PROVISION_FAILED'
              })
            }
            if (!saved) {
              await cleanupUnattachedAllocation(rt, alloc, nowMs)
              if (rt.store.removeHostIfTokenHash(host.hostId, hostLinkTokenHash)) {
                return jsonResponse(request, 502, {
                  error: 'Failed to persist managed tunnel',
                  code: 'TUNNEL_PROVISION_FAILED'
                })
              }
              return jsonResponse(request, 409, {
                error: 'Host was unlinked during tunnel provisioning',
                code: 'HOST_UNLINKED'
              })
            }
            managedHostname = alloc.hostname
            managedTunnelToken = alloc.tunnelToken
          }
        }
      }

      const entitlement = rt.store.getEntitlement(user.githubUserId, rt.config.defaultMaxHosts)
      const allHosts = rt.store.listHostsForUser(user.githubUserId)
      recordConnectEvent(rt, 'connect_host_linked', user.githubUserId)
      return jsonResponse(request, 200, {
        hostId,
        hostLinkToken,
        issuerPublicSpki: rt.issuerPublicSpki,
        githubUserId: user.githubUserId,
        githubLogin: user.githubLogin,
        ownerHash: await ownerHashFor(rt.config, user.githubUserId),
        managedHostname,
        managedTunnelToken,
        entitlement: {
          plan: entitlement.plan,
          maxHosts: entitlement.maxHosts,
          activeHosts: allHosts.length
        }
      })
    } catch (err) {
      const mapped = mapHostConflictError(request, err)
      if (mapped) return mapped
      throw err
    }
  })
}

export async function handleHostHeartbeat(
  rt: ConnectRuntime,
  request: Request,
  nowMs: number
): Promise<Response> {
  const token = bearerToken(request)
  if (!token) {
    return jsonResponse(request, 401, { error: 'Missing host token', code: 'UNAUTHORIZED' })
  }

  const body = (await request.json().catch(() => ({}))) as Record<string, unknown>
  if (typeof body.hostId !== 'string' || !body.hostId.trim()) {
    return jsonResponse(request, 400, { error: 'Missing hostId', code: 'INVALID_REQUEST' })
  }
  if (
    body.displayName !== undefined &&
    (typeof body.displayName !== 'string' || !body.displayName.trim())
  ) {
    return jsonResponse(request, 400, { error: 'Invalid displayName', code: 'INVALID_REQUEST' })
  }
  if (body.e2eeOnly !== undefined && typeof body.e2eeOnly !== 'boolean') {
    return jsonResponse(request, 400, { error: 'Invalid e2eeOnly flag', code: 'INVALID_REQUEST' })
  }

  const parsedRoutes = parseValidatedRoutes(body.routes)
  const parsedRepos = parseValidatedRepos(body.repos)
  if (!parsedRoutes.ok || !parsedRepos.ok) {
    return jsonResponse(request, 400, {
      error: 'Malformed host routes or repos payload',
      code: 'INVALID_REQUEST'
    })
  }

  const hostId = body.hostId
  const displayName = typeof body.displayName === 'string' ? body.displayName : undefined
  const requestedE2eeOnly = typeof body.e2eeOnly === 'boolean' ? body.e2eeOnly : undefined
  const originPort = typeof body.originPort === 'number' ? body.originPort : undefined
  const tokenHash = await sha256B64Url(token)

  return rt.hostLocks.run(hostId, async () => {
    const current = rt.store.getHost(hostId)
    if (!current) {
      return jsonResponse(request, 404, { error: 'Host not linked', code: 'HOST_NOT_LINKED' })
    }
    if (tokenHash !== current.hostLinkTokenHash) {
      return jsonResponse(request, 401, { error: 'Invalid host token', code: 'HOST_TOKEN_INVALID' })
    }

    const nextE2eeOnly = requestedE2eeOnly ?? current.e2eeOnly
    if (nextE2eeOnly && current.managedTunnelId) {
      const deprovErr = await deprovisionHostTunnel(rt, request, current, nowMs, true)
      if (deprovErr) return deprovErr
    }

    const hbResult = rt.store.updateHostHeartbeat({
      hostId,
      displayName,
      e2eeOnly: nextE2eeOnly,
      routes: parsedRoutes.value,
      repos: parsedRepos.value,
      nowMs,
      expectedHostLinkTokenHash: tokenHash
    })
    if (hbResult.status === 'not_found') {
      return jsonResponse(request, 404, { error: 'Host not linked', code: 'HOST_NOT_LINKED' })
    }
    if (hbResult.status === 'token_mismatch') {
      return jsonResponse(request, 401, { error: 'Invalid host token', code: 'HOST_TOKEN_INVALID' })
    }
    const updated = hbResult.host

    let managedHostname = updated.managedHostname
    let managedTunnelToken = await decryptSecretAtRest(
      updated.managedTunnelToken,
      atRestSecretMaterial(rt)
    )
    if (!updated.e2eeOnly && !managedTunnelToken) {
      let alloc: ManagedTunnelAllocation | null = null
      try {
        alloc = await rt.tunnels.provision({
          githubUserId: updated.githubUserId,
          hostId: updated.hostId,
          originPort
        })
      } catch (err) {
        return jsonResponse(request, 502, {
          error: err instanceof Error ? err.message : 'Failed to provision managed tunnel',
          code: 'TUNNEL_PROVISION_FAILED'
        })
      }
      if (alloc) {
        let saved = false
        try {
          const encryptedAlloc = await encryptTunnelAllocation(rt, alloc)
          saved = rt.store.saveManagedTunnel(updated.hostId, encryptedAlloc, tokenHash)
        } catch (err) {
          await cleanupUnattachedAllocation(rt, alloc, nowMs)
          return jsonResponse(request, 502, {
            error: err instanceof Error ? err.message : 'Failed to persist managed tunnel',
            code: 'TUNNEL_PROVISION_FAILED'
          })
        }
        if (!saved) {
          await cleanupUnattachedAllocation(rt, alloc, nowMs)
          const latest = rt.store.getHost(updated.hostId)
          if (latest && latest.hostLinkTokenHash === tokenHash) {
            return jsonResponse(request, 502, {
              error: 'Failed to persist managed tunnel',
              code: 'TUNNEL_PROVISION_FAILED'
            })
          }
          return jsonResponse(request, 409, {
            error: 'Host registration changed during tunnel provisioning',
            code: 'HOST_REGISTRATION_CHANGED'
          })
        }
        managedHostname = alloc.hostname
        managedTunnelToken = alloc.tunnelToken
      }
    }

    return jsonResponse(request, 200, {
      ok: true,
      managedHostname: updated.e2eeOnly ? null : managedHostname,
      managedTunnelToken: updated.e2eeOnly ? null : managedTunnelToken,
      ownerHash: await ownerHashFor(rt.config, updated.githubUserId)
    })
  })
}

export async function handleHostDelete(
  rt: ConnectRuntime,
  request: Request,
  hostId: string,
  nowMs: number
): Promise<Response> {
  const sessionUser = await requireSessionUser(rt, request, nowMs)
  const token = bearerToken(request)
  const tokenHash = token ? await sha256B64Url(token) : null

  return rt.hostLocks.run(hostId, async () => {
    const existing = rt.store.getHost(hostId)
    if (!existing) return jsonResponse(request, 200, { ok: true })

    const authorizedByUser = sessionUser?.githubUserId === existing.githubUserId
    const authorizedByHost = tokenHash !== null && tokenHash === existing.hostLinkTokenHash
    if (!authorizedByUser && !authorizedByHost) {
      return jsonResponse(request, 403, { error: 'Forbidden', code: 'FORBIDDEN' })
    }

    const deprovErr = await deprovisionHostTunnel(rt, request, existing, nowMs, false)
    if (deprovErr) return deprovErr

    rt.store.removeHost(hostId)
    rt.relayHub.disconnectHost(hostId)
    return jsonResponse(request, 200, { ok: true, removedHostId: hostId })
  })
}

export async function handleCreateHostRequest(
  rt: ConnectRuntime,
  request: Request,
  nowMs: number
): Promise<Response> {
  const body = (await request.json().catch(() => ({}))) as {
    targetGithubLogin?: unknown
    hostId?: unknown
    displayName?: unknown
    publicSpki?: unknown
  }
  // Omitting targetGithubLogin asks for an untargeted one-click link (15 min);
  // naming one keeps the original 7-day, single-account request.
  const rawTarget = body.targetGithubLogin
  if (
    (rawTarget !== undefined && rawTarget !== null && typeof rawTarget !== 'string') ||
    typeof body.hostId !== 'string' ||
    typeof body.displayName !== 'string' ||
    typeof body.publicSpki !== 'string' ||
    !body.hostId.trim() ||
    !body.displayName.trim() ||
    !isValidP256Spki(body.publicSpki)
  ) {
    return jsonResponse(request, 400, { error: 'Invalid host request', code: 'INVALID_REQUEST' })
  }
  const targetGithubLogin =
    typeof rawTarget === 'string' ? rawTarget.replace(/^@/, '').trim() : null
  if (targetGithubLogin === '') {
    return jsonResponse(request, 400, { error: 'Invalid host request', code: 'INVALID_REQUEST' })
  }
  const hostId = body.hostId
  const displayName = body.displayName
  const publicSpki = body.publicSpki
  const linkCode = randomToken(HOST_LINK_CODE_BYTES)
  const linkCodeHash = await sha256B64Url(linkCode)

  return rt.hostLocks.run(hostId, async () => {
    const reqRecord = rt.store.createHostLinkRequest({
      requestId: `hlr_${randomToken(16)}`,
      code: randomSixDigitCode(),
      targetGithubLogin,
      linkCodeHash,
      hostId,
      displayName,
      publicSpki,
      status: 'pending',
      approvedGithubUserId: null,
      hostLinkToken: null,
      expiresAtMs:
        nowMs + (targetGithubLogin === null ? HOST_LINK_CODE_TTL_MS : HOST_REQUEST_TTL_MS),
      createdAtMs: nowMs
    })
    return jsonResponse(request, 200, {
      requestId: reqRecord.requestId,
      code: reqRecord.code,
      expiresAtMs: reqRecord.expiresAtMs,
      linkCode,
      linkUrl: hostLinkUrl(rt.config.appPublicUrl, linkCode)
    })
  })
}

export function hostLinkUrl(appPublicUrl: string, linkCode: string): string {
  const url = new URL(`${appPublicUrl.replace(/\/+$/, '')}/link`)
  url.searchParams.set('code', linkCode)
  return url.toString()
}

export async function handleApproveHostRequest(
  rt: ConnectRuntime,
  request: Request,
  requestId: string,
  nowMs: number
): Promise<Response> {
  const user = await requireSessionUser(rt, request, nowMs)
  if (!user) return jsonResponse(request, 401, { error: 'Unauthorized', code: 'UNAUTHORIZED' })

  const body = (await request.json().catch(() => ({}))) as Record<string, unknown>
  if (typeof body.code !== 'string' || !body.code.trim()) {
    return jsonResponse(request, 400, { error: 'Missing 6-digit code', code: 'CODE_REQUIRED' })
  }
  const code = body.code
  const requestedE2eeOnly = typeof body.e2eeOnly === 'boolean' ? body.e2eeOnly : undefined

  const initialReq = rt.store.getHostRequest(requestId)
  if (!initialReq || initialReq.targetGithubLogin !== user.githubLogin.toLowerCase()) {
    return jsonResponse(request, 404, { error: 'Request not found', code: 'NOT_FOUND' })
  }

  const hostLinkToken = `thl_${randomToken(32)}`
  const hostLinkTokenHash = await sha256B64Url(hostLinkToken)
  const encryptedHostLinkToken =
    (await encryptSecretAtRest(hostLinkToken, atRestSecretMaterial(rt))) ?? hostLinkToken

  return rt.hostLocks.run(initialReq.hostId, async () => {
    if (requestedE2eeOnly === true) {
      const freshReq = rt.store.getHostRequest(requestId)
      const existingHost = rt.store.getHost(initialReq.hostId)
      if (
        freshReq?.requestId === requestId &&
        freshReq.hostId === initialReq.hostId &&
        freshReq.targetGithubLogin === user.githubLogin.toLowerCase() &&
        freshReq.status === 'pending' &&
        freshReq.expiresAtMs >= nowMs &&
        (freshReq.failedAttempts ?? 0) < MAX_HOST_REQUEST_ATTEMPTS &&
        freshReq.code === code.trim() &&
        existingHost &&
        existingHost.githubUserId === user.githubUserId &&
        existingHost.publicSpki === freshReq.publicSpki &&
        existingHost.managedTunnelId
      ) {
        const deprovErr = await deprovisionHostTunnel(rt, request, existingHost, nowMs, false)
        if (deprovErr) return deprovErr
        const stillPending = rt.store.getHostRequest(requestId)
        if (stillPending?.requestId === requestId && stillPending.status === 'pending') {
          rt.store.clearManagedTunnel(existingHost.hostId, nowMs, existingHost.managedTunnelId)
        }
      }
    }

    try {
      const res = rt.store.approveHostLinkRequestWithCapacity({
        requestId,
        code,
        githubUserId: user.githubUserId,
        githubLogin: user.githubLogin,
        hostLinkTokenHash,
        encryptedHostLinkToken,
        e2eeOnly: requestedE2eeOnly,
        nowMs,
        defaultMaxHosts: rt.config.defaultMaxHosts,
        maxAttempts: MAX_HOST_REQUEST_ATTEMPTS
      })

      switch (res.outcome) {
        case 'not_found':
          return jsonResponse(request, 404, { error: 'Request not found', code: 'NOT_FOUND' })
        case 'expired':
          return jsonResponse(request, 410, {
            error: 'Verification request expired',
            code: 'REQUEST_EXPIRED'
          })
        case 'too_many_attempts':
          return jsonResponse(request, 429, {
            error: 'Too many invalid verification attempts; request invalidated',
            code: 'TOO_MANY_ATTEMPTS'
          })
        case 'code_invalid':
          return jsonResponse(request, 400, { error: 'Code does not match', code: 'CODE_INVALID' })
        case 'approved':
          recordConnectEvent(rt, 'connect_host_linked', user.githubUserId)
          return jsonResponse(request, 200, { ok: true, hostId: res.hostId })
      }
    } catch (err) {
      const mapped = mapHostConflictError(request, err)
      if (mapped) return mapped
      throw err
    }
  })
}

export async function handleGetHostRequest(
  rt: ConnectRuntime,
  request: Request,
  requestId: string
): Promise<Response> {
  const reqRecord = rt.store.getHostLinkRequest(requestId)
  if (!reqRecord) return jsonResponse(request, 404, { error: 'Not found', code: 'NOT_FOUND' })
  if (
    reqRecord.status === 'approved' &&
    reqRecord.hostLinkToken &&
    reqRecord.approvedGithubUserId
  ) {
    const token =
      (await decryptSecretAtRest(reqRecord.hostLinkToken, atRestSecretMaterial(rt))) ??
      reqRecord.hostLinkToken
    if (!rt.store.markHostLinkRequestClaimed(requestId)) {
      return jsonResponse(request, 200, { status: 'claimed' })
    }
    const user = rt.store.getUser(reqRecord.approvedGithubUserId)
    return jsonResponse(request, 200, {
      status: 'approved',
      hostId: reqRecord.hostId,
      hostLinkToken: token,
      issuerPublicSpki: rt.issuerPublicSpki,
      githubUserId: reqRecord.approvedGithubUserId,
      githubLogin: user?.githubLogin ?? reqRecord.targetGithubLogin,
      ownerHash: await ownerHashFor(rt.config, reqRecord.approvedGithubUserId)
    })
  }
  return jsonResponse(request, 200, { status: reqRecord.status })
}
