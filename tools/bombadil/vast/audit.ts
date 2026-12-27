import { randomBytes } from 'node:crypto'
import { chmodSync, existsSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs'
import { homedir, tmpdir } from 'node:os'
import path from 'node:path'

/** The least that onvast.py rents: 32 cores, so 4 cells of 8 cores at once, for at most this price. */
export const VAST_CELLS_AT_ONCE = 4
export const VAST_MAX_USD_PER_HOUR = 1.6
export const VAST_CELL_BOOT_MINUTES = 1
/** Start of the machine, build of the image, and the idle time before it is given back. */
export const VAST_OVERHEAD_MINUTES = 20
export const MAX_CELL_MINUTES = 25

export const DEFAULT_REPO = 'gnoviawan/troupe'
export const DEFAULT_OUT_DIR = '/tmp/troupe-ui-audit'
export const DEFAULT_BUDGET_USD = 15
export const INPUTS_VOLUME_NAME = 'troupe-audit-inputs'
export const RUNS_VOLUME_NAME = 'troupe-audit-runs'

export type AuditClient = 'react' | 'rune'
export type AuditProfileName = 'desktop' | 'desktop-zoom' | 'phone'

export interface AuditProfile {
  name: AuditProfileName
  width: number
  height: number
  zoom: number
}

export interface AuditCell {
  cellId: string
  client: AuditClient
  profile: AuditProfileName
  width: number
  height: number
  zoom: number
  minutes: number
  runIndex: number
}

export interface BuildCellMatrixOptions {
  runs: number
  minutes: number
  clients?: readonly AuditClient[]
  profiles?: readonly AuditProfile[]
}

export interface AuditCliOptions {
  sha: string
  runs: number
  minutes: number
  budgetUsd: number
  clients: AuditClient[]
  profiles: AuditProfile[]
  runId?: string
  outDir: string
  repo: string
}

export const AUDIT_CLIENTS: readonly AuditClient[] = ['react', 'rune']

export const AUDIT_PROFILES: readonly AuditProfile[] = [
  { name: 'desktop', width: 1280, height: 800, zoom: 1.0 },
  { name: 'desktop-zoom', width: 1024, height: 768, zoom: 1.1 },
  { name: 'phone', width: 390, height: 844, zoom: 1.0 }
]

const SHA_PATTERN = /^[0-9a-fA-F]{7,40}$/
const REPO_PATTERN = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/
const SAFE_SEGMENT_PATTERN = /^[A-Za-z0-9._-]+$/

const USAGE = `Usage: bun tools/bombadil/vast/audit.ts --sha <sha> [options]

Options:
  --sha <sha>                 Commit SHA (7-40 hex chars, required)
  --runs <n>                  Runs per (client, profile) cell group (default: 16)
  --minutes <n>               Exploration minutes per cell (default: 10)
  --budget-usd <usd>          Maximum estimated Vast.ai spend in USD (default: 15)
  --client <react|rune>       Filter client (repeatable or comma-separated)
  --profile <name>            Filter profile: desktop, desktop-zoom, phone
  --run-id <id>               Explicit run directory name (default: timestamp-sha-rand)
  --out-dir <path>            Local pull root (default: /tmp/troupe-ui-audit)
  --repo <owner/name>         GitHub repository (default: gnoviawan/troupe)
  -h, --help                  Show this help`

export function buildCellMatrix(options: BuildCellMatrixOptions): AuditCell[] {
  const { runs, minutes } = options
  if (!Number.isInteger(runs) || runs < 1) {
    throw new Error(`runs must be a positive integer, got ${runs}`)
  }
  if (!Number.isFinite(minutes) || minutes <= 0 || minutes > MAX_CELL_MINUTES) {
    throw new Error(`minutes must be in (0, ${MAX_CELL_MINUTES}], got ${minutes}`)
  }

  const clients = options.clients ?? AUDIT_CLIENTS
  const profiles = options.profiles ?? AUDIT_PROFILES
  if (clients.length === 0) throw new Error('at least one client is required')
  if (profiles.length === 0) throw new Error('at least one profile is required')

  const cells: AuditCell[] = []
  for (const client of clients) {
    for (const profile of profiles) {
      for (let runIndex = 0; runIndex < runs; runIndex += 1) {
        cells.push({
          cellId: `${client}-${profile.name}-r${String(runIndex + 1).padStart(2, '0')}`,
          client,
          profile: profile.name,
          width: profile.width,
          height: profile.height,
          zoom: profile.zoom,
          minutes,
          runIndex
        })
      }
    }
  }
  return cells
}

export function estimateCostUsd(cellCount: number, minutes: number): number {
  if (!Number.isFinite(cellCount) || cellCount < 0) {
    throw new Error(`cellCount must be non-negative, got ${cellCount}`)
  }
  if (!Number.isFinite(minutes) || minutes <= 0) {
    throw new Error(`minutes must be positive, got ${minutes}`)
  }
  if (cellCount === 0) return 0
  const rounds = Math.ceil(cellCount / VAST_CELLS_AT_ONCE)
  const machineMinutes = rounds * (minutes + VAST_CELL_BOOT_MINUTES) + VAST_OVERHEAD_MINUTES
  return (machineMinutes / 60) * VAST_MAX_USD_PER_HOUR
}

export function formatBudgetUsd(budgetUsd: number): string {
  return Number.isInteger(budgetUsd) ? `$${budgetUsd}` : `$${budgetUsd.toFixed(2)}`
}

export function checkBudget(
  estimateUsd: number,
  budgetUsd: number
): { ok: true } | { ok: false; message: string } {
  if (estimateUsd > budgetUsd) {
    return {
      ok: false,
      message: `estimate $${estimateUsd.toFixed(2)} exceeds budget ${formatBudgetUsd(budgetUsd)}`
    }
  }
  return { ok: true }
}

export function generateRunId(sha: string, now: Date = new Date()): string {
  const stamp = now
    .toISOString()
    .replace(/[-:]/g, '')
    .replace(/\.\d{3}Z$/, 'Z')
  const suffix = randomBytes(3).toString('hex')
  return `${stamp}-${sha.slice(0, 8)}-${suffix}`
}

/** onvast.py rents the machine and keeps the volumes. It needs nothing but python3 and ssh. */
const ONVAST = ['python3', path.join(import.meta.dir, 'onvast.py')]

function parseClients(raw: string[]): AuditClient[] {
  if (raw.length === 0) return [...AUDIT_CLIENTS]
  const seen = new Set<AuditClient>()
  for (const item of raw) {
    for (const part of item.split(',')) {
      const value = part.trim()
      if (!value) continue
      if (value !== 'react' && value !== 'rune') {
        throw new Error(`unknown client: ${value} (expected react or rune)`)
      }
      seen.add(value)
    }
  }
  return AUDIT_CLIENTS.filter((c) => seen.has(c))
}

function parseProfiles(raw: string[]): AuditProfile[] {
  if (raw.length === 0) return [...AUDIT_PROFILES]
  const seen = new Set<AuditProfileName>()
  const validNames = new Set<string>(AUDIT_PROFILES.map((p) => p.name))
  for (const item of raw) {
    for (const part of item.split(',')) {
      const value = part.trim()
      if (!value) continue
      if (!validNames.has(value)) {
        throw new Error(`unknown profile: ${value} (expected desktop, desktop-zoom, or phone)`)
      }
      seen.add(value as AuditProfileName)
    }
  }
  return AUDIT_PROFILES.filter((p) => seen.has(p.name))
}

export function parseAuditArgs(argv: readonly string[]): AuditCliOptions {
  let sha = ''
  let runs = 16
  let minutes = 10
  let budgetUsd = DEFAULT_BUDGET_USD
  let runId: string | undefined
  let outDir = DEFAULT_OUT_DIR
  let repo = DEFAULT_REPO
  const clientArgs: string[] = []
  const profileArgs: string[] = []

  const nextValue = (index: number, flag: string): string => {
    const val = argv[index + 1]
    if (val === undefined || val.startsWith('--')) {
      throw new Error(`missing value for ${flag}`)
    }
    return val
  }

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i]
    switch (arg) {
      case '--sha':
        sha = nextValue(i, arg)
        i += 1
        break
      case '--runs':
        runs = Number.parseInt(nextValue(i, arg), 10)
        i += 1
        break
      case '--minutes':
        minutes = Number.parseFloat(nextValue(i, arg))
        i += 1
        break
      case '--budget-usd':
        budgetUsd = Number.parseFloat(nextValue(i, arg))
        i += 1
        break
      case '--client':
        clientArgs.push(nextValue(i, arg))
        i += 1
        break
      case '--profile':
        profileArgs.push(nextValue(i, arg))
        i += 1
        break
      case '--run-id':
        runId = nextValue(i, arg)
        i += 1
        break
      case '--out-dir':
        outDir = nextValue(i, arg)
        i += 1
        break
      case '--repo':
        repo = nextValue(i, arg)
        i += 1
        break
      default:
        throw new Error(`unknown argument: ${arg}`)
    }
  }

  if (!SHA_PATTERN.test(sha)) {
    throw new Error('--sha is required and must be 7-40 hex characters')
  }
  if (!Number.isInteger(runs) || runs < 1) {
    throw new Error('--runs must be a positive integer')
  }
  if (!Number.isFinite(minutes) || minutes <= 0 || minutes > MAX_CELL_MINUTES) {
    throw new Error(
      `--minutes must be in (0, ${MAX_CELL_MINUTES}] to fit within the 30-minute Function timeout`
    )
  }
  if (!Number.isFinite(budgetUsd) || budgetUsd <= 0) {
    throw new Error('--budget-usd must be a positive number')
  }
  if (!REPO_PATTERN.test(repo)) {
    throw new Error('--repo must be in owner/name format')
  }
  if (
    runId !== undefined &&
    (runId === '.' || runId === '..' || !SAFE_SEGMENT_PATTERN.test(runId))
  ) {
    throw new Error('--run-id must contain only letters, digits, ., _, or -')
  }

  return {
    sha,
    runs,
    minutes,
    budgetUsd,
    clients: parseClients(clientArgs),
    profiles: parseProfiles(profileArgs),
    runId,
    outDir,
    repo
  }
}

