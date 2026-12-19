/**
 * A stub Troupe host for the PWA parity captures: answers the web client's
 * HTTP routes and `/ws` requests from `fixture.json`, inside Playwright, so no
 * troupe-server runs. Wire shapes follow crates/troupe-protocol/fixtures
 * (`ws-request.json`, `ws-reply.json`, `ws-event.json`).
 */

import type { BrowserContext, Route, WebSocketRoute } from 'playwright'
import type { Fixture } from './fixture'

export interface StubLog {
  unknownWs: Set<string>
  unknownHttp: Set<string>
}

type Reply = { ok: true; payload: unknown } | { ok: false; err: { code: string; message: string } }

const DEBUG = Boolean(process.env.PARITY_DEBUG)

const ok = (payload: unknown): Reply => ({ ok: true, payload })

export function healthBody(fixture: Fixture) {
  return {
    status: 'ok',
    allowRemoteWrites: true,
    caseInsensitivePaths: false,
    setupRequired: false,
    standaloneServer: true,
    remotePolicy: 'unrestricted',
    hostId: fixture.activeHostId
  }
}

/** `ProjectSummary` rows (`src-tauri/src/web/project_registry/mod.rs`). */
export function projectSummaries(fixture: Fixture) {
  return fixture.projects.map((p) => ({
    id: p.id,
    name: p.name,
    color: p.color,
    path: p.path,
    isArchived: false,
    isDefault: p.id === fixture.activeProjectId
  }))
}

/** The `state` of one watch (`crates/troupe-protocol/fixtures/ws-watch.json`). */
function watchState(fixture: Fixture, store: Store, watch: string, scope: string): unknown {
  switch (watch) {
    case 'projects':
      return { projects: projectSummaries(fixture) }
    case 'agents':
      return []
    case 'chat_activity':
      return {
        sessions: Object.fromEntries(
          fixture.chats
            .filter((chat) => chat.busy || chat.unread)
            .map((chat) => [
              chat.id,
              {
                busy: chat.busy,
                needsYou: false,
                unread: chat.unread,
                turnEnd: null,
                projectId: chat.projectId
              }
            ])
        )
      }
    case 'chat_history':
      return persistedSessions(fixture)
    case 'store': {
      const entry = store.get(scope)
      return entry ? { exists: true, value: entry.value } : { exists: false }
    }
    case 'terminals':
      return { terminals: [] }
    case 'fs':
      return { root: fixture.projects.find((p) => p.id === scope)?.path ?? '/' }
    default:
      return null
  }
}

const HOST_EPOCH = 'parity-epoch'

export function persistedSessions(fixture: Fixture) {
  return fixture.chats.map((chat) => {
    const events = fixture.transcripts[chat.id] ?? []
    return {
      storageKey: `key-${chat.id}`,
      sessionId: chat.id,
      stableAgentNamespace: `config:${fixture.runtimeAgent.configId}`,
      runtimeAgentId: fixture.runtimeAgent.id,
      projectId: chat.projectId,
      cwd: fixture.projects.find((p) => p.id === chat.projectId)?.path ?? '/src',
      title: chat.title,
      titleSource: 'derived_first_message',
      createdAt: fixture.now - chat.ageMs - 1_000,
      lastActivityAt: fixture.now - chat.ageMs,
      status: 'active',
      messageCount: events.filter((e) => e.type === 'user_prompt' || e.type === 'message_chunk')
        .length,
      toolCount: events.filter((e) => e.type === 'tool_call').length,
      lastSeq: events.at(-1)?.seq ?? 0,
      discovered: false,
      resumeEligible: true,
      logEpoch: `epoch-${chat.id}`
    }
  })
}

/** The host's key-value store (`store_read` / `store_write`), seeded per capture. */
export type Store = Map<string, { value: unknown; revision: number }>

