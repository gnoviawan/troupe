/**
 * The Rune desktop soak runner (V2 of the 0.8.0 plan): a real `troupe-rune`
 * attached to the seeded perf server, driven through the live driver, while
 * `troupe-rune` and `troupe-server` RSS is sampled. The pure duration, merge
 * and pass rules live in `soak.ts` beside the classic scenario.
 */

import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import type { RuneElement, RuneSocket } from '../../parity/drivers/rune-socket.ts'
import { runeKey } from '../../parity/drivers/rune-socket.ts'
import { launchRuneSoak, type RuneSoakHandle } from '../clients/rune.ts'
import { parseFlags } from '../runner/scenario-harness.ts'
import { descendants, parseStatm, type RoleOf, startProcSampler } from '../sampling/proc-sampler.ts'
import {
  defaultServerBinary,
  PERF_DEVICE_ID,
  PERF_PROJECT_NAME,
  type PerfServer,
  startPerfServer
} from '../server.ts'
import {
  formatSoakReport,
  handoffFallbackLine,
  mergeRssSamples,
  parseDurationMinutes,
  type RssPoint,
  type SoakVerdict,
  type SoakWorkload,
  soakVerdict
} from './soak.ts'

const PERF_ROOT = path.dirname(path.dirname(fileURLToPath(import.meta.url)))
const RESULTS_ROOT = path.join(PERF_ROOT, 'results')

const sleepMs = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms))
const mib = (bytes: number): string => `${Math.round((bytes / 1024 / 1024) * 10) / 10} MB`

export interface RuneSoakOptions {
  bin: string
  binLabel: string
  serverBin: string
  port: number
  display: string
  width: number
  height: number
  gl: 'lavapipe' | 'swiftshader' | 'cpu'
  durationMinutes: number
  intervalSeconds: number
  baselineMinute?: number
  thresholdPct: number
  workloadEverySeconds: number
  agentRate: number
  agentSeconds: number
  stateRoot: string
  outDir: string
  keepState: boolean
  xvfb: boolean
  readyText: string
  handoffLog?: string
}

export interface RuneSoakOutcome {
  pass: boolean
  verdict: SoakVerdict
  outDir: string
  reportPath: string
}

const RUNE_SOAK_DEFAULTS = {
  port: 8192,
  width: 1440,
  height: 900,
  gl: 'lavapipe',
  'interval-sec': 60,
  'threshold-pct': 10,
  'workload-every-sec': 120,
  'agent-rate': 5,
  'agent-seconds': 5,
  'state-root': '/tmp/troupe-perf',
  xvfb: 'on',
  ready: PERF_PROJECT_NAME
}

function stringFlag(flags: Record<string, string | number | boolean | undefined>, key: string) {
  const value = flags[key]
  return typeof value === 'string' && value.trim() !== '' ? value.trim() : undefined
}

function numberFlag(
  flags: Record<string, string | number | boolean | undefined>,
  key: string,
  fallback: number
): number {
  const value = flags[key]
  if (typeof value === 'number' && Number.isFinite(value)) return value
  if (typeof value === 'string' && value.trim() !== '' && Number.isFinite(Number(value))) {
    return Number(value)
  }
  return fallback
}

/** A display number no other X server holds, as tools/parity picks one. */
function freeDisplay(): string {
  for (let n = 90; n < 200; n++) {
    if (!existsSync(`/tmp/.X${n}-lock`) && !existsSync(`/tmp/.X11-unix/X${n}`)) return `:${n}`
  }
  throw new Error('no free X display between :90 and :199; pass --display')
}