interface CommandResult {
  code: number
  stdout: string
  stderr: string
}

async function execCapture(
  cmd: string[],
  opts?: { env?: Record<string, string | undefined> }
): Promise<CommandResult> {
  const proc = Bun.spawn(cmd, {
    stdout: 'pipe',
    stderr: 'pipe',
    env: opts?.env ?? process.env
  })
  const [stdout, stderr, code] = await Promise.all([
    new Response(proc.stdout).text(),
    new Response(proc.stderr).text(),
    proc.exited
  ])
  return { code, stdout, stderr }
}

async function execInherit(
  cmd: string[],
  opts?: { env?: Record<string, string | undefined> }
): Promise<number> {
  const proc = Bun.spawn(cmd, {
    stdin: 'inherit',
    stdout: 'inherit',
    stderr: 'inherit',
    env: opts?.env ?? process.env
  })
  const forward = (signal: NodeJS.Signals) => {
    try {
      proc.kill(signal)
    } catch {
      // Child already exited.
    }
  }
  const onSigint = () => forward('SIGINT')
  const onSigterm = () => forward('SIGTERM')
  process.on('SIGINT', onSigint)
  process.on('SIGTERM', onSigterm)
  try {
    return await proc.exited
  } finally {
    process.off('SIGINT', onSigint)
    process.off('SIGTERM', onSigterm)
  }
}

