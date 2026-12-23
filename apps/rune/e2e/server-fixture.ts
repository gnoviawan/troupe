/**
 * The isolated troupe-server the Rune Crew live E2E drives.
 *
 *   bun apps/rune/e2e/server-fixture.ts
 *
 * It starts troupe-server on loopback with a throwaway state dir, admits new
 * devices without approval, registers tests/e2e/fake-longrun-agent.ts as a
 * launchable agent, writes `fixture-ready`, then stays up until the runner
 * kills it. Nothing here touches the developer's real Troupe state or GitHub
 * login.
 *
 * Env: TROUPE_SERVER_BIN (required), E2E_PORT (8288), E2E_OUT (required),
 * E2E_FIRST_RUN=1 leaves onboarding undone and seeds no project and no
 * sub-agent profile, so the app opens on its first run.
 */

import { type ChildProcess, spawn } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { createWriteStream, existsSync, type WriteStream } from 'node:fs'
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { WS_PROTOCOL_VERSION } from '../../../src/shared/types/generated/protocol'
import { seededServerArgs } from '../../../tests/e2e/seeded-server-args'

const REPO_ROOT = resolve(fileURLToPath(new URL('.', import.meta.url)), '../../..')
const SERVER_BIN = resolve(REPO_ROOT, required('TROUPE_SERVER_BIN'))
const PORT = Number(process.env.E2E_PORT ?? 8288)
const OUT = resolve(required('E2E_OUT'))
const TOKEN = 'rune-crew-e2e-token'
const FIRST_RUN = process.env.E2E_FIRST_RUN === '1'
const FAKE_AGENT = join(REPO_ROOT, 'tests/e2e/fake-longrun-agent.ts')

export const SEED = {
  agent: {
    configId: 'fake-longrun',
    name: 'Fake Longrun',
    command: 'bun',
    args: [FAKE_AGENT],
    env: {
      // A turn streams two short chunks and finishes, so the transcript has a
      // stable completion line the driver can assert on, and the debug build
      // repaints only a few times while the reply streams.
      DURATION_SEC: '2',
      RATE: '1',
      CHUNK_CHARS: '40'
    } as Record<string, string>,
    allowTerminal: false
  },
  // Code opens a chat as a tab only in a project.
  project: { id: 'e2e-shop', name: 'shop-site', color: 'blue' },
  /** A sub-agent profile with a mode that a hire must not copy. */
  profile: {
    id: 'reviewer',
    agentId: 'fake-longrun',
    enabled: true,
    mode: 'auto',
    approvals: 'allowAll',
    description: 'Review changes for bugs before they merge.'
  }
} as const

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

  static async open(): Promise<Ws> {
    const socket = new WebSocket(`ws://127.0.0.1:${PORT}/ws`)
    await new Promise<void>((done, fail) => {
      socket.addEventListener('open', () => done(), { once: true })
      socket.addEventListener('error', () => fail(new Error('ws open failed')), { once: true })
    })
    const ws = new Ws(socket)
    await ws.request('authenticate', {
      token: TOKEN,
      protocolVersion: WS_PROTOCOL_VERSION,
      deviceId: 'rune-crew-e2e-fixture',
      clientInstanceId: `fixture-${randomUUID()}`
    })
    return ws
  }

  request<T = Record<string, unknown>>(
    type: string,
    payload: unknown,
    timeoutMs = 30_000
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
      this.socket.send(JSON.stringify({ id, type, payload }))
    })
  }

  close(): void {
    this.socket.close()
  }
}

