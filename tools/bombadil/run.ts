/**
 * Single local entry point for Bombadil exploration against a seeded
 * `troupe-server` (React or Rune web client).
 *
 * Usage:
 *   bun tools/bombadil/run.ts --client <react|rune> --minutes 5 --port 8196 [--zoom 1.0] [--out <dir>]
 */

import { randomUUID } from 'node:crypto'
import {
  closeSync,
  copyFileSync,
  existsSync,
  constants as fsConstants,
  mkdirSync,
  mkdtempSync,
  openSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync
} from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { seededServerArgs } from '../../tests/e2e/seeded-server-args'
import { pickPort } from '../parity/server'
import { validatePort } from './ports'
import {
  DEFAULT_DEVICE_ID,
  parseViewportProfile,
  seedServer,
  VIEWPORT_PROFILES,
  type ViewportProfile
} from './seed'
import {
  convertTraceJsonlFile,
  escapeObservationsPath,
  formatEscapeSummary,
  formatViolationSummary
} from './states'
import type { UiClient } from './ui-state'

export { validatePort } from './ports'

const REPO_DIR = path.resolve(import.meta.dir, '../..')

export interface RunOptions {
  client: UiClient
  minutes: number
  port?: number
  zoom: number
  profile: ViewportProfile
  width?: number
  height?: number
  outDir: string
  serverBin?: string
  runeWebDir?: string
  specPath: string
  firstAction?: string
  token: string
  keepState: boolean
}

export const GH_CHECK_TIMEOUT_MS = 5_000

const GH_BLANK_ENV = {
  GH_TOKEN: '',
  GITHUB_TOKEN: '',
  GH_ENTERPRISE_TOKEN: '',
  GITHUB_ENTERPRISE_TOKEN: ''
} as const

export const GH_MISSING_MESSAGE = 'gh not on PATH: server cannot file issues'

/** Where execvp looks when PATH is unset (glibc and musl `_PATH_DEFPATH`). */
export const EXECVP_DEFAULT_PATH = '/bin:/usr/bin'

/**
 * Offline check that the server environment has no GitHub login: refuses when
 * GH_CONFIG_DIR is unset or holds `hosts.yml`, when `gh auth token` exits 0,
 * and when it does not finish within the timeout. Returns `no-gh` when gh is
 * not on the server's PATH: the server files bug reports only through gh, so
 * without it the server cannot file issues.
 */
export function checkGhAuthIsolated(
  env: Record<string, string | undefined>,
  timeoutMs = GH_CHECK_TIMEOUT_MS
): 'no-login' | 'no-gh' {
  if (!env.GH_CONFIG_DIR) {
    throw new Error('refusing to start: GH_CONFIG_DIR must point at a fresh empty directory')
  }
  if (existsSync(path.join(env.GH_CONFIG_DIR, 'hosts.yml'))) {
    throw new Error('refusing to start: GH_CONFIG_DIR contains hosts.yml')
  }
  // The server spawns `gh` by name: with PATH unset, execvp still finds it on its default path.
  const gh = Bun.which('gh', { PATH: env.PATH ?? EXECVP_DEFAULT_PATH })
  if (!gh) return 'no-gh'
  // The server never sees GH_HOST (buildServerEnv strips it), so neither does the check.
  const { GH_HOST: _host, ...checkEnv } = env
  const proc = Bun.spawnSync([gh, 'auth', 'token'], {
    env: checkEnv,
    timeout: timeoutMs,
    stdout: 'pipe',
    stderr: 'pipe'
  })
  if (proc.exitCode === 0) {
    throw new Error(
      'refusing to start: `gh auth token` succeeded under the server environment; unset GH_TOKEN and GH_CONFIG_DIR'
    )
  }
  if (proc.exitCode === null) {
    throw new Error(
      `refusing to start: \`gh auth token\` did not finish within ${timeoutMs} ms under the server environment`
    )
  }
  return 'no-login'
}

/**
 * Give the server a fresh empty GH_CONFIG_DIR. A caller-set GH_CONFIG_DIR is a
 * reason to refuse, never passed through. Returns the new directory; the caller
 * removes it.
 */