async function resolveFullSha(repo: string, sha: string): Promise<string> {
  if (sha.length === 40) return sha.toLowerCase()
  const res = await execCapture(['gh', 'api', `repos/${repo}/commits/${sha}`, '--jq', '.sha'])
  if (res.code !== 0) {
    throw new Error(`failed to resolve commit via gh api: ${res.stderr.trim()}`)
  }
  const full = res.stdout.trim().toLowerCase()
  if (!/^[0-9a-f]{40}$/.test(full)) {
    throw new Error('gh api returned an unexpected commit SHA')
  }
  return full
}

async function volumeHasInputs(sha: string): Promise<boolean> {
  const rootLs = await execCapture([...ONVAST, 'volume', 'ls', INPUTS_VOLUME_NAME, sha])
  if (rootLs.code !== 0) return false
  const rootEntries = rootLs.stdout
    .split(/\r?\n/)
    .map((line) => line.trim().split('  ')[0])
    .filter(Boolean)
  const hasServer = rootEntries.some((entry) => entry === `${sha}/troupe-server`)
  if (!hasServer) return false

  const webLs = await execCapture([
    ...ONVAST,
    'volume',
    'ls',
    INPUTS_VOLUME_NAME,
    `${sha}/troupe-web`
  ])
  if (webLs.code !== 0) return false
  const webEntries = webLs.stdout
    .split(/\r?\n/)
    .map((line) => line.trim().split('  ')[0])
    .filter(Boolean)
  return webEntries.some((entry) => entry === `${sha}/troupe-web/app_bg.wasm`)
}

async function findInputsRunId(repo: string, sha: string): Promise<string> {
  const artifactName = `ui-audit-inputs-${sha}`
  const res = await execCapture([
    'gh',
    'api',
    `repos/${repo}/actions/artifacts?name=${artifactName}&per_page=10`,
    '--jq',
    '[.artifacts[] | select(.expired == false)][0].workflow_run.id // empty'
  ])
  if (res.code !== 0) {
    throw new Error(`failed to query artifacts via gh api: ${res.stderr.trim()}`)
  }
  const runId = res.stdout.trim()
  if (!/^\d+$/.test(runId)) {
    throw new Error(
      `no unexpired ${artifactName} artifact found; dispatch ui-audit-inputs.yml for that commit first`
    )
  }
  return runId
}

