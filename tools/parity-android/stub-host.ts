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

/** `AcpCatalog` (`src/shared/types/acp-catalog.types.ts`) with the fixture's agents. */
export function catalog(fixture: Fixture) {
  return {
    host: {
      os: 'linux',
      arch: 'x86_64',
      runtimes: {
        npx: true,
        uvx: true,
        node: true,
        bun: true,
        python3: true,
        npm: true,
        nodeMajor: 22
      }
    },
    agents: fixture.agents.map((agent) => ({
      id: agent.id,
      name: agent.name,
      version: '1.0.0',
      description: agent.name,
      source: 'bundled',
      distribution: { npx: { package: `@parity/${agent.id}@1.0.0`, args: [] } },
      runtimeRequirements: ['npx'],
      status: agent.status,
      platformTargets: [],
      installed: agent.command ? { command: agent.command, args: [] } : null
    }))
  }
}

/** The live agent that owns every fixture chat (`ws-reply.json` `list_agents`). */
export function agentSummaries(fixture: Fixture) {
  const agent = fixture.runtimeAgent
  return [
    {
      id: agent.id,
      name: agent.name,
      configId: agent.configId,
      namespace: `config:${agent.configId}`,
      capabilities: {
        loadSession: true,
        promptCapabilities: { image: true, audio: false, embeddedContext: true },
        mcpCapabilities: { http: false, sse: false },
        sessionCapabilities: {},
        auth: {}
      },
      ownsSession: Object.keys(fixture.transcripts),
      workingSessions: fixture.chats.filter((chat) => chat.busy).map((chat) => chat.id),
      backgroundCommands: { revision: 0, sessions: {} }
    }
  ]
}

/** The reply to `subscribe` / `open_persisted_session` (`ws-reply.json`). */
function subscribed(fixture: Fixture, sessionId: string) {
  const events = fixture.transcripts[sessionId] ?? []
  const headSeq = events.at(-1)?.seq ?? 0
  return {
    sessionId,
    replayed: events.length,
    logEpoch: `epoch-${sessionId}`,
    headSeq,
    pendingPermissions: [],
    pendingQuestions: [],
    pendingElicitations: [],
    pendingMcpInstalls: []
  }
}

/**
 * An empty history page (`ws-reply.json` `get_session_payload`) at seq 0, so
 * the client's subscribe replays the whole log as live events: the chat draws
 * from the same events the Android fold reads, full tool cards included.
 */
function emptyPayload(fixture: Fixture, sessionId: string) {
  const chat = fixture.chats.find((c) => c.id === sessionId)
  return {
    metadata: {
      id: sessionId,
      agentId: fixture.runtimeAgent.id,
      agentConfigId: fixture.runtimeAgent.configId,
      title: chat?.title ?? sessionId,
      cwd: fixture.projects.find((p) => p.id === chat?.projectId)?.path ?? '/src',
      projectId: chat?.projectId ?? null,
      createdAt: fixture.now - (chat?.ageMs ?? 0) - 1_000,
      lastActivityAt: fixture.now - (chat?.ageMs ?? 0),
      messageCount: 0,
      lastSeq: 0,
      logEpoch: `epoch-${sessionId}`,
      status: 'active',
      turnActive: Boolean(chat?.busy)
    },
    messages: [],
    switches: [],
    toolCalls: [],
    exhausted: true
  }
}

/** One chat's log as an `events` frame (`ws-frame.json`), from seq `after` on. */
export function eventsFrame(fixture: Fixture, sessionId: string, after = 0) {
  const events = (fixture.transcripts[sessionId] ?? [])
    .filter((event) => event.seq > after)
    .map((event) => ({ sid: sessionId, seq: event.seq, type: event.type, payload: event.payload }))
  return { type: 'events', events }
}