export function isolateGitHub(
  parentEnv: Record<string, string | undefined>,
  timeoutMs = GH_CHECK_TIMEOUT_MS
): string {
  if (parentEnv.GH_CONFIG_DIR?.trim()) {
    throw new Error(
      'refusing to start: GH_CONFIG_DIR is set by the caller; unset it (run.ts always uses a fresh empty one)'
    )
  }
  const ghConfigDir = mkdtempSync(path.join(os.tmpdir(), 'bombadil-gh-'))
  try {
    const env = { ...parentEnv, ...GH_BLANK_ENV, GH_CONFIG_DIR: ghConfigDir }
    if (checkGhAuthIsolated(env, timeoutMs) === 'no-gh') {
      console.error(`[bombadil] ${GH_MISSING_MESSAGE}`)
    }
  } catch (error) {
    rmSync(ghConfigDir, { recursive: true, force: true })
    throw error
  }
  return ghConfigDir
}

/**
 * Server environment: the parent's environment minus every inherited
 * `TROUPE_*` / `TERMUL_*` variable and GitHub credential, plus the isolated
 * home, the fresh GH_CONFIG_DIR and the run token.
 */
export function buildServerEnv(
  parentEnv: Record<string, string | undefined>,
  opts: { homeDir: string; ghConfigDir: string; token: string }
): Record<string, string | undefined> {
  const env: Record<string, string | undefined> = {}
  for (const [key, value] of Object.entries(parentEnv)) {
    if (/^(TROUPE|TERMUL)_/.test(key) || key === 'GH_HOST') continue
    env[key] = value
  }
  return {
    ...env,
    ...GH_BLANK_ENV,
    // The server resolves agent commands through a login shell; with SHELL unset (a bare
    // container) spawning the scripted agent fails with ENOENT (measured on Modal).
    SHELL: env.SHELL || (existsSync('/bin/bash') ? '/bin/bash' : '/bin/sh'),
    HOME: opts.homeDir,
    XDG_CONFIG_HOME: path.join(opts.homeDir, '.config'),
    XDG_DATA_HOME: path.join(opts.homeDir, '.local/share'),
    XDG_STATE_HOME: path.join(opts.homeDir, '.local/state'),
    XDG_CACHE_HOME: path.join(opts.homeDir, '.cache'),
    GH_CONFIG_DIR: opts.ghConfigDir,
    TROUPE_WEB_AUTH_TOKEN: opts.token,
    RUST_LOG: 'termul_manager_lib=info'
  }
}

/** What run.ts learned from the trace after Bombadil exited. */
export interface TraceOutcome {
  /** `bombadil trace --json` produced trace.jsonl. */
  dumped: boolean
  violations: number
  unknown: number
  /** trace.jsonl lines that were not JSON. */
  malformed: number
}

/**
 * Exit code for a finished run. Bombadil failures other than a violation pass
 * through. Bombadil's violation exit (2) becomes 0 only when the trace was
 * read in full, violations were parsed, and every one is known. Unknown
 * violations give 2 either way.
 */
export function runExitCode(bombadilExit: number, trace: TraceOutcome): number {
  if (bombadilExit !== 0 && bombadilExit !== 2) return bombadilExit
  if (trace.unknown > 0) return 2
  if (bombadilExit === 2) {
    const allKnown = trace.dumped && trace.malformed === 0 && trace.violations > 0
    return allKnown ? 0 : 2
  }
  return 0
}

function resolveGitCommonRoot(): string | null {
  const proc = Bun.spawnSync(['git', 'rev-parse', '--git-common-dir'], {
    cwd: REPO_DIR,
    stdout: 'pipe',
    stderr: 'pipe'
  })
  if (proc.exitCode !== 0) return null
  const commonDir = proc.stdout.toString().trim()
  if (!commonDir) return null
  const abs = path.resolve(REPO_DIR, commonDir)
  return path.basename(abs) === '.git' ? path.dirname(abs) : null
}

