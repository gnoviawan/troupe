/**
 * Seed a running `troupe-server` for Bombadil exploration using the parity
 * world definitions (`tools/parity/world.ts`) from this checkout.
 *
 * CLI usage:
 *   bun tools/bombadil/seed.ts --port 8196 [--zoom 1.1] [--profile desktop|compact|phone]
 */

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { scopedKey } from '../../src/shared/types/persistence.types'
import { SCRIPT_PROMPTS } from '../parity/agent/script'
import { AGENT, PROJECTS, type ProjectKey, TOKEN } from '../parity/world'
import { commandId, connectWs, type WsClient } from '../parity/ws'
import { validatePort } from './ports'

export const DEFAULT_DEVICE_ID = 'bombadil-device'

export type ViewportProfile = 'desktop' | 'compact' | 'phone'

export const VIEWPORT_PROFILES: Record<ViewportProfile, { width: number; height: number }> = {
  desktop: { width: 1280, height: 800 },
  compact: { width: 1024, height: 768 },
  phone: { width: 390, height: 844 }
}

export function parseViewportProfile(raw: string | undefined): ViewportProfile {
  if (!raw || raw === 'desktop') return 'desktop'
  if (raw === 'compact' || raw === 'phone') return raw
  throw new Error(`unknown --profile "${raw}" (expected desktop, compact, or phone)`)
}

export interface SeedOptions {
  port: number
  token?: string
  root: string
  home?: string
  deviceId?: string
  zoom?: number
  profile?: ViewportProfile
  /** Exit code of the server run.ts spawned, or null while it runs; seeding fails once it is non-null. */
  serverExitCode?: () => number | null
}

export interface SeedResult {
  projectDirs: Record<ProjectKey, string>
  chat: { agentId: string; sessionId: string }
  zoom: number
  profile: ViewportProfile
}

const HEALTH_TIMEOUT_MS = 30_000
const TURN_TIMEOUT_MS = 120_000
const GIT_ID = ['-c', 'user.name=Bombadil', '-c', 'user.email=bombadil@example.invalid']

const APP_TS = `export function greet(name: string): string {
  return \`Hello, \${name}!\`
}

export const VERSION = '1.0.0'
`

const GUIDE_MD = `# Alpha guide

Alpha is the seeded exploration project.

## Setup

- Install the tools
- Run the tests
`

const MATRIX_SKILL = `---
name: matrix-review
description: Review the router changes in the alpha project.
---

Review the router changes.
`

function writeFile(dir: string, relPath: string, text: string): void {
  const full = path.join(dir, relPath)
  mkdirSync(path.dirname(full), { recursive: true })
  writeFileSync(full, text)
}

function git(cwd: string, ...args: string[]): string {
  const proc = Bun.spawnSync(['git', ...GIT_ID, ...args], {
    cwd,
    stdout: 'pipe',
    stderr: 'pipe'
  })
  if (proc.exitCode !== 0) {
    throw new Error(`git ${args.join(' ')} failed: ${proc.stderr.toString().trim()}`)
  }
  return proc.stdout.toString().trim()
}

function seedAlphaRepo(dir: string): void {
  writeFile(dir, 'README.md', '# alpha\n\nSeeded exploration project.\n')
  writeFile(dir, 'src/renderer/App.tsx', 'export const route = "/"\n')
  writeFile(dir, 'src/app.ts', APP_TS)
  writeFile(dir, 'docs/guide.md', GUIDE_MD)
  git(dir, 'init', '-q', '-b', 'main')
  git(dir, 'add', '.')
  git(dir, 'commit', '-q', '-m', 'initial commit')
  writeFile(dir, 'src/utils.ts', 'export const add = (a: number, b: number) => a + b\n')
  git(dir, 'add', '.')
  git(dir, 'commit', '-q', '-m', 'add utils')
  git(dir, 'branch', 'feature/login')
  writeFile(dir, 'README.md', '# alpha\n\nSeeded exploration project.\n\nSee docs/guide.md.\n')
  git(dir, 'commit', '-q', '-am', 'link the guide')
  writeFile(dir, 'src/app.ts', APP_TS.replace("'1.0.0'", "'1.1.0'"))
  git(dir, 'add', 'src/app.ts')
  writeFile(
    dir,
    'README.md',
    '# alpha\n\nSeeded exploration project.\n\nSee docs/guide.md.\n\nAn unstaged line.\n'
  )
  writeFile(dir, 'notes.txt', 'untracked notes\n')
}

