/**
 * The troupe-server the Android E2E flows drive (`.github/workflows/android-e2e.yml`).
 *
 *   bun apps/android/e2e/server-fixture.ts
 *
 * It starts one isolated troupe-server on 127.0.0.1 (the emulator reaches it as
 * http://10.0.2.2:<port>) with the repo's fake ACP agent (`tests/e2e/fake-longrun-agent.ts`),
 * two projects, and one finished chat, then serves a small control API on 127.0.0.1 that the
 * Maestro flows call from `runScript` (`flows/scripts/*.js`):
 *
 *   POST /pair?access=view-only   a fresh pairing link for the emulator: {link, code, hostId, key}
 *                          (access is full-control unless the query says view-only)
 *   POST /devices/ask?name=N   another device pairs while the server asks first, so it waits for the
 *                          phone: {name, code} with the six digits it shows, as "482 913"
 *   POST /devices/standing?name=N   that device connects again: {approval, access}, and `refused`
 *                          with the reason when it is not let in
 *   GET  /chats            the host's chat list: {chats: [{sessionId, title, projectId, ...}]}
 *   POST /chats/create?prompt=&project=&subdir=   one more chat, made as the seeded one, in the project with
 *                          that id (alpha-app without one): {sessionId, title}. A turn that
 *                          does not end within 5 s (a pending permission) keeps running.
 *   POST /chats/rename?sessionId=&title=   rename a chat as another device would
 *   POST /chats/archive?sessionId=&archived=1|0   archive a chat, or bring it back, as the desktop does
 *   GET  /chats/places     what the computer holds of them: {layout, places: {<sessionId>: {pinKey?, archivedAt?}}},
 *                          layout false while no desktop made one
 *   POST /chats/switch?sessionId=&draft=   switch that chat from Fake Longrun to Fake Second the way
 *                          the PWA does (spawn, create, record_agent_switch, handoff send_prompt);
 *                          waits up to 30 s for the handoff turn: {sessionId, sourceId, summaryText}
 *   POST /connectors/seed?servers=1   the host's connector list: one program and one address that are on,
 *                          and one program that is off. No parameter: an empty list. {ids}
 *                          servers=sign-in: one that wants a sign-in at the provider in
 *                          `fake-provider.ts`, new each time
 *   POST /server/stop      kill the server (SIGTERM, then SIGKILL)
 *   POST /server/start     start it again on the same port and state
 *   POST /server/restart?downMs=10000   stop now, start after downMs, answer at once
 *   POST /server/freeze    the server stops answering but its sockets stay open (SIGSTOP)
 *   POST /server/thaw      it goes on where it stopped (SIGCONT)
 *   POST /mark?flow=&name= record a timestamp in marks.jsonl (the suite's timers)
 *   GET  /state            {serverUp, port, hostId, hostName, projects, seededChat}
 *   POST /skills           {listed}: whether this server lists skills over the socket, which the
 *                          app needs for its Skills row. A server older than #3436 refuses it
 *   POST /subagents?enabled=1&maxRunning=5   the server's own subagent settings, {enabled, maxRunning,
 *                          maxDepth}: once they are as asked, or after 5 s as they are then
 *   POST /wait?ms=5000     answer after ms (at most 8000): the flows' clock for long waits
 *   POST /gfx?action=reset  `adb shell dumpsys gfxinfo <APP_ID> reset`: frame stats start now
 *   POST /gfx?action=dump&flow=F&name=N   `dumpsys gfxinfo <APP_ID>` into <F>/gfxinfo-<N>.txt and
 *                          one summary line in perf.jsonl. Perf evidence, not a gate: an adb
 *                          failure answers 200 with `error` and is recorded the same way.
 *   POST /device?animations=1&nav=gestures|buttons|default&touches=1   the emulator's animation speed (0 removes
 *                          them, 5 plays them five times slower), its navigation bar, and the dot under a finger
 *   POST /swipe?edge=left|right&to=50&end=release|cancel&shot=F/N   a back swipe that stops with the
 *                          finger down at `to` percent of the width, saves the screen there as
 *                          <F>/<N>.png, then lets go or goes back to the edge
 *   POST /tap-back?x=50&y=28   a tap at that percent of the screen and the back key 0.4 s after it,
 *                          closer together than a flow can send them
 *   POST /phone?do=kill|lock|lock-hidden|wake|unlock|shade|shade-close   `kill` ends the app's process and leaves
 *                          the app installed and not stopped, as the system does when it needs memory:
 *                          press Home first. `lock` turns the screen off, `wake` shows the lock screen.
 *                          `lock-hidden` locks with a PIN and hides content; `unlock` undoes both.
 *                          `dark` and `light` set the phone's theme, which an app on System follows, `clock24` its clock
 *   POST /agent/start?delayMs=5000&fail=1   how the fake agents answer their next `initialize`:
 *                          after delayMs, and with an error when fail=1. No parameters: at once.
 *                          steer=1: they take a message into a running turn.
 *                          models=composer: sessions in any folder have the models of a composer-row-e2e one;
 *                          models=own-settings: three models, each with settings of its own. Sessions read
 *                          it as they open, also those of a running agent.
 *                          A running agent is not touched, so restart the server first.
 *   POST /touch?x=91&y=58.2   a finger on that percent of the screen for 60 ms, through the emulator's
 *                          touch screen, so `/device?touches=1` draws it in a recording
 *   POST /repo/write?path=docs/guide.md   an agent's edit in alpha-app: one more line at the end of that file
 *   POST /repo/picture?path=charts/sales.jpg   an agent's picture in alpha-app: `media/c1-photo.jpg`, or
 *                          `media/c2-run.mp4` for .mp4, or 1.4 MB of stripes for .bmp. git does not see it
 *   POST /repo/check?committed=README.md&left=docs/guide.md&title=T   what is on disk in alpha-app: the files
 *                          of the last commit, those still changed, and its title; 409 when they differ
 *   POST /github/mode?mode=connected|signed_out|cli_missing   what the server's `gh` reports:
 *                          signed in as gn, signed out, or not installed. Leaving `connected`
 *                          restarts the server first, since it trusts a signed-in answer for 60 s
 *                          (`github/service.rs` INVENTORY_TTL): {mode, restarted}
 *   POST /github/reset     the GitHub data as seeded and mode `connected`; restarts a running
 *                          server so its 30 s read cache is dropped: {mode, restarted}
 *   POST /tour/seed?stage=empty|quiet|full   replaces projects, agents, connectors and chats with the
 *                          design's (`tour.ts`), in the background. Only the `tour-*` flows do this
 *   POST /tour/chat?id=links|form|plan|issues   one more chat of the design, in the background
 *   POST /tour/connectors?without=Linear   the design's connectors, all or without that one: {names}
 *   POST /tour/state       {busy, error}
 *
 * alpha-app is seeded as a git repository with one commit (README.md, docs/guide.md, src/main.ts)
 * and an `origin` of https://github.com/troupe-e2e/alpha-app.git; beta-service is no repository
 * and has an icon in public/favicon.svg.
 *
 * Everything is throwaway (mkdtemp state and workspace). The server never sees the host's
 * GitHub login: GH_CONFIG_DIR points at an empty directory and the server runs the fake `gh`
 * in `fake-gh/` (the repository, items and checks are in `fake-gh/scenario.ts`; every call it
 * gets lands in E2E_OUT/fake-gh.log).
 *
 * Env: TROUPE_SERVER_BIN (required), E2E_PORT (8188), E2E_CONTROL_PORT (8190),
 * E2E_PUBLIC_BASE (http://10.0.2.2:<port>), E2E_OUT (logs, default ./android-e2e-out),
 * APP_ID (the app under test for /gfx, dev.usetroupe.android.staging; run-suite.sh exports it).
 *
 * Wire shapes, all on `/ws` with the legacy token principal:
 * - `authenticate` {token, protocolVersion, deviceId, clientInstanceId[, hostLocalToken]}
 *   (`tests/e2e/helpers.ts` wsRequest, `remote-access.spec.ts` operatorSocket).
 * - `store_read` / `store_write` `shared/lww/acp/agents` with `baseRevision`
 *   (`tests/e2e/helpers.ts` storeWrite; the app reads the same key, `PickerRepository.kt`).
 * - the same two for `shared/lww/acp/mcp-servers` (`src/renderer/lib/acp-mcp-persistence.ts`).
 * - `store_write` `shared/cas/sidebar/layout` with `expected`, the whole value it replaces
 *   (`src/renderer/lib/sidebar-layout-sync.ts`; the app writes the same key, `SidebarLayoutRepository.kt`).
 * - `spawn_agent` {config, projectId}, `create_session` {agentId, cwd, mcpServers, ephemeral,
 *   projectId}, `send_prompt` {agentId, sessionId, text, turnId[, displayContent]}
 *   (`crates/troupe-protocol` `src/ws/names.rs`; payloads as `apps/android/core/model/.../Agents.kt`
 *   and `Sessions.kt`; `displayContent` is `src-tauri/src/web/ws/prompts.rs` SendPromptPayload).
 * - `record_agent_switch` {sessionId, fromConfigId, toConfigId, newSessionId, summaryText}: exactly
 *   these five, the payload denies unknown fields (`crates/troupe-protocol/src/ws/payloads.rs`
 *   RecordAgentSwitchPayload); ledgered as `command(Replay::Payload)`
 *   (`src-tauri/src/web/command_ledger/class.rs`). `get_session_payload` {sessionId} answers
 *   `src-tauri/src/acp/session_payload.rs` MaterializedSessionPayload.
 * - `listeners_set_tunnel` + `pairing.create` {access} need the host-local credential
 *   (`src-tauri/src/web/ws/pairing.rs` handle_pairing_create). The reply's link is built on the
 *   external tunnel URL; the emulator's link keeps its `pair`, `host` and `key` fields on the
 *   LAN base instead, which is the shape `pairing_url` gives a LAN route
 *   (`src-tauri/src/web/auth/pairing.rs`).
 */