function resolveServerBinary(explicit?: string): string {
  const candidates: string[] = []
  if (explicit) candidates.push(path.resolve(explicit))
  const fromEnv = (process.env.TROUPE_SERVER_BIN ?? process.env.TERMUL_SERVER_BIN)?.trim()
  if (fromEnv) candidates.push(path.resolve(fromEnv))
  candidates.push(
    path.join(REPO_DIR, 'src-tauri/target/release/troupe-server'),
    path.join(REPO_DIR, 'src-tauri/target/debug/troupe-server')
  )
  const commonRoot = resolveGitCommonRoot()
  if (commonRoot && commonRoot !== REPO_DIR) {
    candidates.push(
      path.join(commonRoot, 'src-tauri/target/release/troupe-server'),
      path.join(commonRoot, 'src-tauri/target/debug/troupe-server')
    )
  }
  for (const candidate of candidates) {
    if (existsSync(candidate)) return candidate
  }
  throw new Error('no troupe-server binary found: pass --server-bin or set TROUPE_SERVER_BIN')
}

function resolveRuneWebDir(explicit?: string): string {
  const candidates: string[] = []
  if (explicit) candidates.push(path.resolve(explicit))
  const fromEnv = (process.env.TROUPE_RUNE_WEB_DIR ?? process.env.TROUPE_RUNE_TROUPE_WEB)?.trim()
  if (fromEnv) candidates.push(path.resolve(fromEnv))
  candidates.push(path.join(REPO_DIR, 'apps/rune/target/web-troupe'))
  for (const candidate of candidates) {
    if (existsSync(path.join(candidate, 'app_bg.wasm'))) return candidate
  }
  throw new Error(
    'no Rune web bundle found (missing app_bg.wasm): pass --rune-web-dir or set TROUPE_RUNE_WEB_DIR'
  )
}

const BOMBADIL_BINARIES: Record<string, string> = {
  'linux-x64': 'bombadil-linux-x64',
  'linux-arm64': 'bombadil-linux-arm64',
  'darwin-arm64': 'bombadil-darwin-arm64'
}

/**
 * Prefer the native Bombadil binary over the `node_modules/.bin` Node shim:
 * the shim runs it with spawnSync and does not forward signals, so stopping
 * the shim orphans the explorer and its Chrome.
 */
export function resolveBombadilBinary(
  repoDir = REPO_DIR,
  platform: string = process.platform,
  arch: string = process.arch
): string {
  const native = BOMBADIL_BINARIES[`${platform}-${arch}`]
  if (native) {
    const candidate = path.join(repoDir, 'node_modules/@antithesishq/bombadil/binaries', native)
    if (existsSync(candidate)) return candidate
  }
  const shim = path.join(repoDir, 'node_modules/.bin/bombadil')
  if (existsSync(shim)) return shim
  return 'bombadil'
}

function newestPlaywrightChrome(): string | undefined {
  const cacheDir =
    process.env.PLAYWRIGHT_BROWSERS_PATH?.trim() || path.join(os.homedir(), '.cache/ms-playwright')
  if (!existsSync(cacheDir)) return undefined
  const revisions = readdirSync(cacheDir)
    .map((entry) => {
      const match = entry.match(/^chromium-(\d+)$/)
      return match ? { entry, rev: Number(match[1]) } : null
    })
    .filter((item): item is { entry: string; rev: number } => item !== null)
    .sort((a, b) => b.rev - a.rev)
  for (const { entry } of revisions) {
    for (const rel of ['chrome-linux64/chrome', 'chrome-linux/chrome']) {
      const candidate = path.join(cacheDir, entry, rel)
      if (existsSync(candidate)) return candidate
    }
  }
  return undefined
}

async function resolveChromeExecutable(): Promise<string | undefined> {
  const fromEnv = process.env.CHROME?.trim()
  if (fromEnv && existsSync(fromEnv)) return fromEnv
  for (const bin of ['google-chrome', 'google-chrome-stable', 'chromium', 'chromium-browser']) {
    const found = Bun.which(bin)
    if (found) return found
  }
  const cached = newestPlaywrightChrome()
  if (cached) return cached
  try {
    const { chromium } = await import('playwright')
    const pwPath = chromium.executablePath()
    if (pwPath && existsSync(pwPath)) return pwPath
  } catch {
    // Playwright unavailable; let Bombadil perform its own lookup.
  }
  return undefined
}