/** Resolves the binary pair and every knob from the CLI flags and environment. */
export function parseRuneSoakArgs(argv: string[]): RuneSoakOptions {
  const flags = parseFlags(argv, RUNE_SOAK_DEFAULTS)
  const archive = stringFlag(flags, 'rune-archive') ?? process.env.TROUPE_RUNE_ARCHIVE?.trim()
  const bin =
    (archive ? path.join(archive, 'troupe-rune') : undefined) ??
    stringFlag(flags, 'rune-bin') ??
    process.env.TROUPE_RUNE_BIN?.trim() ??
    process.env.TROUPE_RUNE_APP_BIN?.trim()
  if (!bin) {
    throw new Error(
      'the Rune soak needs --rune-archive <unpacked archive dir>, --rune-bin <path> (or TROUPE_RUNE_BIN)'
    )
  }
  if (!existsSync(bin)) {
    throw new Error(`no troupe-rune at ${bin}: check --rune-archive/--rune-bin`)
  }
  const fromArchive = archive ? path.join(archive, 'troupe-server') : undefined
  const serverBin =
    (fromArchive && existsSync(fromArchive) ? fromArchive : undefined) ??
    stringFlag(flags, 'server-bin') ??
    process.env.TROUPE_SERVER_BIN?.trim() ??
    defaultServerBinary()
  if (!existsSync(serverBin)) {
    throw new Error(`no troupe-server at ${serverBin}: pass --server-bin or an archive with one`)
  }
  const stamp = new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19)
  const duration = flags.duration !== undefined ? flags.duration : flags.minutes
  return {
    bin,
    binLabel: bin,
    serverBin,
    port: numberFlag(flags, 'port', RUNE_SOAK_DEFAULTS.port),
    display: stringFlag(flags, 'display') ?? freeDisplay(),
    width: numberFlag(flags, 'width', RUNE_SOAK_DEFAULTS.width),
    height: numberFlag(flags, 'height', RUNE_SOAK_DEFAULTS.height),
    gl: (stringFlag(flags, 'gl') ?? 'lavapipe') as RuneSoakOptions['gl'],
    durationMinutes: parseDurationMinutes(duration, 180),
    intervalSeconds: Math.max(1, numberFlag(flags, 'interval-sec', 60)),
    baselineMinute:
      flags['baseline-min'] === undefined
        ? undefined
        : Math.max(1, numberFlag(flags, 'baseline-min', 60)),
    thresholdPct: Math.max(0, numberFlag(flags, 'threshold-pct', 10)),
    workloadEverySeconds: Math.max(10, numberFlag(flags, 'workload-every-sec', 120)),
    agentRate: Math.max(1, numberFlag(flags, 'agent-rate', 5)),
    agentSeconds: Math.max(1, numberFlag(flags, 'agent-seconds', 5)),
    stateRoot: path.resolve(
      stringFlag(flags, 'state-root') ?? process.env.TROUPE_PERF_STATE ?? '/tmp/troupe-perf'
    ),
    outDir: path.resolve(stringFlag(flags, 'out') ?? path.join(RESULTS_ROOT, `rune-soak-${stamp}`)),
    keepState: flags['keep-state'] === true,
    xvfb: (stringFlag(flags, 'xvfb') ?? 'on') !== 'off',
    readyText: stringFlag(flags, 'ready') ?? PERF_PROJECT_NAME,
    handoffLog: stringFlag(flags, 'handoff-log')
  }
}

async function startXvfb(
  display: string,
  width: number,
  height: number
): Promise<{ stop(): void }> {
  const child = spawn(
    'Xvfb',
    [display, '-screen', '0', `${width}x${height}x24`, '-nolisten', 'tcp'],
    { stdio: 'ignore' }
  )
  const spawnError = new Promise<Error>((resolve) => child.once('error', resolve))
  const err = await Promise.race([spawnError, sleepMs(700).then(() => null)])
  if (err) throw new Error(`Xvfb could not start: ${err.message}`)
  if (child.exitCode !== null) {
    throw new Error(`Xvfb ${display} exited (is the display in use?)`)
  }
  return { stop: () => child.kill() }
}

/** Roles in the server's tree: the server is its pid, so any binary name works. */
const soakServerRole =
  (serverPid: number): RoleOf =>
  (pid, cmd) => {
    if (pid === serverPid) return 'server'
    if (cmd.includes('fake-agent')) return 'agent'
    if (/(^|[/ ])-?(bash|zsh|sh|fish|nu)( |$)/.test(cmd)) return 'shell'
    return 'other'
  }

/** Elements of the live window, or an empty list when the driver closed. */
async function elements(socket: RuneSocket): Promise<RuneElement[]> {
  const reply = await socket.send({ cmd: 'tree' })
  return reply.ok ? ((reply.elements as RuneElement[]) ?? []) : []
}

const click = (socket: RuneSocket, element: RuneElement) =>
  socket.must({
    cmd: 'click',
    x: element.rect[0] + element.rect[2] / 2,
    y: element.rect[1] + element.rect[3] / 2
  })

/**
 * One chat turn. The first call sends from the empty pane's launcher
 * (`composer-launcher-<project>-field`); later calls use the open chat's
 * composer. Returns true once a chat turn is streaming (the send button
 * turned into "Cancel turn"), which is the proof the fake agent received it.
 */
