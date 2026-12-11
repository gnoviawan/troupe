/**
 * One-shot authenticated socket probe used by the saved-host route racer.
 * The winning socket is handed to the main transport; losing probes are
 * closed by their abort path. Probe payloads come from the caller so device
 * credentials/signing stay owned by the credential layer.
 */
import {
  type AcpRuntimePolicy,
  type HistoryMode,
  type Route,
  WsEventTypeValues
} from '@shared/types/generated/protocol'
import type { RouteProbeResult } from '@/lib/route-racer'
import { routeEndpointBase, type SavedHostRoute } from '@/lib/saved-hosts'
import { createE2eeRelayWebSocket } from '@/lib/troupe-connect/e2ee-ws'
import { randomUUID } from '@/lib/uuid'
import { AcpTransportError } from './types'

export type RouteAuthenticatePayloadFactory = (input: {
  route: SavedHostRoute
  challenge: unknown | null
}) => Record<string, unknown> | Promise<Record<string, unknown>>

/** Convert a saved base route (`http(s)://host`) into its multiplexed socket URL. */
export function socketUrlForRoute(route: SavedHostRoute, hostId?: string): string | null {
  const endpointBase = routeEndpointBase(route, hostId)
  if (!endpointBase) return null
  const url = new URL(endpointBase)
  url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:'
  url.pathname = `${url.pathname.replace(/\/$/, '')}/ws`
  url.search = ''
  url.hash = ''
  return url.toString()
}

function authReplyFields(payload: unknown): {
  hostId: string | null
  publicSpki: string | null
  advertisedRoutes?: Route[]
  historyMode?: HistoryMode
  runtimePolicy?: AcpRuntimePolicy
} {
  if (!payload || typeof payload !== 'object') return { hostId: null, publicSpki: null }
  const reply = payload as Record<string, unknown>
  const host = reply.host as Record<string, unknown> | undefined
  return {
    hostId: typeof host?.id === 'string' ? host.id : null,
    publicSpki: typeof host?.publicSpki === 'string' ? host.publicSpki : null,
    advertisedRoutes: Array.isArray(reply.routes) ? (reply.routes as Route[]) : undefined,
    historyMode: reply.historyMode as HistoryMode | undefined,
    runtimePolicy: reply.runtimePolicy as AcpRuntimePolicy | undefined
  }
}

function isPinnedAuthChallenge(
  payload: unknown,
  expectedHostId: string,
  expectedPublicSpki?: string
): boolean {
  if (!payload || typeof payload !== 'object') return false
  const challenge = payload as Record<string, unknown>
  return (
    typeof challenge.version === 'number' &&
    typeof challenge.nonce === 'string' &&
    typeof challenge.carrier === 'string' &&
    typeof challenge.expiresAt === 'number' &&
    challenge.hostId === expectedHostId &&
    (!expectedPublicSpki || challenge.publicSpki === expectedPublicSpki)
  )
}

/**
 * Authenticate one route's socket. A host that does not report its identity
 * cannot win the race. Device-credential/signing payloads are injected by the
 * credential layer; the transport does not race alternate routes until that
 * factory exists because a legacy bearer token must not leave the origin host.
 */