function parseCliArgs(argv: string[]): RunOptions {
  let client: UiClient = 'react'
  let minutes = 5
  let port: number | undefined
  let zoom = 1.0
  let profile: ViewportProfile = 'desktop'
  let width: number | undefined
  let height: number | undefined
  let outDir: string | undefined
  let serverBin: string | undefined
  let runeWebDir: string | undefined
  let specPath = path.join(import.meta.dir, 'troupe.bombadil.ts')
  let firstAction: string | undefined
  let token: string = randomUUID()
  let keepState = false

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]!
    const next = () => {
      const value = argv[++i]
      if (value === undefined) throw new Error(`missing value for ${arg}`)
      return value
    }
    switch (arg) {
      case '--client': {
        const value = next()
        if (value !== 'react' && value !== 'rune') {
          throw new Error(`invalid --client "${value}" (expected react or rune)`)
        }
        client = value
        break
      }
      case '--minutes':
        minutes = Number(next())
        break
      case '--port':
        port = Number(next())
        break
      case '--zoom':
        zoom = Number(next())
        break
      case '--profile':
        profile = parseViewportProfile(next())
        break
      case '--width':
        width = Number(next())
        break
      case '--height':
        height = Number(next())
        break
      case '--out':
        outDir = path.resolve(next())
        break
      case '--server-bin':
        serverBin = next()
        break
      case '--rune-web-dir':
        runeWebDir = next()
        break
      case '--spec':
        specPath = path.resolve(next())
        break
      case '--first-action':
        firstAction = next()
        break
      case '--token':
        token = next()
        break
      case '--keep-state':
        keepState = true
        break
      case '--help':
      case '-h':
        console.log(
          [
            'Usage: bun tools/bombadil/run.ts [options]',
            '  --client <react|rune>        Client to explore (default: react)',
            '  --minutes <N>                Exploration duration in minutes (default: 5)',
            '  --port <8190-8199>           Test server port (default: first free in 8190-8199)',
            '  --zoom <number>              Seeded interface zoom level (default: 1.0)',
            '  --profile <desktop|compact|phone>  Viewport profile (default: desktop 1280x800)',
            '  --width <px> --height <px>   Override viewport dimensions',
            '  --out <dir>                  Output directory for trace.bin, trace.jsonl, states.jsonl, server.log',
            '  --server-bin <path>          Path to troupe-server binary',
            '  --rune-web-dir <dir>         Path to built troupe-web directory (required for --client rune)',
            '  --spec <path>                Bombadil spec file (default: tools/bombadil/troupe.bombadil.ts)',
            '  --first-action <role:name>   Force the first exploration pressByName action',
            '  --keep-state                 Keep temporary server state dir on exit'
          ].join('\n')
        )
        process.exit(0)
        break
      default:
        throw new Error(`unknown argument: ${arg}`)
    }
  }

  if (!Number.isFinite(minutes) || minutes <= 0) {
    throw new Error(`invalid --minutes ${minutes} (expected positive number)`)
  }
  if (!Number.isFinite(zoom) || zoom < 0.5 || zoom > 2.5) {
    throw new Error(`invalid --zoom ${zoom} (expected 0.5..2.5)`)
  }
  if (port !== undefined) {
    validatePort(port)
  }

  const stamp = new Date().toISOString().replace(/[:.]/g, '-')
  return {
    client,
    minutes,
    port,
    zoom,
    profile,
    width,
    height,
    outDir: outDir ?? path.join(os.tmpdir(), 'troupe-bombadil', `${client}-${stamp}`),
    serverBin,
    runeWebDir,
    specPath,
    firstAction,
    token,
    keepState
  }
}

type ChildProcess = ReturnType<typeof Bun.spawn>

function hasExited(proc: ChildProcess): boolean {
  return proc.exitCode !== null || proc.signalCode !== null
}

/** Stop a child we spawned by its PID, never signalling a PID that was already reaped. */
async function stopProcess(proc: ChildProcess, label: string): Promise<void> {
  if (hasExited(proc)) return
  proc.kill('SIGTERM')
  await Promise.race([proc.exited, Bun.sleep(3_000)])
  if (hasExited(proc)) return
  console.error(`[bombadil] ${label} did not exit on SIGTERM; sending SIGKILL`)
  proc.kill('SIGKILL')
  await Promise.race([proc.exited, Bun.sleep(1_000)])
}