async function sendChatTurn(
  socket: RuneSocket,
  prompt: string,
  timeoutMs: number
): Promise<boolean> {
  const composerField = (element: RuneElement) =>
    element.rect[2] > 0 &&
    element.key !== null &&
    element.key.endsWith('-field') &&
    (element.key.startsWith('composer-chat-') || element.key.startsWith('composer-launcher-'))
  // The first turn follows a project click, so the launcher can take a frame
  // or two to appear; a chat composer likewise after a tab switch.
  let field: RuneElement | undefined
  const fieldDeadline = Date.now() + 15_000
  while (!field) {
    const tree = await elements(socket)
    field =
      tree.find(
        (element) => composerField(element) && element.key?.startsWith('composer-chat-') === true
      ) ?? tree.find(composerField)
    if (!field && Date.now() >= fieldDeadline) throw new Error('no composer field is on screen')
    if (!field) await sleepMs(200)
  }
  await click(socket, field)
  await socket.must({ cmd: 'type', text: prompt })
  await socket.must({ cmd: 'key', ...runeKey('enter') })
  const deadline = Date.now() + timeoutMs
  while (Date.now() < deadline) {
    const shown = await elements(socket)
    if (
      shown.some(
        (element) =>
          element.key?.startsWith('composer-chat-') === true &&
          element.key.endsWith('-send') &&
          element.label === 'Cancel turn'
      )
    ) {
      return true
    }
    await sleepMs(200)
  }
  return false
}

/** Opens a terminal tab, focuses its surface and starts a slow line loop. */
async function startTerminal(socket: RuneSocket): Promise<boolean> {
  // The tool strip's own "New terminal" button opens a shell directly, as the
  // React surface clicks it; the shortcut only stands in when the strip is not
  // on screen.
  const tree = await elements(socket)
  const button = tree.find(
    (element) =>
      (element.label === 'New terminal' || element.text === 'New terminal') &&
      element.rect[2] > 0 &&
      element.rect[3] > 0
  )
  if (button) await click(socket, button)
  else await socket.must({ cmd: 'key', ...runeKey('ctrl-shift-alt-t') })
  const tab = await socket.send({ cmd: 'wait', text: 'Terminal 1', timeout_ms: 30_000 })
  if (!tab.ok) return false
  const tabs = await elements(socket)
  const surface = tabs.find(
    (element) =>
      element.key?.startsWith('terminal-surface-') === true &&
      element.rect[2] > 0 &&
      element.rect[3] > 0
  )
  if (surface) await click(socket, surface)
  const loop = 'm=soak; i=0; while true; do i=$((i+1)); echo "$m-tick-$i"; sleep 2; done'
  // A spawn takes a round trip, and keys typed before the PTY attaches are
  // dropped; the retype covers that.
  await sleepMs(3000)
  await socket.must({ cmd: 'type', text: loop })
  await socket.must({ cmd: 'key', ...runeKey('enter') })
  await sleepMs(3000)
  await socket.must({ cmd: 'type', text: loop })
  await socket.must({ cmd: 'key', ...runeKey('enter') })
  return true
}

/** Switches the active tab back to the chat (every tab but `Terminal n` is one). */
async function focusChatTab(socket: RuneSocket): Promise<boolean> {
  const tree = await elements(socket)
  const chat = tree.find(
    (element) =>
      element.role === 'tab' &&
      element.rect[2] > 0 &&
      !(element.label ?? '').trimStart().startsWith('Terminal')
  )
  if (!chat) return false
  await click(socket, chat)
  return true
}

/** Reads the RSS of a process tree now, for the heartbeat lines. */
function treeRssBytes(rootPid: number): number {
  let total = 0
  for (const pid of descendants(rootPid)) {
    try {
      total += parseStatm(readFileSync(`/proc/${pid}/statm`, 'utf8'))
    } catch {
      // exited between listing and reading
    }
  }
  return total
}