/**
 * Poll `/health` until it answers. When the caller owns the server process,
 * fail as soon as it exits, even if some other server on the port answers.
 */
export async function waitForHealth(
  baseUrl: string,
  opts: {
    serverExitCode?: () => number | null
    timeoutMs?: number
    probe?: (url: string) => Promise<boolean>
  } = {}
): Promise<void> {
  const probe =
    opts.probe ??
    (async (url: string) => {
      try {
        return (await fetch(url)).ok
      } catch {
        return false
      }
    })
  const exited = () => {
    const code = opts.serverExitCode?.() ?? null
    if (code !== null) {
      throw new Error(`troupe-server exited (code ${code}) before /health answered`)
    }
  }
  const deadline = Date.now() + (opts.timeoutMs ?? HEALTH_TIMEOUT_MS)
  while (Date.now() < deadline) {
    exited()
    if (await probe(`${baseUrl}/health`)) {
      exited()
      return
    }
    await Bun.sleep(200)
  }
  throw new Error(`troupe-server on port ${new URL(baseUrl).port} never became healthy`)
}

async function apiFetch(
  baseUrl: string,
  token: string,
  route: string,
  init: RequestInit = {}
): Promise<Response> {
  const res = await fetch(`${baseUrl}${route}`, {
    ...init,
    headers: {
      Authorization: `Bearer ${token}`,
      'content-type': 'application/json',
      ...(init.headers ?? {})
    }
  })
  if (!res.ok) {
    throw new Error(`${init.method ?? 'GET'} ${route}: HTTP ${res.status}`)
  }
  return res
}

interface StoreRead {
  revision?: number
  value?: { _version?: number; data?: Record<string, unknown> } | null
}

async function storeWrite(ws: WsClient, key: string, data: unknown): Promise<void> {
  const current = await ws.request<StoreRead>('store_read', { key })
  await ws.request('store_write', {
    key,
    value: { _version: 1, data },
    baseRevision: current.revision ?? 0
  })
}