/**
 * PIDs of every live descendant of `pid`, read from Linux `/proc` (none
 * elsewhere). Agents the server spawns (`npx <agent> --acp`) can outlive it
 * and keep writing into its state dir, so they are collected before the
 * server stops and stopped by PID after it.
 */
export function descendantPids(pid: number): number[] {
  if (!existsSync('/proc/self/stat')) return []
  const children = new Map<number, number[]>()
  for (const entry of readdirSync('/proc')) {
    if (!/^\d+$/.test(entry)) continue
    let stat: string
    try {
      stat = readFileSync(`/proc/${entry}/stat`, 'utf8')
    } catch {
      continue
    }
    // After the parenthesised command name: state, then the parent PID.
    const ppid = Number(stat.slice(stat.lastIndexOf(')') + 2).split(' ')[1])
    children.set(ppid, [...(children.get(ppid) ?? []), Number(entry)])
  }
  const found: number[] = []
  const queue = [pid]
  while (queue.length > 0) {
    for (const child of children.get(queue.shift()!) ?? []) {
      found.push(child)
      queue.push(child)
    }
  }
  return found
}

function pidAlive(pid: number): boolean {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

/** SIGTERM each PID still alive, then SIGKILL the ones left after `graceMs`. */
export async function stopPids(pids: readonly number[], graceMs = 2_000): Promise<void> {
  const signal = (sig: NodeJS.Signals) => {
    for (const pid of pids) {
      try {
        process.kill(pid, sig)
      } catch {
        // Already gone.
      }
    }
  }
  signal('SIGTERM')
  const deadline = Date.now() + graceMs
  while (pids.some(pidAlive) && Date.now() < deadline) await Bun.sleep(100)
  signal('SIGKILL')
}

/**
 * Dump trace.bin to trace.jsonl. Only an exit 0 counts as dumped: a dump that
 * failed part way may still have printed complete lines, and those would hide
 * every violation after them. The partial output is kept as trace.jsonl for
 * inspection, but the trace counts as unread.
 */
export function dumpTraceJsonl(
  bombadilBin: string,
  traceBinPath: string,
  traceJsonlPath: string
): boolean {
  if (!existsSync(traceBinPath)) return false
  const proc = Bun.spawnSync([bombadilBin, 'trace', '--json', traceBinPath], {
    stdout: 'pipe',
    stderr: 'pipe'
  })
  writeFileSync(traceJsonlPath, proc.stdout, { flag: 'wx', mode: 0o600 })
  if (proc.exitCode !== 0) {
    console.error(`[bombadil] trace dump failed (exit ${proc.exitCode ?? proc.signalCode})`)
    return false
  }
  return true
}

/** Files a run writes into --out; a run refuses an --out that already holds any of them. */
export function runOutputFiles(outDir: string): string[] {
  const states = path.join(outDir, 'states.jsonl')
  return [
    path.join(outDir, 'trace.bin'),
    path.join(outDir, 'trace.jsonl'),
    states,
    escapeObservationsPath(states),
    path.join(outDir, 'server.log'),
    path.join(outDir, 'bombadil.log')
  ]
}

const STOP_SIGNALS = ['SIGINT', 'SIGTERM', 'SIGHUP'] as const
type StopSignal = (typeof STOP_SIGNALS)[number]
const SIGNAL_EXIT: Record<StopSignal, number> = { SIGHUP: 129, SIGINT: 130, SIGTERM: 143 }

export async function runBombadil(opts: RunOptions): Promise<number> {
  if (opts.port !== undefined) {
    validatePort(opts.port)
  }

  // Guard 1: fresh empty GH_CONFIG_DIR and an offline no-login check, before any server starts.
  const ghConfigDir = isolateGitHub(process.env)

  let port: number
  let serverBin: string
  let runeWebDir: string | undefined
  let bombadilBin: string
  try {
    // Guard 2: port strictly inside 8190-8199, then binaries.
    port = await pickPort(opts.port)
    validatePort(port)
    serverBin = resolveServerBinary(opts.serverBin)
    runeWebDir = opts.client === 'rune' ? resolveRuneWebDir(opts.runeWebDir) : undefined
    bombadilBin = resolveBombadilBinary()
    const taken = runOutputFiles(opts.outDir).filter((file) => existsSync(file))
    if (taken.length > 0) {
      throw new Error(
        `refusing to overwrite ${taken.map((f) => path.basename(f)).join(', ')} in --out`
      )
    }
    mkdirSync(opts.outDir, { recursive: true, mode: 0o700 })
  } catch (error) {
    rmSync(ghConfigDir, { recursive: true, force: true })
    throw error
  }

  const stateDir = mkdtempSync(path.join(os.tmpdir(), `bombadil-state-${port}-`))
  const homeDir = path.join(stateDir, 'home')
  const stateLogPath = path.join(stateDir, 'server.log')
  const outLogPath = path.join(opts.outDir, 'server.log')
  const traceBinPath = path.join(opts.outDir, 'trace.bin')
  const traceJsonlPath = path.join(opts.outDir, 'trace.jsonl')
  const statesJsonlPath = path.join(opts.outDir, 'states.jsonl')

  const serverArgs = [...seededServerArgs({ port, stateDir })]
  if (runeWebDir) {
    serverArgs.push('--experimental-rune-client', '--rune-web-dir', runeWebDir)
  }
  const serverEnv = buildServerEnv(process.env, { homeDir, ghConfigDir, token: opts.token })

  let serverProc: ChildProcess | null = null
  let bombadilProc: ChildProcess | null = null
  let interruptedSignal: StopSignal | null = null
  let cleanupPromise: Promise<void> | null = null

  // One shared cleanup: a second signal waits for the cleanup already running.
  const cleanup = (): Promise<void> => {
    cleanupPromise ??= removeRunState()
    return cleanupPromise
  }
  const removeRunState = async (): Promise<void> => {
    if (serverProc) {
      const spawned = hasExited(serverProc) ? [] : descendantPids(serverProc.pid)
      await stopProcess(serverProc, 'troupe-server')
      await stopPids(spawned)
    }
    if (existsSync(stateLogPath)) {
      try {
        copyFileSync(stateLogPath, outLogPath, fsConstants.COPYFILE_EXCL)
      } catch {
        // best-effort copy
      }
    }
    if (!opts.keepState) {
      rmSync(stateDir, { recursive: true, force: true })
    }
    rmSync(ghConfigDir, { recursive: true, force: true })
  }

  const onSignal = (sig: StopSignal) => {
    if (interruptedSignal) {
      console.error(`[bombadil] received a second signal (${sig}), killing explorer and server`)
      if (bombadilProc && !hasExited(bombadilProc)) bombadilProc.kill('SIGKILL')
      if (serverProc && !hasExited(serverProc)) serverProc.kill('SIGKILL')
      void cleanup().finally(() => process.exit(SIGNAL_EXIT[interruptedSignal ?? sig]))
      return
    }
    interruptedSignal = sig
    console.error(`[bombadil] received ${sig}, stopping explorer and server`)
    if (bombadilProc && !hasExited(bombadilProc)) bombadilProc.kill('SIGINT')
    // Still seeding: stopping the server makes seeding fail at once instead of finishing.
    else if (serverProc && !hasExited(serverProc)) serverProc.kill('SIGTERM')
  }
  const handlers = STOP_SIGNALS.map((sig) => [sig, () => onSignal(sig)] as const)
  for (const [sig, handler] of handlers) process.on(sig, handler)

  try {
    mkdirSync(homeDir, { recursive: true })
    const logFd = openSync(stateLogPath, 'wx', 0o600)
    // The state dir as cwd: agents the server spawns write there, not into this checkout.
    const server = Bun.spawn([serverBin, ...serverArgs], {
      cwd: stateDir,
      env: serverEnv,
      stdout: logFd,
      stderr: logFd
    })
    serverProc = server
    closeSync(logFd)
    console.error(`[bombadil] started troupe-server on port ${port}`)
    const serverExitCode = (): number | null =>
      server.exitCode ?? (server.signalCode !== null ? -1 : null)

    await seedServer({
      port,
      token: opts.token,
      root: stateDir,
      home: homeDir,
      deviceId: DEFAULT_DEVICE_ID,
      zoom: opts.zoom,
      profile: opts.profile,
      serverExitCode
    })
    console.error(`[bombadil] seeded port ${port} (zoom=${opts.zoom}, profile=${opts.profile})`)

    const viewport = VIEWPORT_PROFILES[opts.profile]
    const width = opts.width ?? viewport.width
    const height = opts.height ?? viewport.height
    const seconds = Math.max(1, Math.round(opts.minutes * 60))
    const query = opts.firstAction
      ? `?bombadil_first_action=${encodeURIComponent(opts.firstAction)}`
      : ''
    const originUrl =
      opts.client === 'rune'
        ? `http://127.0.0.1:${port}/rune/${query}#token=${encodeURIComponent(opts.token)}`
        : `http://127.0.0.1:${port}/${query}#token=${encodeURIComponent(opts.token)}`

    const bombadilArgs = [
      'browser',
      'test',
      originUrl,
      opts.specPath,
      '--headless',
      '--no-sandbox',
      '--width',
      String(width),
      '--height',
      String(height),
      '--time-limit',
      `${seconds}s`,
      '--output-path',
      traceBinPath,
      '--output-path-overwrite'
    ]

    const chromePath = await resolveChromeExecutable()
    const bombadilEnv: Record<string, string | undefined> = {
      ...process.env,
      ...GH_BLANK_ENV,
      GH_CONFIG_DIR: ghConfigDir
    }
    if (chromePath) {
      bombadilEnv.CHROME = chromePath
    }

    // Last interrupt check right before the explorer starts.
    if (interruptedSignal) {
      await cleanup()
      return SIGNAL_EXIT[interruptedSignal]
    }
    if (serverExitCode() !== null) {
      throw new Error(`troupe-server exited (code ${serverExitCode()}) before exploration started`)
    }

    // Bombadil's own log, so a run that ends early (exit 1) says why.
    const bombadilLogFd = openSync(path.join(opts.outDir, 'bombadil.log'), 'wx', 0o600)
    bombadilProc = Bun.spawn([bombadilBin, ...bombadilArgs], {
      cwd: REPO_DIR,
      env: bombadilEnv,
      stdout: bombadilLogFd,
      stderr: bombadilLogFd
    })
    closeSync(bombadilLogFd)

    const exitCode = await bombadilProc.exited
    await cleanup()

    let stateCount = 0
    let summary = '0 violations (0 known, 0 unknown), escape: no probes'
    const trace: TraceOutcome = { dumped: false, violations: 0, unknown: 0, malformed: 0 }
    if (dumpTraceJsonl(bombadilBin, traceBinPath, traceJsonlPath)) {
      const converted = convertTraceJsonlFile(traceJsonlPath, statesJsonlPath)
      stateCount = converted.written
      summary = `${formatViolationSummary(converted)}, ${formatEscapeSummary(converted.observations)}`
      Object.assign(trace, {
        dumped: true,
        violations: converted.violations,
        unknown: converted.unknown,
        malformed: converted.malformed
      })
    } else if (exitCode === 2) {
      summary = 'violations found but the trace could not be read (all unknown)'
    }

    console.log(`${opts.client}: ${stateCount} states, ${summary}, trace ${traceBinPath}`)
    if (interruptedSignal) {
      return SIGNAL_EXIT[interruptedSignal]
    }
    return runExitCode(exitCode, trace)
  } catch (error) {
    await cleanup()
    if (interruptedSignal) {
      console.error(`[bombadil] ${error instanceof Error ? error.message : String(error)}`)
      return SIGNAL_EXIT[interruptedSignal]
    }
    throw error
  } finally {
    for (const [sig, handler] of handlers) process.off(sig, handler)
  }
}

if (import.meta.main) {
  try {
    const opts = parseCliArgs(process.argv.slice(2))
    const code = await runBombadil(opts)
    process.exit(code)
  } catch (error) {
    console.error(`[bombadil] ${error instanceof Error ? error.message : String(error)}`)
    process.exit(1)
  }
}