/** Runs the Rune desktop soak end to end and writes its report. */
export async function runRuneSoak(opts: RuneSoakOptions): Promise<RuneSoakOutcome> {
  const started = Date.now()
  const startedAt = new Date(started).toISOString()
  const stamp = startedAt.replace(/[:.]/g, '-').slice(0, 19)
  const stateDir = path.join(opts.stateRoot, `rune-soak-${stamp}`)
  rmSync(stateDir, { recursive: true, force: true })
  mkdirSync(stateDir, { recursive: true })
  mkdirSync(opts.outDir, { recursive: true })

  const notes: string[] = []
  let xvfb: { stop(): void } | null = null
  let server: PerfServer | null = null
  let app: RuneSoakHandle | null = null
  let appSampler: ReturnType<typeof startProcSampler> | null = null
  let serverSampler: ReturnType<typeof startProcSampler> | null = null
  let t0 = started
  let crashed = false
  let crashDetail: string | undefined
  let serverExit: string | undefined
  let failure: string | undefined
  let handoffFallback: string | null = null
  let handoffLogPath: string | null = null
  const workload: SoakWorkload = { prompts: 0, streams: 0, terminal: false }
  let points: RssPoint[] = []
  let serverProcs: Array<{ pid: number; role: string; cmd: string }> = []
  const intervalMs = opts.intervalSeconds * 1000

  // The teardown runs once, from the finally below or from a signal, so an
  // interrupted soak leaves no app, server, Xvfb or state dir behind.
  let tearingDown: Promise<void> | null = null
  const teardown = (): Promise<void> => {
    tearingDown ??= (async () => {
      await app?.close().catch(() => undefined)
      await server?.stop().catch(() => undefined)
      xvfb?.stop()
      if (!opts.keepState) rmSync(stateDir, { recursive: true, force: true })
    })()
    return tearingDown
  }
  const onSignal = (signal: NodeJS.Signals) => {
    console.error(`[soak] ${signal}: stopping troupe-rune, troupe-server and Xvfb`)
    void teardown().finally(() => process.exit(signal === 'SIGINT' ? 130 : 143))
  }
  process.once('SIGINT', onSignal)
  process.once('SIGTERM', onSignal)

  try {
    if (opts.xvfb) xvfb = await startXvfb(opts.display, opts.width, opts.height)
    else notes.push(`used the existing display ${opts.display} (--xvfb off)`)

    server = await startPerfServer({
      binary: opts.serverBin,
      port: opts.port,
      stateRoot: stateDir,
      token: 'perf-token',
      agentEnv: {
        PERF_AGENT_SEED: '42',
        PERF_AGENT_RATE: String(opts.agentRate),
        PERF_AGENT_CHUNK_CHARS: '120',
        PERF_AGENT_DURATION: String(opts.agentSeconds),
        PERF_AGENT_UNIQUE_SESSIONS: '1'
      }
    })
    const serverPid = server.pid
    if (serverPid === null) throw new Error('troupe-server has no pid to sample')
    void server.exited.then(({ code, signal }) => {
      if (!tearingDown) serverExit = signal ? `on ${signal}` : `with code ${code}`
    })

    app = await launchRuneSoak({
      bin: opts.bin,
      serverUrl: server.baseUrl,
      serverToken: server.token,
      deviceId: PERF_DEVICE_ID,
      display: opts.display,
      width: opts.width,
      height: opts.height,
      gl: opts.gl,
      stateDir
    })
    const socket = await app.socket()
    const ready = await socket.send({ cmd: 'wait', text: opts.readyText, timeout_ms: 180_000 })
    if (!ready.ok) {
      throw new Error(
        `the window never painted "${opts.readyText}" (the seeded project); see ${app.logPath}`
      )
    }

    // The project rail row selects the project; the empty pane's launcher is
    // already there when it is active.
    const tree = await elements(socket)
    const project = tree.find((element) => element.text === opts.readyText && element.rect[2] > 0)
    if (project) await click(socket, project).catch(() => undefined)

    t0 = Date.now()
    appSampler = startProcSampler(app.pid, () => 'app', intervalMs)
    serverSampler = startProcSampler(serverPid, soakServerRole(serverPid), intervalMs)

    // The first turn creates the chat tab; only then can the terminal open
    // without hiding the empty pane's launcher.
    workload.prompts++
    const first = await sendChatTurn(socket, 'soak turn 1', 60_000).catch((err: unknown) => {
      notes.push(`prompt 1: ${String(err).split('\n')[0]}`)
      return false
    })
    if (first) workload.streams++
    else notes.push('prompt 1 showed no streaming turn')

    workload.terminal = await startTerminal(socket).catch((err: unknown) => {
      notes.push(`terminal: ${String(err).split('\n')[0]}`)
      return false
    })
    if (workload.terminal) {
      const focused = await focusChatTab(socket).catch(() => false)
      if (!focused) notes.push('could not switch back to the chat tab after opening the terminal')
    }

    const deadline = t0 + opts.durationMinutes * 60_000
    let nextWorkload = Date.now() + opts.workloadEverySeconds * 1000
    let nextHeartbeat = Date.now() + 60_000
    while (Date.now() < deadline) {
      if (serverExit) break
      if (!app.alive()) {
        crashed = true
        crashDetail = 'the app process exited during the soak'
        break
      }
      if (Date.now() >= nextWorkload) {
        workload.prompts++
        const streamed = await sendChatTurn(socket, `soak turn ${workload.prompts}`, 45_000).catch(
          (err: unknown) => {
            notes.push(`prompt ${workload.prompts}: ${String(err).split('\n')[0]}`)
            return false
          }
        )
        if (streamed) workload.streams++
        else notes.push(`prompt ${workload.prompts} showed no streaming turn`)
        nextWorkload = Date.now() + opts.workloadEverySeconds * 1000
      }
      if (Date.now() >= nextHeartbeat) {
        const elapsedMin = Math.round(((Date.now() - t0) / 60_000) * 10) / 10
        if (app.alive()) {
          console.log(
            `[soak] ${elapsedMin}m troupe-rune ${mib(treeRssBytes(app.pid))} troupe-server tree ${mib(treeRssBytes(serverPid))}`
          )
        }
        nextHeartbeat = Date.now() + 60_000
      }
      await sleepMs(Math.min(5_000, Math.max(0, deadline - Date.now())))
    }

    if (!app.alive()) {
      crashed = true
      crashDetail ??= 'the app exited before the run ended'
    } else {
      const alive = await socket.send({ cmd: 'tree' })
      if (!alive.ok) {
        crashed = true
        crashDetail = `the live driver stopped answering: ${alive.error}`
      }
    }

    handoffLogPath = opts.handoffLog ?? path.join(app.dataDir, 'rune', 'handoff.log')
    if (existsSync(handoffLogPath)) {
      handoffFallback = handoffFallbackLine(readFileSync(handoffLogPath, 'utf8'))
    } else {
      handoffLogPath = null
      notes.push('handoff fallback: not applicable, troupe-rune was launched directly')
    }

    serverProcs = serverSampler?.processes() ?? []
    points = mergeRssSamples(appSampler?.stop() ?? [], serverSampler?.stop() ?? [], t0, intervalMs)
    appSampler = null
    serverSampler = null
  } catch (err) {
    failure = err instanceof Error ? err.message : String(err)
    points = mergeRssSamples(appSampler?.stop() ?? [], serverSampler?.stop() ?? [], t0, intervalMs)
    appSampler = null
    serverSampler = null
  } finally {
    await teardown()
    process.off('SIGINT', onSignal)
    process.off('SIGTERM', onSignal)
  }

  // The fake agents and the terminal shells are the server's children; no
  // shell there means the terminal never spawned its PTY.
  const shellSeen = serverProcs.some((proc) => proc.role === 'shell')
  if (workload.terminal && !shellSeen) {
    workload.terminal = false
    notes.push('the terminal tab opened but the server spawned no shell for it')
  }

  const verdict = soakVerdict({
    samples: points,
    durationMinutes: opts.durationMinutes,
    baselineMinute: opts.baselineMinute,
    thresholdPct: opts.thresholdPct,
    crashed,
    crashDetail,
    serverExit,
    handoffFallback,
    failure,
    workload
  })
  const finishedAt = new Date().toISOString()
  const report = formatSoakReport({
    verdict,
    samplesForReport: points,
    bin: opts.binLabel,
    serverBin: opts.serverBin,
    durationMinutes: opts.durationMinutes,
    intervalSeconds: opts.intervalSeconds,
    workloadEverySeconds: opts.workloadEverySeconds,
    workload,
    startedAt,
    finishedAt,
    outDir: opts.outDir,
    handoffLog: handoffLogPath,
    notes
  })
  const reportPath = path.join(opts.outDir, `rune-soak-${stamp}.md`)
  writeFileSync(reportPath, report)
  writeFileSync(
    path.join(opts.outDir, `rune-soak-${stamp}.json`),
    JSON.stringify(
      {
        meta: {
          startedAt,
          finishedAt,
          bin: opts.bin,
          serverBin: opts.serverBin,
          durationMinutes: opts.durationMinutes,
          intervalSeconds: opts.intervalSeconds,
          workloadEverySeconds: opts.workloadEverySeconds,
          stateDir
        },
        verdict,
        workload,
        points,
        notes
      },
      null,
      2
    )
  )
  console.log(report)
  console.log(`[soak] ${verdict.pass ? 'PASS' : 'FAIL'} → ${reportPath}`)
  return { pass: verdict.pass, verdict, outDir: opts.outDir, reportPath }
}