function wsReply(
  fixture: Fixture,
  store: Store,
  type: string,
  payload: Record<string, unknown>
): Reply | null {
  switch (type) {
    case 'store_read': {
      const entry = store.get(String(payload.key))
      return ok({ value: entry?.value ?? null, revision: entry?.revision ?? 0, clientInstanceId: null })
    }
    case 'store_write': {
      const key = String(payload.key)
      const revision = (store.get(key)?.revision ?? 0) + 1
      store.set(key, { value: payload.value, revision })
      return ok({ value: payload.value, revision, merged: false })
    }
    case 'store_delete':
      store.delete(String(payload.key))
      return ok({})
    case 'unwatch':
      return ok({})
    case 'authenticate':
      return ok({
        historyMode: 'server',
        runtimePolicy: {
          turnTimeoutMs: 0,
          promptInactivityTimeoutMs: 0,
          pingIntervalMs: 20_000,
          pongTimeoutMs: 75_000
        },
        protocolVersion: payload.protocolVersion ?? 7
      })
    case 'ping':
      return ok({})
    case 'list_persisted_sessions':
      return ok(persistedSessions(fixture))
    case 'list_agents':
      return ok([])
    default:
      return null
  }
}

/** Route every request of `context` to the stub; `serve` answers the page's static files. */
export async function installStubHost(
  context: BrowserContext,
  fixture: Fixture,
  origin: string,
  serve: (route: Route, pathname: string) => Promise<boolean>,
  store: Store = new Map()
): Promise<StubLog> {
  const log: StubLog = { unknownWs: new Set(), unknownHttp: new Set() }
  await context.route('**/*', async (route) => {
    const url = new URL(route.request().url())
    if (url.origin !== origin) return route.abort()
    const json = (body: unknown, status = 200) =>
      route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) })
    switch (url.pathname) {
      case '/health':
        return json(healthBody(fixture))
      case '/projects':
        return json({
          success: true,
          data: { projects: projectSummaries(fixture), defaultProjectId: fixture.activeProjectId }
        })
      case '/log/frontend-error':
        return json({})
    }
    if (await serve(route, url.pathname)) return
    log.unknownHttp.add(`${route.request().method()} ${url.pathname}`)
    return json({ error: 'not in the parity fixture' }, 404)
  })
  await context.routeWebSocket(
    (url) => url.pathname === '/ws',
    (ws: WebSocketRoute) => {
      const started = Date.now()
      if (DEBUG) console.error(`[stub] ws open ${ws.url()}`)
      // The host's first frame on every socket (`ws-event.json` `auth_required`).
      ws.send(
        JSON.stringify({
          type: 'events',
          events: [{ sid: null, seq: 0, type: 'auth_required', payload: {} }]
        })
      )
      ws.onMessage((raw) => {
        if (DEBUG) console.error(`[stub] ws +${Date.now() - started}ms <- ${String(raw).slice(0, 200)}`)
        let frame: { id?: string; type?: string; payload?: Record<string, unknown> }
        try {
          frame = JSON.parse(String(raw))
        } catch {
          return
        }
        if (!frame.id || !frame.type) return
        if (frame.type === 'watch') {
          const watch = String(frame.payload?.watch ?? '')
          const scope = String(frame.payload?.scope ?? '')
          const state = watchState(fixture, store, watch, scope)
          if (state === null) log.unknownWs.add(`watch:${watch}`)
          const revision = { hostEpoch: HOST_EPOCH, n: 1 }
          ws.send(JSON.stringify({ id: frame.id, ok: true, payload: { watch, scope, revision } }))
          ws.send(JSON.stringify({ type: 'watch', watch, scope, revision, reset: true, state }))
          return
        }
        const reply = wsReply(fixture, store, frame.type, frame.payload ?? {})
        if (!reply) {
          log.unknownWs.add(frame.type)
          ws.send(
            JSON.stringify({
              id: frame.id,
              ok: false,
              err: { code: 'unsupported', message: `${frame.type} is not in the parity fixture` }
            })
          )
          return
        }
        ws.send(JSON.stringify({ id: frame.id, ...reply }))
      })
    }
  )
  return log
}