export function probeWebSocketRoute(
  route: SavedHostRoute,
  signal: AbortSignal,
  options: {
    WebSocketImpl?: typeof WebSocket
    authenticatePayload: RouteAuthenticatePayloadFactory
    expectedHostId: string
    expectedPublicSpki?: string
  }
): Promise<RouteProbeResult<WebSocket>> {
  const socketUrl = socketUrlForRoute(route, options.expectedHostId)
  if (!socketUrl) return Promise.reject(new Error('invalid route URL'))
  if (signal.aborted) {
    const reason = signal.reason instanceof Error ? signal.reason : new Error('route probe aborted')
    return Promise.reject(reason)
  }
  const Ctor = options.WebSocketImpl ?? WebSocket

  return new Promise((resolve, reject) => {
    const ws =
      route.kind === 'relay' && options.expectedPublicSpki
        ? createE2eeRelayWebSocket(socketUrl, options.expectedPublicSpki, Ctor)
        : new Ctor(socketUrl)
    let settled = false
    let authRequestId: string | null = null
    let challenge: unknown | null = null
    let authenticateSent = false

    const detach = (): void => {
      ws.onmessage = null
      ws.onerror = null
      ws.onclose = null
      signal.removeEventListener('abort', onAbort)
    }
    const close = (): void => {
      try {
        ws.close()
      } catch {
        // Already closing/closed.
      }
    }
    const fail = (error: Error): void => {
      if (settled) return
      settled = true
      detach()
      close()
      reject(error)
    }
    const onAbort = (): void => {
      const reason =
        signal.reason instanceof Error ? signal.reason : new Error('route probe aborted')
      fail(reason)
    }
    const finish = (payload: unknown): void => {
      const fields = authReplyFields(payload)
      if (!fields.hostId) {
        fail(new Error('authenticated route did not report a host id'))
        return
      }
      if (fields.hostId !== options.expectedHostId) {
        fail(new Error('authenticated route reported a different host id'))
        return
      }
      if (options.expectedPublicSpki && fields.publicSpki !== options.expectedPublicSpki) {
        fail(new Error('authenticated route reported a different host public key'))
        return
      }
      settled = true
      detach()
      resolve({
        hostId: fields.hostId,
        connection: ws,
        rawAuthReply: payload,
        ...(fields.advertisedRoutes ? { advertisedRoutes: fields.advertisedRoutes } : {}),
        ...(fields.historyMode ? { historyMode: fields.historyMode } : {}),
        ...(fields.runtimePolicy ? { runtimePolicy: fields.runtimePolicy } : {})
      })
    }
    const sendAuthenticate = (): void => {
      if (authenticateSent) return
      authenticateSent = true
      void Promise.resolve()
        .then(() => options.authenticatePayload({ route, challenge }))
        .then(
          (payload) => {
            if (settled) return
            try {
              authRequestId = randomUUID()
              ws.send(JSON.stringify({ id: authRequestId, type: 'authenticate', payload }))
            } catch (error) {
              fail(error instanceof Error ? error : new Error(String(error)))
            }
          },
          (error: unknown) => fail(error instanceof Error ? error : new Error(String(error)))
        )
    }

    signal.addEventListener('abort', onAbort, { once: true })
    ws.onerror = () => fail(new Error('route socket errored'))
    ws.onclose = () => fail(new Error('route socket closed before authentication'))
    ws.onmessage = (event) => {
      if (settled) return
      let frame: Record<string, unknown>
      try {
        frame = JSON.parse(String(event.data)) as Record<string, unknown>
      } catch {
        return
      }
      const frames =
        frame.type === 'events' && Array.isArray(frame.events)
          ? (frame.events as unknown[])
          : [frame]
      for (const item of frames) {
        if (settled) return
        if (!item || typeof item !== 'object') continue
        const inner = item as Record<string, unknown>
        const isAuthChallengeEvent =
          inner.type === 'authChallenge' &&
          (WsEventTypeValues as readonly string[]).includes(String(inner.type))
        if (isAuthChallengeEvent && !authenticateSent) {
          const payload = inner.payload as Record<string, unknown> | undefined
          if (!isPinnedAuthChallenge(payload, options.expectedHostId, options.expectedPublicSpki)) {
            fail(new Error('route auth challenge did not match the pinned host identity'))
            return
          }
          challenge = payload
          // The relay emits legacy `auth_required` beside the v2 challenge. Only
          // the registry-validated, pinned challenge can produce an authenticated
          // reply carrying the host identity, so it is the probe's trigger.
          sendAuthenticate()
          continue
        }
        if (inner.type === 'auth_required') {
          continue
        }
        if (typeof inner.id === 'string' && inner.id === authRequestId) {
          if (inner.ok === true) finish(inner.payload)
          else {
            const err = inner.err as { message?: unknown; code?: unknown } | undefined
            fail(
              new AcpTransportError(
                typeof err?.code === 'string' ? err.code : 'unauthorized',
                typeof err?.message === 'string'
                  ? err.message
                  : typeof err?.code === 'string'
                    ? err.code
                    : 'route authenticate failed'
              )
            )
          }
        }
      }
    }
  })
}