/** The `state` of one watch (`crates/troupe-protocol/fixtures/ws-watch.json`). */
function watchState(fixture: Fixture, store: Store, watch: string, scope: string): unknown {
  switch (watch) {
    case 'projects':
      return { projects: projectSummaries(fixture) }
    case 'agents':
      return agentSummaries(fixture)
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

/**
 * The host's session index (`ws-reply.json` `list_persisted_sessions`). A chat with no project
 * is a quick chat: the host stamps `kind: "quick"` and its `quickChatId`
 * (`list_persisted_sessions.quick_chat` in `crates/troupe-protocol/fixtures/handwritten.json`),
 * and the web client files only `kind: "quick"` entries under Quick chats
 * (`lib/acp-history-persistence.ts` `quickSessions`).
 */
export function persistedSessions(fixture: Fixture) {
  return fixture.chats.map((chat) => {
    const events = fixture.transcripts[chat.id] ?? []
    const quick = chat.projectId === null ? { kind: 'quick', quickChatId: `qc-${chat.id}` } : {}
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
      logEpoch: `epoch-${chat.id}`,
      ...quick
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
      return ok({
        value: entry?.value ?? null,
        revision: entry?.revision ?? 0,
        clientInstanceId: null
      })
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
    case 'connect.status': {
      // `handwritten.json` `connect.status`: the page host's own Connect link.
      const self = fixture.hosts.find((host) => host.id === fixture.activeHostId)
      return ok({
        linked: true,
        connectUrl: 'https://connect.usetroupe.dev',
        hostId: self?.id ?? null,
        displayName: self?.name ?? null,
        e2eeOnly: false,
        workspaceRoot: '/src',
        relayConnected: true
      })
    }
    case 'list_claude_accounts':
    case 'list_codex_accounts':
    case 'list_antigravity_accounts':
      return ok({
        accounts: [{ id: 'default', name: 'Default', builtin: true, signedIn: true }],
        defaultAccountId: 'default',
        projectAccounts: {},
        chatAccounts: {},
        autoSwitch: false
      })
    case 'list_claude_usage':
    case 'list_codex_usage':
    case 'list_antigravity_usage':
      return ok({ usage: [] })
    case 'list_persisted_sessions':
      return ok(persistedSessions(fixture))
    case 'list_agents':
      return ok(agentSummaries(fixture))
    case 'spawn_agent': {
      // The launcher warms its agent; answer with a second runtime agent (`ws-reply.json` `spawn_agent`).
      const summary = agentSummaries(fixture)[0]
      const config = (payload.config ?? {}) as { configId?: string }
      return ok({
        agentId: 'agent-launcher',
        capabilities: summary.capabilities,
        authMethods: [],
        hostAuthReady: true,
        stableNamespace: `config:${config.configId ?? summary.configId}`
      })
    }
    case 'create_session':
      // The launcher's warm session (`ws-reply.json` `create_session`); it stays empty.
      return ok({ sessionId: 'launcher-session' })
    case 'get_session_payload':
    case 'get_session_payload_tail':
    case 'get_session_payload_before':
      return ok(emptyPayload(fixture, String(payload.sessionId)))
    case 'get_session_cursor': {
      const sessionId = String(payload.sessionId)
      const headSeq = fixture.transcripts[sessionId]?.at(-1)?.seq ?? 0
      // Watermark 0 matches the empty history page: the subscribe replays the whole log.
      return ok({ sessionId, watermark: 0, logEpoch: `epoch-${sessionId}`, headSeq })
    }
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
      case '/acp/catalog':
        return json({ success: true, data: catalog(fixture) })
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
        if (DEBUG)
          console.error(`[stub] ws +${Date.now() - started}ms <- ${String(raw).slice(0, 200)}`)
        let frame: { id?: string; type?: string; payload?: Record<string, unknown> }
        try {
          frame = JSON.parse(String(raw))
        } catch {
          return
        }
        if (!frame.id || !frame.type) return
        if (frame.type === 'subscribe' || frame.type === 'open_persisted_session') {
          const sessionId = String(frame.payload?.sessionId ?? '')
          const after = Number(frame.payload?.lastSeq ?? frame.payload?.afterSeq ?? 0)
          ws.send(
            JSON.stringify({ id: frame.id, ok: true, payload: subscribed(fixture, sessionId) })
          )
          ws.send(JSON.stringify(eventsFrame(fixture, sessionId, after)))
          return
        }
        if (frame.type === 'load_session') {
          // `ws-reply.json` `load_session`: the log is visible from `visible_at` on.
          const sessionId = String(frame.payload?.sessionId ?? '')
          const head = fixture.transcripts[sessionId]?.at(-1)?.seq ?? 0
          ws.send(JSON.stringify({ id: frame.id, ok: true, payload: {}, visible_at: head }))
          ws.send(JSON.stringify(eventsFrame(fixture, sessionId)))
          return
        }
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