export async function seedServer(opts: SeedOptions): Promise<SeedResult> {
  validatePort(opts.port)
  const port = opts.port
  const token = opts.token ?? TOKEN
  const deviceId = opts.deviceId ?? DEFAULT_DEVICE_ID
  const zoom = opts.zoom ?? 1.0
  const profile = opts.profile ?? 'desktop'
  if (!Number.isFinite(zoom) || zoom < 0.5 || zoom > 2.5) {
    throw new Error(`invalid zoom level ${zoom} (expected 0.5..2.5)`)
  }
  const baseUrl = `http://127.0.0.1:${port}`
  await waitForHealth(baseUrl, { serverExitCode: opts.serverExitCode })

  const projectsRoot = path.join(opts.root, 'projects')
  rmSync(projectsRoot, { recursive: true, force: true })
  const projectDirs = Object.fromEntries(
    (Object.keys(PROJECTS) as ProjectKey[]).map((key) => [
      key,
      path.join(projectsRoot, PROJECTS[key].name)
    ])
  ) as Record<ProjectKey, string>

  const existingRes = await apiFetch(baseUrl, token, '/projects')
  const existingBody = (await existingRes.json()) as unknown
  const existingRows = (
    Array.isArray(existingBody)
      ? existingBody
      : ((existingBody as { projects?: unknown[] }).projects ?? [])
  ) as { id: string }[]
  const existingIds = new Set(existingRows.map((row) => row.id))

  for (const key of Object.keys(PROJECTS) as ProjectKey[]) {
    const project = PROJECTS[key]
    mkdirSync(projectDirs[key], { recursive: true })
    if (!existingIds.has(project.id)) {
      await apiFetch(baseUrl, token, '/projects', {
        method: 'POST',
        body: JSON.stringify({ ...project, path: projectDirs[key] })
      })
    }
  }

  seedAlphaRepo(projectDirs.alpha)
  writeFile(projectDirs.beta, 'index.js', "console.log('beta')\n")
  writeFile(projectDirs.gamma, 'todo.md', '# gamma\n')
  writeFile(projectDirs.delta, 'todo.md', '# delta\n')

  if (opts.home) {
    writeFile(opts.home, '.claude/skills/matrix-review/SKILL.md', MATRIX_SKILL)
  }

  const ws = await connectWs({
    baseUrl,
    token,
    deviceId,
    clientInstanceId: 'bombadil-seed'
  })

  try {
    await ws.request('set_default_project', { projectId: PROJECTS.alpha.id })
    await storeWrite(ws, scopedKey('acp/agents', deviceId), [{ id: AGENT.configId, ...AGENT }])
    await storeWrite(ws, scopedKey('agents/last-selected', deviceId), {
      mode: 'acp',
      agentId: AGENT.configId
    })

    const settingsKey = scopedKey('settings/app', deviceId)
    const currentSettings = await ws.request<StoreRead>('store_read', { key: settingsKey })
    await storeWrite(ws, settingsKey, {
      ...(currentSettings.value?.data ?? {}),
      colorTheme: 'termul',
      appearanceMode: 'dark',
      uiZoomLevel: zoom
    })
    await storeWrite(ws, scopedKey('settings/keyboard-shortcuts', deviceId), {})
    await storeWrite(ws, scopedKey('settings/toc', deviceId), {
      isVisible: true,
      maxHeadingLevel: 3,
      width: 240
    })

    const { agentId } = await ws.request<{ agentId: string }>(
      'spawn_agent',
      { config: AGENT, projectId: PROJECTS.alpha.id },
      { commandId: commandId('spawn') }
    )
    const { sessionId } = await ws.request<{ sessionId: string }>(
      'create_session',
      { agentId, cwd: projectDirs.alpha, projectId: PROJECTS.alpha.id },
      { commandId: commandId('session') }
    )
    const firstPrompt = SCRIPT_PROMPTS[0]!
    const turnId = commandId('turn')
    await ws.request(
      'send_prompt',
      { agentId, sessionId, text: firstPrompt, turnId },
      { commandId: turnId, timeoutMs: TURN_TIMEOUT_MS }
    )
    await ws.request('mark_chat_read', { sessionId, seq: Number.MAX_SAFE_INTEGER })

    return {
      projectDirs,
      chat: { agentId, sessionId },
      zoom,
      profile
    }
  } finally {
    ws.close()
  }
}

/** CLI options; with no `--root` the CLI seeds into a fresh private temporary directory. */
export function parseSeedArgs(argv: string[]): Omit<SeedOptions, 'root'> & { root?: string } {
  let port: number | undefined
  let token: string | undefined
  let root: string | undefined
  let home: string | undefined
  let deviceId: string | undefined
  let zoom = 1.0
  let profile: ViewportProfile = 'desktop'

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]
    const next = () => {
      const value = argv[++i]
      if (value === undefined) throw new Error(`missing value for ${arg}`)
      return value
    }
    switch (arg) {
      case '--port':
        port = Number(next())
        break
      case '--token':
        token = next()
        break
      case '--root':
        root = next()
        break
      case '--home':
        home = next()
        break
      case '--device':
        deviceId = next()
        break
      case '--zoom':
        zoom = Number(next())
        break
      case '--profile':
        profile = parseViewportProfile(next())
        break
      case '--help':
      case '-h':
        console.log(
          'Usage: bun tools/bombadil/seed.ts --port <8190-8199> [--zoom 1.0] [--profile desktop|compact|phone] [--root <dir>] [--token <tok>] [--device <id>]'
        )
        process.exit(0)
        break
      default:
        throw new Error(`unknown argument: ${arg}`)
    }
  }

  if (port === undefined) {
    throw new Error('--port <8190-8199> is required')
  }
  validatePort(port)
  return {
    port,
    token,
    root,
    home,
    deviceId,
    zoom,
    profile
  }
}

if (import.meta.main) {
  try {
    const args = parseSeedArgs(process.argv.slice(2))
    const root =
      args.root ?? mkdtempSync(path.join(os.tmpdir(), `troupe-bombadil-seed-${args.port}-`))
    await seedServer({ ...args, root })
    console.error(`[bombadil:seed] seeded into ${root}`)
    console.log('seeded')
  } catch (error) {
    console.error(`[bombadil:seed] ${error instanceof Error ? error.message : String(error)}`)
    process.exit(1)
  }
}