async function waitForHealth(timeoutMs = 60_000): Promise<void> {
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

class Fixture {
  private child: ChildProcess | null = null
  private log: WriteStream | null = null
  stateDir = ''

  async setup(): Promise<void> {
    await mkdir(OUT, { recursive: true })
    this.log = createWriteStream(join(OUT, 'server.log'), { flags: 'a' })
    this.stateDir = await mkdtemp(join(tmpdir(), 'rune-crew-e2e-state-'))
    // A host registry that admits the desktop app's signed device without a
    // human approval, as the Android live fixture seeds it.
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
    // First run shows only on a host with no projects.
    if (!FIRST_RUN) await this.seedProject()
    // The app catalog is the sample built into the server. With sync on, a fresh
    // host crawls the public registry (100k+ rows), and the debug build then needs
    // about as long as the drive waits to read them back for the first search.
    const catalog = join(this.stateDir, 'mcp-catalog')
    await mkdir(catalog)
    await writeFile(
      join(catalog, 'config.json'),
      JSON.stringify({ schemaVersion: 1, syncEnabled: false })
    )
    await this.start()
    await this.seedAgent()
    if (!FIRST_RUN) await this.seedProfile()
    await this.seedAppSettings()
  }

  private async seedProject(): Promise<void> {
    const path = join(this.stateDir, 'shop-site')
    await mkdir(path)
    await writeFile(
      join(this.stateDir, 'projects.json'),
      JSON.stringify({
        schemaVersion: 4,
        projects: [{ ...SEED.project, path, isArchived: false }]
      })
    )
  }

  private async start(): Promise<void> {
    const ghConfig = await mkdtemp(join(tmpdir(), 'rune-crew-e2e-gh-'))
    const child = spawn(SERVER_BIN, seededServerArgs({ port: PORT, stateDir: this.stateDir }), {
      stdio: ['ignore', 'pipe', 'pipe'],
      env: {
        ...process.env,
        TERMUL_WEB_AUTH_TOKEN: TOKEN,
        TROUPE_REMOTE_POLICY: 'allow',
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
      Promise.all([listening, waitForHealth()]),
      sleep(60_000).then(() => {
        throw new Error('troupe-server did not start within 60 s')
      })
    ])
    console.log(`[fixture] server up on 127.0.0.1:${PORT} (pid ${child.pid})`)
  }

  /** The fake agent in the shared agent list, so Hire and the host resolver see it. */
  private async seedAgent(): Promise<void> {
    const ws = await Ws.open()
    try {
      const key = 'shared/lww/acp/agents'
      const current = await ws.request<{ revision?: number }>('store_read', { key })
      await ws.request('store_write', {
        key,
        value: {
          _version: 1,
          data: [{ id: SEED.agent.configId, templateId: SEED.agent.configId, ...SEED.agent }]
        },
        baseRevision: current.revision ?? 0
      })
      console.log(`[fixture] registered ${SEED.agent.configId}`)
    } finally {
      ws.close()
    }
  }

  private async seedProfile(): Promise<void> {
    const ws = await Ws.open()
    try {
      await ws.request('subagent_settings_set', { upsertProfiles: [{ profile: SEED.profile }] })
      console.log(`[fixture] added the sub-agent profile ${SEED.profile.id}`)
    } finally {
      ws.close()
    }
  }

  /**
   * App settings for a quiet drive. Onboarding is done, so the app opens
   * straight into the workspace: the first-run gate shows whenever a fresh host
   * has no projects and no `onboardingCompletedAt`, which is what
   * E2E_FIRST_RUN=1 asks for. Automatic update checks are
   * off, because a newer published build raises an update toast over the
   * bottom-right of the window, and a positional click on a control under it
   * (the hire form's "Retry as ana-2") lands on the toast instead.
   */
  private async seedAppSettings(): Promise<void> {
    const ws = await Ws.open()
    try {
      const key = 'shared/lww/settings/app'
      const current = await ws.request<{ revision?: number }>('store_read', { key })
      await ws.request('store_write', {
        key,
        value: {
          _version: 1,
          data: {
            ...(FIRST_RUN ? {} : { onboardingCompletedAt: '2026-01-01T00:00:00Z' }),
            autoUpdateEnabled: false
          }
        },
        baseRevision: current.revision ?? 0
      })
      console.log(
        `[fixture] onboarding ${FIRST_RUN ? 'left undone' : 'marked complete'}; automatic update checks off`
      )
    } finally {
      ws.close()
    }
  }

  async stop(): Promise<void> {
    const child = this.child
    if (!child || child.exitCode !== null || child.signalCode !== null) return
    child.kill('SIGTERM')
    const exited = await Promise.race([
      new Promise<boolean>((done) => child.once('exit', () => done(true))),
      sleep(3_000).then(() => false)
    ])
    if (!exited) child.kill('SIGKILL')
  }
}

async function main(): Promise<void> {
  if (!existsSync(SERVER_BIN)) throw new Error(`troupe-server binary missing at ${SERVER_BIN}`)
  const fixture = new Fixture()
  await fixture.setup()
  await writeFile(
    join(OUT, 'fixture-ready'),
    JSON.stringify({ port: PORT, stateDir: fixture.stateDir })
  )
  console.log(`[fixture] ready on http://127.0.0.1:${PORT}`)

  const shutdown = async () => {
    await fixture.stop()
    process.exit(0)
  }
  process.on('SIGTERM', shutdown)
  process.on('SIGINT', shutdown)
  // Keep the fixture process alive; the runner owns its lifetime.
  await new Promise<void>(() => {})
}

if (import.meta.main) {
  main().catch((error) => {
    console.error(error)
    process.exit(1)
  })
}
