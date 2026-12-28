/**
 * Puts the version 3 mockup's data (`tour-world.ts`) on the test server for the `tour-*` flows:
 * its four projects with their changed files, its agents, connectors, pull requests and chats.
 * It replaces what the other flows are seeded with, so the tour runs by itself.
 *
 * Seeding takes longer than one call of a flow may, so `POST /tour/seed` starts it and `POST /tour/state`
 * says when it is done.
 */
import { execFile } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises'
import { dirname, join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { promisify } from 'node:util'
import type { State } from './fake-gh/scenario'
import {
  AGENTS,
  type AgentKey,
  CHANGED,
  CHATS,
  type Chat,
  COMPUTER,
  CONNECTORS,
  EXTRA,
  github,
  LIVE,
  PROJECTS,
  type ProjectId,
  QUIET,
  texts,
  UNCHANGED
} from './tour-world'

/** `empty`: no chat yet. `quiet`: only chats that ended and were read. `full`: all of them. */
export type Stage = 'empty' | 'quiet' | 'full'
export const STAGES: readonly string[] = ['empty', 'quiet', 'full'] satisfies Stage[]

/** What the tour needs of one connection to the server (`Ws` in `server-fixture.ts`). */
interface Connection {
  request<T = Record<string, unknown>>(
    type: string,
    payload: unknown,
    timeoutMs?: number,
    commandId?: string | null
  ): Promise<T>
  close(): void
}

/** The parts of the fixture the tour uses. */
export interface TourHost {
  stateDir: string
  workspace: string
  stop(): Promise<void>
  start(): Promise<void>
  connect(): Promise<Connection>
  github(state: State): Promise<void>
  archiveChat(sessionId: string, archived: boolean): Promise<unknown>
}

const TOUR_AGENT = join(import.meta.dir, 'tour-agent.ts')
const HOUR = 60 * 60 * 1000
const run = promisify(execFile)

const config = (key: AgentKey) => ({
  configId: `tour-${key}`,
  name: AGENTS[key].name,
  command: 'bun',
  args: [TOUR_AGENT],
  env: { TOUR_AGENT: key },
  allowTerminal: false
})

/** When a quiet chat last said something. One of today's stays today just after midnight. */
function lastWord(chat: Chat): number {
  const day = new Date()
  const ago = chat.ago ?? { hours: 0 }
  if ('days' in ago) {
    day.setDate(day.getDate() - ago.days)
    return day.setHours(...ago.at, 0, 0)
  }
  return Math.max(Date.now() - ago.hours * HOUR, day.setHours(0, 1, 0, 0))
}

export class Tour {
  stage: Stage | null = null
  busy = false
  error: string | null = null
  /** Held while turns run: a waiting command belongs to the connection that sent the prompt. */
  private live: Connection | null = null
  private sessions: Record<string, string> = {}

  constructor(
    private readonly host: TourHost,
    private readonly note: (message: string) => void
  ) {}

  state() {
    return { stage: this.stage, busy: this.busy, error: this.error, sessions: this.sessions }
  }

  /** Starts over and stops at [stage], without waiting for it. */
  seed(stage: Stage): void {
    this.inBackground(`seed ${stage}`, async () => {
      this.stage = null
      this.live?.close()
      this.live = null
      this.sessions = {}
      await this.host.stop()
      await this.writeWorld()
      await this.host.start()
      await this.writeSettings()
      if (stage !== 'empty') await this.quietChats(stage)
      if (stage === 'full') await this.liveChats()
      this.stage = stage
    })
  }

  /** Starts one chat of `EXTRA` in the seeded world. */
  chat(id: string): void {
    const chat = (EXTRA as Record<string, Chat>)[id]
    if (!chat) throw new Error(`no chat ${id}`)
    this.inBackground(`chat ${id}`, async () => {
      this.live ??= await this.host.connect()
      await this.start(this.live, id, chat)
    })
  }

  /** The connectors of the mockup, or the same without one, for a computer that lacks it. */
  async connectors(without: string | null): Promise<{ names: string[] }> {
    const left = CONNECTORS.filter((connector) => connector.name !== without)
    await this.onServer((ws) => this.put(ws, 'shared/lww/acp/mcp-servers', left))
    return { names: left.map((connector) => connector.name) }
  }

  private inBackground(what: string, work: () => Promise<void>): void {
    if (this.busy) throw new Error('the tour is still being seeded')
    this.busy = true
    this.error = null
    const from = Date.now()
    work()
      .then(
        () => this.note(`tour: ${what} took ${Date.now() - from} ms`),
        (error) => {
          this.error = String(error)
          this.note(`tour: ${what} failed: ${error}`)
        }
      )
      .finally(() => {
        this.busy = false
      })
  }

  private async onServer<T>(work: (ws: Connection) => Promise<T>): Promise<T> {
    const ws = await this.host.connect()
    try {
      return await work(ws)
    } finally {
      ws.close()
    }
  }

  private folder(project: ProjectId): string {
    const { name } = PROJECTS.find(({ id }) => id === project)!
    return join(this.host.workspace, name)
  }

  /** Everything the server reads from disk when it starts. */
  private async writeWorld(): Promise<void> {
    const { stateDir } = this.host
    await rm(join(stateDir, 'sessions'), { recursive: true, force: true })
    await writeFile(
      join(stateDir, 'projects.json'),
      JSON.stringify({
        schemaVersion: 4,
        projects: PROJECTS.map(({ id, name }) => ({
          id,
          name,
          path: this.folder(id),
          color: 'blue',
          isArchived: false
        }))
      })
    )
    const identityPath = join(stateDir, 'remote', 'identity.json')
    const identity = JSON.parse(await readFile(identityPath, 'utf8'))
    await writeFile(identityPath, JSON.stringify({ ...identity, displayName: COMPUTER }), {
      mode: 0o600
    })
    for (const { id, name } of PROJECTS) await this.writeRepository(id, name)
    await this.host.github(github())
  }

  /** One commit that GitHub has too, and the project's changes on top of it. */
  private async writeRepository(project: ProjectId, name: string): Promise<void> {
    const dir = this.folder(project)
    await rm(dir, { recursive: true, force: true })
    const put = async (path: string, text: string) => {
      await mkdir(dirname(join(dir, path)), { recursive: true })
      await writeFile(join(dir, path), text)
    }
    const git = (...args: string[]) =>
      run('git', args, { cwd: dir, env: { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null' } })
    for (const path of UNCHANGED[project]) await put(path, `${path} of ${name}\n`)
    const changed = CHANGED[project]
    for (const edit of changed) if (edit.kind !== 'A') await put(edit.path, texts(edit).before)
    await git('init', '-q', '-b', 'main')
    await git('config', 'user.name', 'Troupe E2E')
    await git('config', 'user.email', 'e2e@example.invalid')
    await git('config', 'commit.gpgsign', 'false')
    await git('add', '-A')
    await git('commit', '-q', '-m', 'Use one place for colours')
    await git('remote', 'add', 'origin', `https://github.com/troupe-e2e/${name}.git`)
    await git('update-ref', 'refs/remotes/origin/main', 'HEAD')
    if (project === 'web') {
      const copy = join(this.host.workspace, 'tour-worktrees', 'rate-limit')
      await rm(copy, { recursive: true, force: true })
      await git('worktree', 'add', '-q', '-b', 'rate-limit', copy)
    }
    await git('config', 'branch.main.remote', 'origin')
    await git('config', 'branch.main.merge', 'refs/heads/main')
    for (const edit of changed) {
      if (edit.kind === 'D') await rm(join(dir, edit.path))
      else await put(edit.path, texts(edit).after)
    }
  }

  private async put(ws: Connection, key: string, data: unknown): Promise<void> {
    const { revision } = await ws.request<{ revision?: number }>('store_read', { key })
    await ws.request('store_write', {
      key,
      value: { _version: 1, data },
      baseRevision: revision ?? 0
    })
  }

  private writeSettings(): Promise<void> {
    const agents = (Object.keys(AGENTS) as AgentKey[]).map((key) => ({
      ...config(key),
      id: `tour-${key}`,
      templateId: AGENTS[key].templateId
    }))
    return this.onServer(async (ws) => {
      await this.put(ws, 'shared/lww/acp/agents', agents)
      await this.put(ws, 'shared/lww/acp/mcp-servers', CONNECTORS)
    })
  }

  /** Makes the chat and sends its prompt. Returns once its turn ended, or runs or waits. */
  private async start(ws: Connection, id: string, chat: Chat): Promise<void> {
    const { agentId } = await ws.request<{ agentId: string }>(
      'spawn_agent',
      { config: config(chat.agent), projectId: chat.project },
      60_000
    )
    const cwd = chat.project ? this.folder(chat.project) : ''
    const known = this.sessions[id]
    if (known) {
      await ws.request(
        'load_session',
        { agentId, sessionId: known, cwd, mcpServers: [] },
        30_000,
        randomUUID()
      )
    } else {
      const created = await ws.request<{ sessionId: string }>('create_session', {
        agentId,
        cwd,
        mcpServers: [],
        ephemeral: false,
        ...(chat.project ? { projectId: chat.project } : { kind: 'quick' })
      })
      this.sessions[id] = created.sessionId
    }
    const sessionId = this.sessions[id]!
    const turnId = randomUUID()
    const turn = ws
      .request(
        'send_prompt',
        {
          agentId,
          sessionId,
          text: `[TOUR:${id}]`,
          displayContent: [{ type: 'text', text: chat.you }],
          turnId
        },
        60 * 60_000,
        turnId
      )
      .catch((error) => this.note(`tour: the turn of ${id} ended with ${error}`))
    await Promise.race([turn, sleep(2_000)])
    await ws.request('rename_session', { sessionId, title: chat.title })
  }

  /**
   * Chats end now, so their age is written into the store while the server is stopped. The server
   * also forgets there what was unread, so they come back as read.
   */
  private async quietChats(stage: Stage): Promise<void> {
    const branch = LIVE.rate.branch
    await this.onServer(async (ws) => {
      for (const [id, chat] of Object.entries(QUIET)) await this.start(ws, id, chat)
      // Only a stored chat can be given a branch, so this one is made here and runs later.
      if (stage === 'full') {
        const { agentId } = await ws.request<{ agentId: string }>(
          'spawn_agent',
          { config: config(LIVE.rate.agent), projectId: LIVE.rate.project },
          60_000
        )
        const { sessionId } = await ws.request<{ sessionId: string }>('create_session', {
          agentId,
          cwd: this.folder(LIVE.rate.project),
          mcpServers: [],
          ephemeral: false,
          projectId: LIVE.rate.project
        })
        this.sessions.rate = sessionId
      }
    })
    await this.host.stop()
    const root = join(this.host.stateDir, 'sessions')
    const ids = new Map(Object.entries(this.sessions).map(([id, session]) => [session, id]))
    for (const entry of await readdir(root, { withFileTypes: true })) {
      if (!entry.isDirectory()) continue
      const path = join(root, entry.name, 'metadata.json')
      const stored = JSON.parse(await readFile(path, 'utf8'))
      const id = ids.get(stored.sessionId)
      if (!id) continue
      const chat = CHATS[id]!
      const at = id === 'rate' ? stored.lastActivityAt : lastWord(chat)
      const worktreeBranch = id === 'rate' ? branch : (chat.branch ?? null)
      await writeFile(
        path,
        JSON.stringify({ ...stored, createdAt: at, lastActivityAt: at, worktreeBranch })
      )
    }
    await this.host.start()
    // The phone offers Pin and Archive once a desktop made the shared layout.
    const first = this.sessions.icons!
    await this.host.archiveChat(first, true)
    await this.host.archiveChat(first, false)
  }

  private async liveChats(): Promise<void> {
    const ws = await this.host.connect()
    this.live = ws
    for (const [id, chat] of Object.entries(LIVE)) {
      await this.start(ws, id, chat)
      // Its agent is ending. The next chat gets a new one.
      if (id === 'hooks') await sleep(2_000)
    }
  }
}