import { type ChildProcess, execFile, spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { createWriteStream, existsSync, type WriteStream } from 'node:fs'
import {
  appendFile,
  chmod,
  copyFile,
  mkdir,
  mkdtemp,
  readFile,
  rename,
  rm,
  writeFile
} from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { basename, dirname, join, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { promisify } from 'node:util'
import { WS_PROTOCOL_VERSION } from '../../../src/shared/types/generated/protocol'
import { seededServerArgs } from '../../../tests/e2e/seeded-server-args'
import { freshState, type Mode, type State } from './fake-gh/scenario'
import { FakeProvider } from './fake-provider'
import { SecondDevice } from './second-device'
import { STAGES, type Stage, Tour } from './tour'

const REPO_ROOT = resolve(fileURLToPath(new URL('.', import.meta.url)), '../../..')
const SERVER_BIN = resolve(REPO_ROOT, required('TROUPE_SERVER_BIN'))
const PORT = Number(process.env.E2E_PORT ?? 8188)
const CONTROL_PORT = Number(process.env.E2E_CONTROL_PORT ?? 8190)
/** The fake sign-in provider: what the computer calls, and the page the person sees. */
const PROVIDER_PORT = Number(process.env.E2E_PROVIDER_PORT ?? 8192)
const PROVIDER_PAGE_PORT = Number(process.env.E2E_PROVIDER_PAGE_PORT ?? 8193)
const PUBLIC_BASE = process.env.E2E_PUBLIC_BASE ?? `http://10.0.2.2:${PORT}`
const OUT = resolve(process.env.E2E_OUT ?? 'android-e2e-out')
/** A Mac of CI that has just booted a simulator took 34 s to the first open port. */
const START_LIMIT_MS = 150_000
const TOKEN = 'android-e2e-token'
const FAKE_AGENT = join(REPO_ROOT, 'tests/e2e/fake-longrun-agent.ts')
const FAKE_GH = join(REPO_ROOT, 'apps/android/e2e/fake-gh/gh')
/** What the fake agents read before they answer `initialize` (START_PLAN_FILE). */
const START_PLAN = join(OUT, 'agent-start.json')
const PROJECT_ICON =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect width="32" height="32" fill="#ff6600"/><circle cx="16" cy="16" r="7" fill="#fff"/></svg>'
const GITHUB_REMOTE = 'https://github.com/troupe-e2e/alpha-app.git'

const run = promisify(execFile)

/** The stored `shared/cas/sidebar/layout` value, as far as `/chats/archive` reads it. */
interface SidebarRecord {
  data: {
    chats: Record<string, { archivedAt?: number; pinKey?: string }>
    [field: string]: unknown
  }
  [field: string]: unknown
}

/** A 24-bit BMP of a red, a green and a blue stripe. Its rows run from the bottom up, so red is the end of the file. */
function stripes(width: number, height: number): Buffer {
  const row = Math.ceil((width * 3) / 4) * 4
  const bmp = Buffer.alloc(54 + row * height)
  bmp.write('BM', 0, 'latin1')
  bmp.writeUInt32LE(bmp.length, 2)
  bmp.writeUInt32LE(54, 10)
  bmp.writeUInt32LE(40, 14)
  bmp.writeInt32LE(width, 18)
  bmp.writeInt32LE(height, 22)
  bmp.writeUInt16LE(1, 26)
  bmp.writeUInt16LE(24, 28)
  for (let y = 0; y < height; y++) {
    const channel = Math.floor((y * 3) / height)
    for (let x = 0; x < width; x++) bmp[54 + y * row + x * 3 + channel] = 200
  }
  return bmp
}

/**
 * alpha-app is a git repository with one commit, for the Files tab flow (`flows/files-git.yaml`):
 * a Markdown README with a relative link, a docs page and a source file. The identity is local to
 * the repository, so the runner's git config is never read or changed.
 */
async function seedRepo(dir: string): Promise<void> {
  await mkdir(join(dir, 'docs'), { recursive: true })
  await mkdir(join(dir, 'src'), { recursive: true })
  await writeFile(
    join(dir, 'README.md'),
    '# Alpha app\n\nA small app the Android suite browses.\n\nRead the [guide](docs/guide.md).\n\n- one\n- two\n'
  )
  await writeFile(join(dir, 'docs', 'guide.md'), '# Guide\n\nStart here.\n')
  await writeFile(join(dir, 'src', 'main.ts'), "export const greeting = 'hello'\n")
  const git = (...args: string[]) =>
    run('git', args, { cwd: dir, env: { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null' } })
  await git('init', '-q', '-b', 'main')
  await git('config', 'user.name', 'Troupe E2E')
  await git('config', 'user.email', 'e2e@example.invalid')
  await git('config', 'commit.gpgsign', 'false')
  await git('add', '-A')
  await git('commit', '-q', '-m', 'Initial commit')
  await git('remote', 'add', 'origin', GITHUB_REMOTE)
}

/** What git on the server's disk says: the last commit's title and files, and what is still changed. */
async function repoState(dir: string): Promise<{ title: string; committed: string; left: string }> {
  const gitLines = async (...args: string[]) => {
    const { stdout } = await run('git', args, { cwd: dir })
    return stdout.split('\n').filter((line) => line.trim() !== '')
  }
  const [title = ''] = await gitLines('log', '-1', '--format=%s')
  const committed = await gitLines('show', '--name-only', '--format=', 'HEAD')
  const changed = await gitLines('status', '--porcelain', '--untracked-files=all')
  return {
    title,
    committed: committed.sort().join(','),
    left: changed
      .map((line) => line.slice(3))
      .sort()
      .join(',')
  }
}

type GithubMode = Mode | 'cli_missing'

/**
 * The fake `gh` the server runs, through a launcher in a directory that leads the server's PATH.
 * The host looks `gh` up on its login shell's PATH, then the inherited one (`github/runner.rs`
 * gh_search_path, `pty/env_refresh.rs` apply_fresh_path); a login shell starts from the inherited
 * PATH and only adds to it, so the launcher stays ahead of a real gh in /usr/bin. `setup` checks
 * that the server really ran it.
 */
class FakeGh {
  mode: GithubMode = 'connected'

  private constructor(
    private readonly binDir: string,
    private readonly statePath: string,
    readonly logPath: string
  ) {}

  static async create(): Promise<FakeGh> {
    const dir = await mkdtemp(join(tmpdir(), 'android-e2e-fake-gh-'))
    await mkdir(join(dir, 'bin'))
    const gh = new FakeGh(join(dir, 'bin'), join(dir, 'state.json'), join(OUT, 'fake-gh.log'))
    await gh.reset()
    return gh
  }

  env(): Record<string, string> {
    return {
      PATH: `${this.binDir}:${process.env.PATH ?? ''}`,
      FAKE_GH_STATE: this.statePath,
      FAKE_GH_LOG: this.logPath
    }
  }

  async reset(): Promise<void> {
    await writeFile(this.statePath, JSON.stringify(freshState(), null, 1))
    await this.writeLauncher(true)
    this.mode = 'connected'
  }

  /** Another repository than the seeded one, until the next reset. */
  async show(state: State): Promise<void> {
    await writeFile(this.statePath, JSON.stringify(state, null, 1))
  }

  async setMode(mode: GithubMode): Promise<void> {
    if (mode !== 'cli_missing') {
      const state = JSON.parse(await readFile(this.statePath, 'utf8')) as ReturnType<
        typeof freshState
      >
      await writeFile(this.statePath, JSON.stringify({ ...state, mode }, null, 1))
    }
    await this.writeLauncher(mode !== 'cli_missing')
    this.mode = mode
  }

  /**
   * `gh` runs the fake with the fixture's bun. Not installed is a `gh` whose interpreter is
   * missing: spawning it fails with ENOENT, the error the host reads as no gh at all.
   */
  private async writeLauncher(installed: boolean): Promise<void> {
    const temp = join(this.binDir, '.gh.tmp')
    await writeFile(
      temp,
      installed
        ? `#!/bin/sh\nexec '${process.execPath}' '${FAKE_GH}' "$@"\n`
        : '#!/nonexistent/gh-is-not-installed\n'
    )
    await chmod(temp, 0o755)
    await rename(temp, join(this.binDir, 'gh'))
  }
}
const APP_ID = process.env.APP_ID?.trim() || 'dev.usetroupe.android.staging'

/** What the flows match on. Keep in sync with `flows/*.yaml`. */
export const SEED = {
  projects: [
    { id: 'e2e-alpha', name: 'alpha-app', dir: 'alpha-app' },
    { id: 'e2e-beta', name: 'beta-service', dir: 'beta-service' }
  ],
  chatPrompt: '[REPLY:120] Seeded chat from the fixture',
  agent: {
    configId: 'fake-longrun',
    name: 'Fake Longrun',
    command: 'bun',
    args: [FAKE_AGENT],
    env: { START_PLAN_FILE: START_PLAN } as Record<string, string>,
    allowTerminal: false
  },
  // A second config on the same fake, so a chat can switch agents (`flows/switch-read.yaml`). The
  // host spawns one process per config; the fake keeps no state between sessions.
  secondAgent: {
    configId: 'fake-second',
    name: 'Fake Second',
    command: 'bun',
    args: [FAKE_AGENT],
    env: { START_PLAN_FILE: START_PLAN } as Record<string, string>,
    allowTerminal: false
  }
} as const

/** The stored-config shape `shared/lww/acp/agents` holds (`PickerRepository.kt` reads it). */
const storedAgent = (agent: typeof SEED.agent | typeof SEED.secondAgent) => ({
  id: agent.configId,
  templateId: agent.configId,
  ...agent
})

function required(name: string): string {
  const value = process.env[name]?.trim()
  if (!value) throw new Error(`${name} is required`)
  return value
}

type Frame = {
  id?: string
  type?: string
  ok?: boolean
  payload?: Record<string, unknown>
  err?: { code?: string; message?: string }
}

type SubagentSettings = { enabled: boolean; maxRunning: number; maxDepth: number }

/** One authenticated `/ws` connection with id-correlated requests. */
class Ws {
  private next = 0
  private readonly waiters = new Map<string, (frame: Frame) => void>()

  private constructor(private readonly socket: WebSocket) {
    socket.addEventListener('message', (event) => {
      let frame: Frame
      try {
        frame = JSON.parse(String(event.data)) as Frame
      } catch {
        return
      }
      if (frame.id && frame.ok !== undefined) {
        this.waiters.get(frame.id)?.(frame)
        this.waiters.delete(frame.id)
      }
    })
  }

  static async open(auth: Record<string, unknown> = {}): Promise<Ws> {
    const socket = new WebSocket(`ws://127.0.0.1:${PORT}/ws`)
    await new Promise<void>((done, fail) => {
      socket.addEventListener('open', () => done(), { once: true })
      socket.addEventListener('error', () => fail(new Error('ws open failed')), { once: true })
    })
    const ws = new Ws(socket)
    await ws.request('authenticate', {
      token: TOKEN,
      protocolVersion: WS_PROTOCOL_VERSION,
      deviceId: 'android-e2e-fixture',
      clientInstanceId: `fixture-${randomUUID()}`,
      ...auth
    })
    return ws
  }

  /**
   * One request frame `{id, type, payload, command_id}` (`crates/troupe-protocol/src/ws/frames.rs`
   * `WsRequest`). Ledgered commands such as `spawn_agent` are refused without a `command_id`
   * (`src-tauri/src/web/ws/commands.rs`, classes in `command_ledger/class.rs`), so those carry
   * a fresh one. `send_prompt`'s must equal its `turnId`. Operator requests such as
   * `pairing.create` go without one.
   */
  request<T = Record<string, unknown>>(
    type: string,
    payload: unknown,
    timeoutMs = 30_000,
    commandId: string | null = LEDGERED.has(type) ? randomUUID() : null
  ): Promise<T> {
    const id = `fx-${++this.next}`
    return new Promise<T>((done, fail) => {
      const timer = setTimeout(() => {
        this.waiters.delete(id)
        fail(new Error(`${type} timed out after ${timeoutMs} ms`))
      }, timeoutMs)
      this.waiters.set(id, (frame) => {
        clearTimeout(timer)
        if (frame.ok) done((frame.payload ?? {}) as T)
        else fail(new Error(`${type} refused: ${frame.err?.code} ${frame.err?.message}`))
      })
      this.socket.send(
        JSON.stringify(
          commandId ? { id, type, payload, command_id: commandId } : { id, type, payload }
        )
      )
    })
  }

  close(): void {
    this.socket.close()
  }
}

/** The ledgered requests the fixture sends (`src-tauri/src/web/command_ledger/class.rs`). */
const LEDGERED = new Set(['spawn_agent', 'create_session', 'send_prompt', 'record_agent_switch'])

/**
 * A handoff summary in the PWA's shape (`components/chat/handoff-summary.ts` buildHandoffSummary):
 * the header, the one-line preamble, then one section per turn of `User: …` and `Agent: …` lines.
 * Long replies are cut, as the PWA's budget cuts them; the text need not match it byte for byte.
 */
export function handoffSummary(
  messages: { role?: string; blocks?: { type?: string; text?: string }[] }[],
  agentName: string
): string {
  const text = (m: (typeof messages)[number]) =>
    (m.blocks ?? [])
      .filter((b) => b.type === 'text' && b.text)
      .map((b) => b.text)
      .join('\n')
      .replace(/\s+/g, ' ')
      .trim()
  const sections: string[][] = []
  for (const message of messages) {
    const line = text(message)
    if (!line) continue
    if (message.role === 'user') sections.push([`User: ${line}`])
    else if (message.role === 'agent') {
      if (sections.length === 0) sections.push([])
      sections[sections.length - 1].push(
        `Agent: ${line.length > 160 ? `${line.slice(0, 160)}…` : line}`
      )
    }
  }
  if (sections.length === 0) return ''
  const preamble = `You are taking over a conversation previously handled by ${agentName}. Summary of the prior conversation:`
  return `# Conversation handoff\n\n${preamble}\n\n${sections.map((lines) => lines.join('\n')).join('\n\n')}`
}

class Fixture {
  private child: ChildProcess | null = null
  private log: WriteStream | null = null
  stateDir = ''
  workspace = ''
  hostId = ''
  seededChat: { sessionId: string; title: string } | null = null
  gh: FakeGh | null = null
  private provider: FakeProvider | null = null
  private tunnelSet = false

  async setup(): Promise<void> {
    await mkdir(OUT, { recursive: true })
    this.log = createWriteStream(join(OUT, 'server.log'), { flags: 'a' })
    this.stateDir = await mkdtemp(join(tmpdir(), 'android-e2e-state-'))
    this.workspace = await mkdtemp(join(tmpdir(), 'android-e2e-work-'))
    for (const project of SEED.projects)
      await mkdir(join(this.workspace, project.dir), { recursive: true })
    await seedRepo(join(this.workspace, SEED.projects[0].dir))
    // The icon the server finds for beta-service. For alpha-app it asks the Git host.
    const publicDir = join(this.workspace, SEED.projects[1].dir, 'public')
    await mkdir(publicDir)
    await writeFile(join(publicDir, 'favicon.svg'), PROJECT_ICON)
    this.gh = await FakeGh.create()
    // An existing host's registry that admits new devices without approval, as the
    // remote-access suite seeds it; a fresh install would hold each pairing for approval.
    const remote = join(this.stateDir, 'remote')
    await mkdir(remote, { mode: 0o700 })
    await writeFile(
      join(remote, 'devices.json'),
      JSON.stringify({
        version: 1,
        requireApproval: false,
        hostId: '',
        identityGeneration: 0,
        devices: []
      }),
      { mode: 0o600 }
    )
    await writeFile(
      join(this.stateDir, 'projects.json'),
      JSON.stringify({
        schemaVersion: 4,
        projects: SEED.projects.map((p) => ({
          id: p.id,
          name: p.name,
          path: join(this.workspace, p.dir),
          color: 'blue',
          isArchived: false
        }))
      })
    )
    await this.start()
    await this.checkFakeGh()
    // An interrupted run can leave its plan behind.
    await rm(START_PLAN, { force: true })
    await this.seed()
  }

  /** The server answers GitHub from the fake: signed in as the scenario's viewer. */
  private async checkFakeGh(): Promise<void> {
    const response = await fetch(`http://127.0.0.1:${PORT}/github/context`, {
      method: 'POST',
      headers: { authorization: `Bearer ${TOKEN}`, 'content-type': 'application/json' },
      body: JSON.stringify({ cwd: join(this.workspace, SEED.projects[0].dir) })
    })
    const reply = (await response.json()) as { data?: { auth?: { account?: string } } }
    if (reply.data?.auth?.account !== freshState().viewer) {
      throw new Error(
        `troupe-server did not run the fake gh: /github/context answered ${JSON.stringify(reply)} (calls in ${this.gh?.logPath})`
      )
    }
    note('server runs the fake gh')
  }

  connect(): Promise<Ws> {
    return Ws.open()
  }

  async github(state: State): Promise<void> {
    await this.gh?.show(state)
  }

  /** A restart drops what the host cached from gh (its auth answer, its reads). */
  async restart(): Promise<boolean> {
    if (!this.up) return false
    await this.stop()
    await this.start()
    return true
  }

  get up(): boolean {
    return this.child !== null && this.child.exitCode === null && this.child.signalCode === null
  }

  async start(): Promise<void> {
    if (this.up) return
    const ghConfig = await mkdtemp(join(tmpdir(), 'android-e2e-gh-'))
    const child = spawn(SERVER_BIN, seededServerArgs({ port: PORT, stateDir: this.stateDir }), {
      stdio: ['ignore', 'pipe', 'pipe'],
      env: {
        ...process.env,
        TERMUL_WEB_AUTH_TOKEN: TOKEN,
        TROUPE_REMOTE_POLICY: 'allow',
        ...this.gh?.env(),
        GH_CONFIG_DIR: ghConfig,
        GH_TOKEN: '',
        GITHUB_TOKEN: '',
        RUST_LOG: 'termul_manager_lib=info'
      }
    })
    this.child = child
    child.stdout?.pipe(this.log!, { end: false })
    child.stderr?.pipe(this.log!, { end: false })
    const listening = new Promise<void>((done, fail) => {
      const onData = (chunk: unknown) => {
        if (String(chunk).includes('ACP web server listening')) done()
      }
      child.stdout?.on('data', onData)
      child.stderr?.on('data', onData)
      child.once('exit', (code) => fail(new Error(`troupe-server exited during startup (${code})`)))
    })
    await Promise.race([
      Promise.all([listening, waitForHealth(START_LIMIT_MS)]),
      sleep(START_LIMIT_MS).then(() => {
        throw new Error(`troupe-server did not start within ${START_LIMIT_MS / 1000} s`)
      })
    ])
    this.hostId =
      ((await (await fetch(`http://127.0.0.1:${PORT}/health`)).json()) as { hostId?: string })
        .hostId ?? ''
    this.tunnelSet = false
    note(`server up (pid ${child.pid}, host ${this.hostId})`)
  }

  freeze(on: boolean): void {
    if (!this.up) throw new Error('the server is not running')
    this.child?.kill(on ? 'SIGSTOP' : 'SIGCONT')
    note(on ? 'server frozen' : 'server thawed')
  }

  async stop(): Promise<void> {
    const child = this.child
    if (!child || !this.up) return
    child.kill('SIGTERM')
    const exited = await Promise.race([
      new Promise<boolean>((done) => child.once('exit', () => done(true))),
      sleep(3_000).then(() => false)
    ])
    if (!exited && this.up) {
      child.kill('SIGKILL')
      await new Promise<void>((done) => child.once('exit', () => done()))
    }
    this.child = null
    note('server stopped')
  }

  /** The fake agent in the shared agent list, and one finished chat in the first project. */
  private async seed(): Promise<void> {
    const ws = await Ws.open()
    try {
      const key = 'shared/lww/acp/agents'
      const current = await ws.request<{ revision?: number }>('store_read', { key })
      await ws.request('store_write', {
        key,
        value: { _version: 1, data: [storedAgent(SEED.agent), storedAgent(SEED.secondAgent)] },
        baseRevision: current.revision ?? 0
      })
      const project = SEED.projects[0]
      const spawned = await ws.request<{ agentId: string }>(
        'spawn_agent',
        { config: SEED.agent, projectId: project.id },
        60_000
      )
      const created = await ws.request<{ sessionId: string }>('create_session', {
        agentId: spawned.agentId,
        cwd: join(this.workspace, project.dir),
        mcpServers: [],
        ephemeral: false,
        projectId: project.id
      })
      const turnId = randomUUID()
      await ws.request(
        'send_prompt',
        { agentId: spawned.agentId, sessionId: created.sessionId, text: SEED.chatPrompt, turnId },
        60_000,
        turnId
      )
      this.seededChat = { sessionId: created.sessionId, title: SEED.chatPrompt }
      note(`seeded chat ${created.sessionId} in ${project.id}`)
    } finally {
      ws.close()
    }
  }

  /** The name the host gives itself in `authenticate` (`remote/identity.json` `displayName`, `auth/identity.rs`). */
  async hostName(): Promise<string> {
    try {
      const identity = JSON.parse(
        await readFile(join(this.stateDir, 'remote', 'identity.json'), 'utf8')
      ) as {
        displayName?: string
      }
      return identity.displayName ?? ''
    } catch {
      return ''
    }
  }

  /** Asks the way the app asks. Any answer but the skills or the old refusal is an error. */
  async listsSkills(): Promise<boolean> {
    const ws = await Ws.open()
    try {
      const reply = await ws.request<{ status: number }>('http.invoke', {
        method: 'GET',
        path: '/skills'
      })
      if (reply.status !== 200) throw new Error(`GET /skills answered ${reply.status}`)
      return true
    } catch (error) {
      if (String(error).includes('HTTP_INVOKE_ROUTE_REFUSED')) return false
      throw error
    } finally {
      ws.close()
    }
  }

  /**
   * What the server keeps, asked on a connection of its own. The phone shows a change before the
   * server has it, so this waits up to 5 s for `wanted`.
   */
  async subagentSettings(wanted: Partial<SubagentSettings>): Promise<SubagentSettings> {
    const ws = await Ws.open()
    try {
      const until = Date.now() + 5_000
      for (;;) {
        const { enabled, maxRunning, maxDepth } = await ws.request<SubagentSettings>(
          'subagent_settings_get',
          {}
        )
        const asWanted =
          (wanted.enabled ?? enabled) === enabled &&
          (wanted.maxRunning ?? maxRunning) === maxRunning
        if (asWanted || Date.now() > until) return { enabled, maxRunning, maxDepth }
        await sleep(200)
      }
    } finally {
      ws.close()
    }
  }

  /** A fresh single-use code, as a link on the emulator's LAN base. */
  async pairingLink(
    access: 'full-control' | 'view-only' = 'full-control'
  ): Promise<{ link: string; code: string; hostId: string; key: string }> {
    const hostLocalToken = (await readFile(join(this.stateDir, 'host-local.token'), 'utf8')).trim()
    const ws = await Ws.open({ hostLocalToken, deviceId: 'android-e2e-operator' })
    try {
      if (!this.tunnelSet) {
        // pairing.create needs a sharing route; an external tunnel URL is the cheapest one.
        await ws.request('listeners_set_tunnel', {
          enabled: true,
          tunnelMode: { mode: 'external', url: 'https://android-e2e.invalid' }
        })
        this.tunnelSet = true
      }
      const reply = await ws.request<{ url: string }>('pairing.create', { access })
      const fields = new URLSearchParams(new URL(reply.url).hash.slice(1))
      const code = fields.get('pair')
      const hostId = fields.get('host')
      const key = fields.get('key')
      if (!code || !hostId || !key) throw new Error(`pairing.create gave no code: ${reply.url}`)
      this.hostId = hostId
      const link = `${PUBLIC_BASE}/#pair=${code}&host=${hostId}&key=${key}`
      note(`${access} pairing link minted for ${hostId}`)
      return { link, code, hostId, key }
    } finally {
      ws.close()
    }
  }
  private readonly devices = new Map<string, SecondDevice>()

  /** The setting is on only while this device pairs, so the phone's own next pairing is not held. */
  async deviceAsks(name: string): Promise<{ name: string; code: string }> {
    const { code } = await this.pairingLink('view-only')
    await this.askFirst(true)
    try {
      const paired = await SecondDevice.pair(`ws://127.0.0.1:${PORT}/ws`, name, code)
      this.devices.set(name, paired.device)
      note(`${name} waits for approval`)
      const digits = paired.approvalCode
      return { name, code: `${digits.slice(0, 3)} ${digits.slice(3)}` }
    } finally {
      await this.askFirst(false)
    }
  }

  device(name: string): SecondDevice | undefined {
    return this.devices.get(name)
  }

  /** `troupe-server devices approval on|off` (`src-tauri/src/server_devices.rs`), which the running server applies. */
  private async askFirst(on: boolean): Promise<void> {
    const setting = on ? 'on' : 'off'
    await run(SERVER_BIN, ['devices', 'approval', setting, '--state-dir', this.stateDir])
  }

  /**
   * One more chat, made the way `seed` makes the seeded one, in [projectId] (the first project
   * when absent or unknown). `send_prompt` answers only when the turn ends, so a turn still
   * running after 5 s (an unanswered permission, a `[DURATION:n]`) is left running: the socket
   * stays open until it ends and the chat is returned at once.
   */
  async createChat(
    prompt: string,
    projectId?: string,
    subdir?: string
  ): Promise<{ sessionId: string; title: string }> {
    const project = SEED.projects.find((p) => p.id === projectId) ?? SEED.projects[0]
    // A `subdir` of `composer-row-e2e` gets the fake's modes, model and effort options.
    const cwd = subdir
      ? join(this.workspace, project.dir, basename(subdir))
      : join(this.workspace, project.dir)
    if (subdir) await mkdir(cwd, { recursive: true })
    const ws = await Ws.open()
    let turn: Promise<unknown> | null = null
    try {
      const spawned = await ws.request<{ agentId: string }>(
        'spawn_agent',
        { config: SEED.agent, projectId: project.id },
        60_000
      )
      const created = await ws.request<{ sessionId: string }>('create_session', {
        agentId: spawned.agentId,
        cwd,
        mcpServers: [],
        ephemeral: false,
        projectId: project.id
      })
      const turnId = randomUUID()
      turn = ws.request(
        'send_prompt',
        { agentId: spawned.agentId, sessionId: created.sessionId, text: prompt, turnId },
        30 * 60_000,
        turnId
      )
      await Promise.race([turn, sleep(5_000)])
      note(`created chat ${created.sessionId} in ${project.id}`)
      return { sessionId: created.sessionId, title: prompt }
    } finally {
      if (turn) turn.catch(() => undefined).finally(() => ws.close())
      else ws.close()
    }
  }

  /**
   * `list_persisted_sessions` {} answers the host's `SessionIndexEntry[]`
   * (`src-tauri/src/web/ws/sessions.rs` handle_list_persisted_sessions).
   */
  async chats(): Promise<Record<string, unknown>[]> {
    const ws = await Ws.open()
    try {
      const reply = await ws.request<unknown>('list_persisted_sessions', {})
      return Array.isArray(reply) ? (reply as Record<string, unknown>[]) : []
    } finally {
      ws.close()
    }
  }

  /** The fake agent takes programs only, so a chat must start with the first and without the second. */
  async seedConnectors(servers: string | null): Promise<{ ids: string[] }> {
    const key = 'shared/lww/acp/mcp-servers'
    if (servers === 'sign-in')
      this.provider ??= await FakeProvider.start(PROVIDER_PORT, PROVIDER_PAGE_PORT)
    const locked = {
      id: 'e2e-locked',
      type: 'http',
      name: 'Locked',
      url: this.provider?.newServer(),
      headers: [],
      enabled: true
    }
    const lists: Record<string, Record<string, unknown>[]> = {
      '1': [
        {
          id: 'e2e-notes',
          type: 'stdio',
          name: 'Notes',
          command: 'true',
          args: [],
          env: [{ name: 'NOTES_KEY', value: 'e2e-secret' }],
          enabled: true
        },
        {
          id: 'e2e-docs',
          type: 'http',
          name: 'Docs',
          url: 'https://docs.example.invalid/mcp',
          headers: [],
          enabled: true
        },
        {
          id: 'e2e-off',
          type: 'stdio',
          name: 'Switched off',
          command: 'true',
          args: [],
          env: [],
          enabled: false
        }
      ],
      'sign-in': [locked]
    }
    const data = lists[servers ?? ''] ?? []
    const ws = await Ws.open()
    try {
      const current = await ws.request<{ revision?: number }>('store_read', { key })
      await ws.request('store_write', {
        key,
        value: { _version: 1, data },
        baseRevision: current.revision ?? 0
      })
      return { ids: data.map((server) => server.id) }
    } finally {
      ws.close()
    }
  }

  /**
   * `rename_session` {sessionId, title} answers {sessionId, title}; it is idempotent, so it goes
   * without a command id (`src-tauri/src/web/ws/sessions.rs` handle_rename_session,
   * `command_ledger/class.rs`).
   */
  async renameChat(sessionId: string, title: string): Promise<Record<string, unknown>> {
    const ws = await Ws.open()
    try {
      return await ws.request('rename_session', { sessionId, title })
    } finally {
      ws.close()
    }
  }

  async archiveChat(sessionId: string, archived: boolean): Promise<Record<string, unknown>> {
    const key = 'shared/cas/sidebar/layout'
    const ws = await Ws.open()
    try {
      const { value } = await ws.request<{ value?: SidebarRecord | null }>('store_read', { key })
      const data = value?.data ?? {
        version: 1,
        groups: {},
        projects: {},
        folders: {},
        chats: {},
        sections: {},
        focusMode: true
      }
      const { archivedAt: _, ...place } = data.chats[sessionId] ?? {}
      const chats = {
        ...data.chats,
        [sessionId]: archived ? { ...place, archivedAt: Date.now() } : place
      }
      await ws.request('store_write', {
        key,
        value: { ...(value ?? { _version: 1 }), data: { ...data, chats } },
        expected: value ?? null,
        commandId: randomUUID()
      })
      return { sessionId, archived }
    } finally {
      ws.close()
    }
  }

  /** The pins and the archive every device of the host shares. */
  async places(): Promise<Record<string, unknown>> {
    const ws = await Ws.open()
    try {
      const { value } = await ws.request<{ value?: SidebarRecord | null }>('store_read', {
        key: 'shared/cas/sidebar/layout'
      })
      return { layout: value != null, places: value?.data.chats ?? {} }
    } finally {
      ws.close()
    }
  }

  /**
   * Switches [sessionId] from Fake Longrun to Fake Second in place, as the PWA's `switchAgent` does
   * (`src/renderer/stores/acp-store/slices/switch.ts`): spawn the target, create the new session in
   * the same folder and project, record the marker on the old session, then send the handoff
   * prompt to the new one. The wire text is `summary + "\n\n---\n\n" + draft` and `displayContent`
   * is the draft alone, so the host records only the draft as the user's message; an empty draft
   * sends the summary alone (`components/chat/handoff-summary.ts` buildHandoffSummary).
   */
  async switchChat(
    sessionId: string,
    draft: string
  ): Promise<{ sessionId: string; sourceId: string; summaryText: string }> {
    const source = (await this.chats()).find((chat) => chat.sessionId === sessionId)
    if (!source) throw new Error(`no chat ${sessionId} to switch`)
    const projectId =
      typeof source.projectId === 'string' && source.projectId ? source.projectId : undefined
    const ws = await Ws.open()
    let turn: Promise<unknown> | null = null
    try {
      const payload = await ws.request<{
        messages?: { role?: string; blocks?: { type?: string; text?: string }[] }[]
      }>('get_session_payload', { sessionId })
      const summaryText = handoffSummary(payload.messages ?? [], SEED.agent.name)
      const spawned = await ws.request<{ agentId: string }>(
        'spawn_agent',
        { config: SEED.secondAgent, projectId },
        60_000
      )
      const created = await ws.request<{ sessionId: string }>('create_session', {
        agentId: spawned.agentId,
        cwd: String(source.cwd ?? ''),
        mcpServers: [],
        ephemeral: false,
        projectId
      })
      await ws.request('record_agent_switch', {
        sessionId,
        fromConfigId: SEED.agent.configId,
        toConfigId: SEED.secondAgent.configId,
        newSessionId: created.sessionId,
        summaryText
      })
      const turnId = randomUUID()
      const wire = draft ? `${summaryText}\n\n---\n\n${draft}` : summaryText
      turn = ws.request(
        'send_prompt',
        {
          agentId: spawned.agentId,
          sessionId: created.sessionId,
          text: wire,
          turnId,
          ...(draft ? { displayContent: [{ type: 'text', text: draft }] } : {})
        },
        30 * 60_000,
        turnId
      )
      await Promise.race([turn, sleep(30_000)])
      note(`switched chat ${sessionId} to ${created.sessionId} (${SEED.secondAgent.configId})`)
      return { sessionId: created.sessionId, sourceId: sessionId, summaryText }
    } finally {
      if (turn) turn.catch(() => undefined).finally(() => ws.close())
      else ws.close()
    }
  }
}

/** The frame stats `dumpsys gfxinfo` prints for the whole process, before any per-window section. */
export type FrameStats = {
  totalFrames: number | null
  jankyFrames: number | null
  jankyPercent: number | null
  p50Ms: number | null
  p90Ms: number | null
  p95Ms: number | null
  p99Ms: number | null
}

export function parseGfxinfo(dump: string): FrameStats {
  const first = (pattern: RegExp): number | null => {
    const match = pattern.exec(dump)
    return match ? Number(match[1]) : null
  }
  const percentile = (n: number) => first(new RegExp(`^\\s*${n}th percentile: ([\\d.]+)ms`, 'm'))
  return {
    totalFrames: first(/^\s*Total frames rendered: (\d+)/m),
    jankyFrames: first(/^\s*Janky frames: (\d+)/m),
    jankyPercent: first(/^\s*Janky frames: \d+ \(([\d.]+)%\)/m),
    p50Ms: percentile(50),
    p90Ms: percentile(90),
    p95Ms: percentile(95),
    p99Ms: percentile(99)
  }
}

/** `adb shell dumpsys gfxinfo <APP_ID> [args]` on the runner's one device. */
async function gfxinfo(...args: string[]): Promise<string> {
  const { stdout } = await run('adb', ['shell', 'dumpsys', 'gfxinfo', APP_ID, ...args], {
    timeout: 30_000,
    maxBuffer: 16 * 1024 * 1024
  })
  return stdout
}

async function gfxReset(): Promise<{ reset: boolean; error?: string }> {
  try {
    await gfxinfo('reset')
    note(`gfxinfo reset for ${APP_ID}`)
    return { reset: true }
  } catch (error) {
    note(`gfxinfo reset failed: ${error}`)
    return { reset: false, error: String(error) }
  }
}

async function gfxDump(flow: string, name: string): Promise<Record<string, unknown>> {
  const at = Date.now()
  let line: Record<string, unknown>
  try {
    const dump = await gfxinfo()
    const dir = join(OUT, flow)
    await mkdir(dir, { recursive: true })
    await writeFile(join(dir, `gfxinfo-${name}.txt`), dump)
    line = { flow, name, app: APP_ID, at, ...parseGfxinfo(dump) }
  } catch (error) {
    line = { flow, name, app: APP_ID, at, error: String(error) }
  }
  await appendFile(join(OUT, 'perf.jsonl'), `${JSON.stringify(line)}\n`)
  note(`gfxinfo ${flow}/${name}: ${JSON.stringify(line)}`)
  return line
}

/** The navigation bar the emulator booted with, once a flow has changed it. */
let bootNav: string | null = null

/** Animations are read at launch (`animationsRemoved`), so a flow sets them before it opens the app. */
async function setDevice(
  animations: string | null,
  nav: string | null,
  touches: string | null
): Promise<void> {
  const commands: string[] = []
  if (touches !== null) commands.push(`settings put system show_touches ${Number(touches)}`)
  if (animations !== null) {
    const scales = [
      'animator_duration_scale',
      'transition_animation_scale',
      'window_animation_scale'
    ]
    commands.push(...scales.map((scale) => `settings put global ${scale} ${Number(animations)}`))
  }
  if (nav !== null) {
    if (bootNav === null) {
      const { stdout } = await run('adb', ['shell', 'cmd', 'overlay', 'list'])
      bootNav =
        /\[x\] com\.android\.internal\.systemui\.navbar\.(\w+)/.exec(stdout)?.[1] ?? 'threebutton'
    }
    const overlay = { gestures: 'gestural', buttons: 'threebutton' }[nav] ?? bootNav
    commands.push(
      `settings put global enable_back_animation ${nav === 'default' ? 0 : 1}`,
      `cmd overlay enable-exclusive --category com.android.internal.systemui.navbar.${overlay}`,
      'sleep 3'
    )
  }
  await run('adb', ['shell', commands.join('; ')], { timeout: 30_000 })
}

/** Android hides content on the lock screen only when a PIN guards it. */
const PIN = '1234'

/** The emulator boots without a lock screen; `lock` turns it on and `unlock` off again. */
const PHONE: Record<string, string> = {
  lock: 'locksettings set-disabled false; input keyevent SLEEP',
  'lock-hidden': `settings put secure lock_screen_allow_private_notifications 0; locksettings set-disabled false; locksettings set-pin ${PIN}; input keyevent SLEEP`,
  wake: 'input keyevent WAKEUP',
  unlock: `settings put secure lock_screen_allow_private_notifications 1; locksettings clear --old ${PIN}; input keyevent WAKEUP; wm dismiss-keyguard; locksettings set-disabled true`,
  shade: 'cmd statusbar expand-notifications',
  'shade-close': 'cmd statusbar collapse',
  dark: 'cmd uimode night yes',
  light: 'cmd uimode night no',
  clock24: 'settings put system time_12_24 24'
}

/** The process as root, because `am kill` spares an app that was on screen a moment ago. */
async function killApp(): Promise<void> {
  const pid = () =>
    run('adb', ['shell', 'pidof', APP_ID]).then(
      ({ stdout }) => stdout.trim(),
      () => ''
    )
  const before = await pid()
  if (before) await run('adb', ['shell', 'su', '0', 'kill', '-9', before])
  await sleep(1_000)
  const after = await pid()
  note(`killed ${APP_ID}: pid ${before || 'none'}, then ${after || 'none'}`)
  if (after) throw new Error(`${APP_ID} still runs as ${after}`)
}

async function screenSize(): Promise<[width: number, height: number]> {
  const { stdout } = await run('adb', ['shell', 'wm', 'size'])
  const [, width, height] = /(\d+)x(\d+)/.exec(stdout)!.map(Number)
  return [width!, height!]
}

async function backSwipe(
  edge: 'left' | 'right',
  to: number,
  cancel: boolean,
  shot: string
): Promise<void> {
  const [width, height] = await screenSize()
  const x = (percent: number) =>
    Math.round((width - 1) * (edge === 'left' ? percent : 100 - percent) * 0.01)
  const y = Math.round(height * 0.45)
  const path = Array.from({ length: 6 }, (_, step) => (to * (step + 1)) / 6)
  const motion = (action: string, percent: number) =>
    `input motionevent ${action} ${x(percent)} ${y}`
  const out = `/data/local/tmp/swipe.png`
  const held = [
    motion('DOWN', 0),
    ...path.map((percent) => motion('MOVE', percent)),
    'sleep 0.5',
    `screencap -p ${out}`
  ]
  const back = cancel
    ? [...path.slice(0, -1).reverse(), 0.5].map((percent) => motion('MOVE', percent))
    : []
  await run('adb', ['shell', [...held, ...back, motion('UP', cancel ? 0.5 : to)].join('; ')], {
    timeout: 60_000
  })
  await mkdir(join(OUT, dirname(shot)), { recursive: true })
  await run('adb', ['pull', out, join(OUT, `${shot}.png`)])
}

/** A flow or capture name that is safe as one path segment. */
const SAFE_NAME = /^[A-Za-z0-9_-]+$/

async function waitForHealth(timeoutMs: number): Promise<void> {
  const deadline = Date.now() + timeoutMs
  for (;;) {
    try {
      if ((await fetch(`http://127.0.0.1:${PORT}/health`)).ok) return
    } catch {
      // not up yet
    }
    if (Date.now() > deadline) throw new Error('troupe-server never became healthy')
    await sleep(250)
  }
}

function note(message: string): void {
  console.log(`[fixture ${new Date().toISOString()}] ${message}`)
}

async function main(): Promise<void> {
  if (!existsSync(SERVER_BIN)) throw new Error(`troupe-server binary missing at ${SERVER_BIN}`)
  const fixture = new Fixture()
  await fixture.setup()
  const tour = new Tour(fixture, note)
  let restarting: Promise<void> | null = null

  const json = (body: unknown, status = 200) =>
    new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } })

  Bun.serve({
    hostname: '127.0.0.1',
    port: CONTROL_PORT,
    idleTimeout: 120,
    async fetch(request) {
      const url = new URL(request.url)
      try {
        switch (`${request.method} ${url.pathname}`) {
          case 'GET /state':
            return json({
              serverUp: fixture.up,
              port: PORT,
              hostId: fixture.hostId,
              hostName: await fixture.hostName(),
              projects: SEED.projects,
              workspace: fixture.workspace,
              seededChat: fixture.seededChat,
              githubMode: fixture.gh?.mode
            })
          case 'POST /pair':
            return json(
              await fixture.pairingLink(
                url.searchParams.get('access') === 'view-only' ? 'view-only' : 'full-control'
              )
            )
          case 'POST /devices/ask': {
            const name = url.searchParams.get('name') ?? ''
            if (!name) return json({ error: 'name is required' }, 400)
            return json(await fixture.deviceAsks(name))
          }
          case 'POST /devices/standing': {
            const device = fixture.device(url.searchParams.get('name') ?? '')
            if (!device) return json({ error: 'no such device' }, 404)
            return json(await device.standing())
          }
          case 'POST /chats/create': {
            const prompt = url.searchParams.get('prompt') ?? ''
            if (!prompt) return json({ error: 'prompt is required' }, 400)
            return json(
              await fixture.createChat(
                prompt,
                url.searchParams.get('project') ?? undefined,
                url.searchParams.get('subdir') ?? undefined
              )
            )
          }
          case 'GET /chats':
            return json({ chats: await fixture.chats() })
          case 'GET /chats/places':
            return json(await fixture.places())
          case 'POST /chats/rename': {
            const sessionId = url.searchParams.get('sessionId') ?? ''
            const title = url.searchParams.get('title') ?? ''
            if (!sessionId || !title)
              return json({ error: 'sessionId and title are required' }, 400)
            return json(await fixture.renameChat(sessionId, title))
          }
          case 'POST /chats/archive': {
            const sessionId = url.searchParams.get('sessionId') ?? ''
            if (!sessionId) return json({ error: 'sessionId is required' }, 400)
            return json(
              await fixture.archiveChat(sessionId, url.searchParams.get('archived') !== '0')
            )
          }
          case 'POST /chats/switch': {
            const sessionId = url.searchParams.get('sessionId') ?? ''
            if (!sessionId) return json({ error: 'sessionId is required' }, 400)
            return json(await fixture.switchChat(sessionId, url.searchParams.get('draft') ?? ''))
          }
          case 'POST /connectors/seed':
            return json(await fixture.seedConnectors(url.searchParams.get('servers')))
          case 'POST /skills':
            return json({ listed: await fixture.listsSkills() })
          case 'POST /subagents':
            return json(
              await fixture.subagentSettings({
                enabled: url.searchParams.has('enabled')
                  ? url.searchParams.get('enabled') === '1'
                  : undefined,
                maxRunning: Number(url.searchParams.get('maxRunning')) || undefined
              })
            )
          case 'POST /server/stop':
            await fixture.stop()
            return json({ serverUp: fixture.up })
          case 'POST /server/start':
            await fixture.start()
            return json({ serverUp: fixture.up })
          case 'POST /server/freeze':
          case 'POST /server/thaw':
            fixture.freeze(url.pathname === '/server/freeze')
            return json({ serverUp: fixture.up })
          case 'POST /server/restart': {
            const downMs = Number(url.searchParams.get('downMs') ?? 10_000)
            await fixture.stop()
            restarting = sleep(downMs).then(() => fixture.start())
            restarting.catch((error) => note(`restart failed: ${error}`))
            return json({ serverUp: fixture.up, downMs })
          }
          case 'POST /wait': {
            const ms = Math.min(Number(url.searchParams.get('ms') ?? 5_000), 8_000)
            await sleep(ms)
            return json({ waited: ms })
          }
          case 'POST /gfx': {
            const action = url.searchParams.get('action')
            if (action === 'reset') return json(await gfxReset())
            if (action !== 'dump') return json({ error: 'action must be reset or dump' }, 400)
            const flow = url.searchParams.get('flow') ?? ''
            const name = url.searchParams.get('name') ?? ''
            if (!SAFE_NAME.test(flow) || !SAFE_NAME.test(name)) {
              return json({ error: 'flow and name must match [A-Za-z0-9_-]+' }, 400)
            }
            return json(await gfxDump(flow, name))
          }
          case 'POST /device': {
            const animations = url.searchParams.get('animations')
            const nav = url.searchParams.get('nav')
            if (animations !== null && !/^\d{1,2}(\.\d)?$/.test(animations))
              return json({ error: 'animations is a scale, 0 to 99' }, 400)
            if (nav !== null && !['gestures', 'buttons', 'default'].includes(nav)) {
              return json({ error: 'nav is gestures, buttons or default' }, 400)
            }
            const touches = url.searchParams.get('touches')
            if (touches !== null && !/^[01]$/.test(touches))
              return json({ error: 'touches is 0 or 1' }, 400)
            await setDevice(animations, nav, touches)
            note(`device animations=${animations} nav=${nav} touches=${touches}`)
            return json({ animations, nav, touches })
          }
          case 'POST /swipe': {
            const edge = url.searchParams.get('edge') === 'right' ? 'right' : 'left'
            const to = Math.min(Math.max(Number(url.searchParams.get('to') ?? 50), 5), 95)
            const shot = url.searchParams.get('shot') ?? ''
            if (
              shot.split('/').length !== 2 ||
              !shot.split('/').every((part) => SAFE_NAME.test(part))
            ) {
              return json({ error: 'shot must be <flow>/<name>' }, 400)
            }
            await backSwipe(edge, to, url.searchParams.get('end') === 'cancel', shot)
            return json({ edge, to, shot })
          }
          case 'POST /tap-back': {
            const [width, height] = await screenSize()
            const at = (name: string, size: number) =>
              Math.round((size * Number(url.searchParams.get(name) ?? 50)) / 100)
            const [x, y] = [at('x', width), at('y', height)]
            await run('adb', ['shell', `input tap ${x} ${y}; sleep 0.4; input keyevent BACK`])
            return json({ x, y })
          }
          case 'POST /touch': {
            const [width, height] = await screenSize()
            const at = (name: string, size: number) =>
              Math.round((size * Number(url.searchParams.get(name) ?? 50)) / 100)
            const [x, y] = [at('x', width), at('y', height)]
            const mouse = (down: 0 | 1) =>
              run('adb', ['emu', 'event', 'mouse', `${x}`, `${y}`, '0', `${down}`])
            const { stdout } = await mouse(1)
            await sleep(60)
            await mouse(0)
            note(`touch ${x},${y}: ${stdout.trim()}`)
            return json({ x, y })
          }
          case 'POST /phone': {
            const what = url.searchParams.get('do') ?? ''
            if (what === 'kill') await killApp()
            else if (PHONE[what]) await run('adb', ['shell', PHONE[what]])
            else return json({ error: `unknown do=${what}` }, 400)
            return json({ did: what })
          }
          case 'POST /agent/start': {
            const plan = {
              delayMs: Math.min(Number(url.searchParams.get('delayMs') ?? 0) || 0, 30_000),
              fail: url.searchParams.get('fail') === '1',
              steer: url.searchParams.get('steer') === '1',
              models: url.searchParams.get('models') ?? undefined
            }
            await writeFile(START_PLAN, JSON.stringify(plan))
            note(`agent start ${JSON.stringify(plan)}`)
            return json(plan)
          }
          case 'POST /repo/write': {
            const path = url.searchParams.get('path') ?? ''
            if (!/^[\w-]+(\/[\w-]+)*\.\w+$/.test(path))
              return json({ error: 'path is a file' }, 400)
            const dir = join(fixture.workspace, SEED.projects[0].dir)
            await appendFile(join(dir, path), '\nOne more line.\n')
            return json(await repoState(dir))
          }
          case 'POST /repo/picture': {
            const path = url.searchParams.get('path') ?? ''
            if (!/^[\w-]+(\/[\w-]+)*\.(jpg|mp4|bmp)$/.test(path))
              return json({ error: 'path is a .jpg, .mp4 or .bmp file' }, 400)
            const dir = join(fixture.workspace, SEED.projects[0].dir)
            await appendFile(join(dir, '.git/info/exclude'), `/${path}\n`)
            await mkdir(dirname(join(dir, path)), { recursive: true })
            if (path.endsWith('.bmp')) {
              await writeFile(join(dir, path), stripes(800, 600))
              return json({ path })
            }
            const media = path.endsWith('.mp4') ? 'c2-run.mp4' : 'c1-photo.jpg'
            await copyFile(
              join(dirname(fileURLToPath(import.meta.url)), 'media', media),
              join(dir, path)
            )
            return json({ path })
          }
          case 'POST /repo/check': {
            const state = await repoState(join(fixture.workspace, SEED.projects[0].dir))
            const wrong = (['title', 'committed', 'left'] as const).filter(
              (key) => url.searchParams.has(key) && url.searchParams.get(key) !== state[key]
            )
            return json({ ...state, wrong }, wrong.length === 0 ? 200 : 409)
          }
          case 'POST /github/mode': {
            const mode = url.searchParams.get('mode') ?? ''
            if (mode !== 'connected' && mode !== 'signed_out' && mode !== 'cli_missing') {
              return json({ error: 'mode is connected, signed_out or cli_missing' }, 400)
            }
            const gh = fixture.gh!
            const leaving = gh.mode === 'connected' && mode !== 'connected'
            await gh.setMode(mode)
            const restarted = leaving ? await fixture.restart() : false
            note(`github mode ${mode}${restarted ? ' (server restarted)' : ''}`)
            return json({ mode, restarted })
          }
          case 'POST /github/reset': {
            await fixture.gh!.reset()
            const restarted = await fixture.restart()
            note(`github reset${restarted ? ' (server restarted)' : ''}`)
            return json({ mode: fixture.gh!.mode, restarted })
          }
          case 'POST /tour/seed': {
            const stage = url.searchParams.get('stage') ?? 'full'
            if (!STAGES.includes(stage)) return json({ error: `unknown stage ${stage}` }, 400)
            tour.seed(stage as Stage)
            return json(tour.state())
          }
          case 'POST /tour/chat':
            tour.chat(url.searchParams.get('id') ?? '')
            return json(tour.state())
          case 'POST /tour/connectors':
            return json(await tour.connectors(url.searchParams.get('without')))
          case 'POST /tour/state':
            return json(tour.state())
          case 'POST /mark': {
            const mark = {
              flow: url.searchParams.get('flow'),
              name: url.searchParams.get('name'),
              at: Date.now()
            }
            await appendFile(join(OUT, 'marks.jsonl'), `${JSON.stringify(mark)}\n`)
            return json(mark)
          }
          default:
            return json({ error: 'not found' }, 404)
        }
      } catch (error) {
        note(`${request.method} ${url.pathname} failed: ${error}`)
        return json({ error: String(error) }, 500)
      }
    }
  })
  await writeFile(
    join(OUT, 'fixture-ready'),
    JSON.stringify({ port: PORT, controlPort: CONTROL_PORT, hostId: fixture.hostId })
  )
  note(`control API on http://127.0.0.1:${CONTROL_PORT}`)

  const shutdown = async () => {
    await fixture.stop()
    process.exit(0)
  }
  process.on('SIGTERM', shutdown)
  process.on('SIGINT', shutdown)
}

if (import.meta.main) {
  main().catch((error) => {
    console.error(error)
    process.exit(1)
  })
}