async function ensureInputsInVolume(repo: string, sha: string): Promise<{ uploaded: boolean }> {
  if (await volumeHasInputs(sha)) {
    console.error(`[audit] reusing cached inputs in ${INPUTS_VOLUME_NAME}/${sha.slice(0, 12)}`)
    return { uploaded: false }
  }

  const workflowRunId = await findInputsRunId(repo, sha)
  const artifactName = `ui-audit-inputs-${sha}`
  const staging = mkdtempSync(path.join(tmpdir(), 'troupe-audit-inputs-'))

  try {
    console.error(`[audit] downloading ${artifactName} from GitHub Actions`)
    const dl = await execCapture([
      'gh',
      'run',
      'download',
      workflowRunId,
      '-R',
      repo,
      '-n',
      artifactName,
      '-D',
      staging
    ])
    if (dl.code !== 0) {
      throw new Error(`gh run download failed: ${dl.stderr.trim()}`)
    }

    const serverBin = path.join(staging, 'troupe-server')
    const runeWasm = path.join(staging, 'troupe-web', 'app_bg.wasm')
    if (!existsSync(serverBin)) {
      throw new Error('downloaded artifact is missing troupe-server')
    }
    if (!existsSync(runeWasm)) {
      throw new Error('downloaded artifact is missing troupe-web/app_bg.wasm')
    }
    chmodSync(serverBin, 0o755)

    console.error(`[audit] storing inputs in ${INPUTS_VOLUME_NAME}/${sha.slice(0, 12)}`)
    const put = await execCapture([
      ...ONVAST,
      'volume',
      'put',
      INPUTS_VOLUME_NAME,
      `/${sha}`,
      staging
    ])
    if (put.code !== 0) {
      throw new Error(`volume put failed: ${put.stderr.trim() || put.stdout.trim()}`)
    }
    return { uploaded: true }
  } finally {
    rmSync(staging, { recursive: true, force: true })
  }
}

export function requireVastKey(
  env: Record<string, string | undefined> = process.env,
  keyFile = path.join(env.XDG_CONFIG_HOME ?? path.join(homedir(), '.config'), 'vastai/vast_api_key')
): void {
  if (env.VAST_API_KEY?.trim() || existsSync(keyFile)) return
  throw new Error(
    'no key for Vast.ai: export VAST_API_KEY or run `vastai set api-key` (never store it in the repo)'
  )
}

export async function runAudit(opts: AuditCliOptions): Promise<number> {
  const cells = buildCellMatrix({
    runs: opts.runs,
    minutes: opts.minutes,
    clients: opts.clients,
    profiles: opts.profiles
  })
  const estimateUsd = estimateCostUsd(cells.length, opts.minutes)
  console.log(`cells ${cells.length}, estimate $${estimateUsd.toFixed(2)}`)

  const budget = checkBudget(estimateUsd, opts.budgetUsd)
  if (!budget.ok) {
    console.error(budget.message)
    return 1
  }

  requireVastKey()

  const fullSha = await resolveFullSha(opts.repo, opts.sha)
  const runId = opts.runId ?? generateRunId(fullSha)

  await ensureInputsInVolume(opts.repo, fullSha)

  const appPath = path.join(import.meta.dir, 'app.py')
  const auditExit = await execInherit(
    [
      ...ONVAST,
      'run',
      `${appPath}::audit`,
      '--sha',
      fullSha,
      '--run-id',
      runId,
      '--cells-json',
      JSON.stringify(cells)
    ],
    {
      env: {
        ...process.env,
        TROUPE_AUDIT_SHA: fullSha,
        TROUPE_AUDIT_REPO: opts.repo
      }
    }
  )

  const outRoot = path.resolve(opts.outDir)
  mkdirSync(outRoot, { recursive: true })
  const pulledDir = path.join(outRoot, runId)

  const getExit = await execCapture([...ONVAST, 'volume', 'get', RUNS_VOLUME_NAME, runId, outRoot])
  if (getExit.code !== 0) {
    console.error(`volume get failed: ${getExit.stderr.trim() || getExit.stdout.trim()}`)
    return auditExit !== 0 ? auditExit : 1
  }

  console.log(`pulled ${pulledDir}`)
  return auditExit
}

export async function main(argv: readonly string[] = process.argv.slice(2)): Promise<number> {
  if (argv.includes('--help') || argv.includes('-h')) {
    console.log(USAGE)
    return 0
  }
  try {
    const opts = parseAuditArgs(argv)
    return await runAudit(opts)
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error))
    return 1
  }
}

if (import.meta.main) {
  process.exit(await main())
}
