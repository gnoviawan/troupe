// Runs every small CI check and reports every failure, not just the first.
//   bun scripts/ci/checks.ts            run all checks
//   bun scripts/ci/checks.ts biome tsc  run the named checks
//   bun scripts/ci/checks.ts --jobs 4   run at most four checks at a time
//
// The checks are memory-heavy (three typechecks, Biome, two Vite builds), so
// they run a few at a time instead of all at once: a 12 GB laptop otherwise
// swaps or gets OOM-killed on the local run. `--jobs` raises the limit when
// the machine has the memory for it.
import { type CheckResult, runChecksWithLimit } from './checks-scheduler'

const CHECKS: Record<string, string> = {
  rebrand: 'bun run rebrand --check',
  biome: 'bun run ci',
  'tsc:node': 'bun run typecheck:node',
  'tsc:web': 'bun run typecheck:web',
  'tsc:test': 'bun run typecheck:test',
  shell: 'bun run test:shell',
  'build:web': 'bun run build:web && test -s dist-web/index.html',
  'build:tauri': 'bun run build:frontend:tauri'
}

/** How many checks may run at once unless `--jobs` says otherwise. */
const DEFAULT_JOBS = 2

type Args = { names: string[]; jobs: number }

function parseArgs(argv: string[]): Args {
  const names: string[] = []
  let jobs = DEFAULT_JOBS
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index]
    if (arg === '--jobs' || arg === '-j') {
      const value = Number(argv[index + 1])
      if (!Number.isFinite(value) || value < 1) {
        console.error(`invalid --jobs value: ${argv[index + 1]}`)
        process.exit(2)
      }
      jobs = Math.floor(value)
      index += 1
      continue
    }
    if (arg.startsWith('--jobs=')) {
      const value = Number(arg.slice('--jobs='.length))
      if (!Number.isFinite(value) || value < 1) {
        console.error(`invalid --jobs value: ${arg.slice('--jobs='.length)}`)
        process.exit(2)
      }
      jobs = Math.floor(value)
      continue
    }
    names.push(arg)
  }
  return { names, jobs }
}

async function run(name: string, command: string): Promise<CheckResult> {
  const start = performance.now()
  const proc = Bun.spawn(['bash', '-o', 'pipefail', '-c', command], {
    stdout: 'pipe',
    stderr: 'pipe',
    env: { ...process.env, FORCE_COLOR: '1' }
  })
  const [stdout, stderr, code] = await Promise.all([
    new Response(proc.stdout).text(),
    new Response(proc.stderr).text(),
    proc.exited
  ])
  return { name, ok: code === 0, ms: performance.now() - start, output: stdout + stderr }
}

const { names, jobs } = parseArgs(process.argv.slice(2))
const unknown = names.filter((name) => !(name in CHECKS))
if (unknown.length > 0) {
  console.error(`unknown check: ${unknown.join(', ')}. Known: ${Object.keys(CHECKS).join(', ')}`)
  process.exit(2)
}
const selected = names.length > 0 ? names : Object.keys(CHECKS)
const ci = process.env.GITHUB_ACTIONS === 'true'

const results = await runChecksWithLimit(CHECKS, selected, jobs, run)

for (const result of results) {
  console.log(ci ? `::group::${result.name}` : `\n── ${result.name}`)
  console.log(result.output.trimEnd())
  if (ci) console.log('::endgroup::')
}

console.log('')
for (const result of results) {
  console.log(
    `${result.ok ? 'pass' : 'FAIL'}  ${(result.ms / 1000).toFixed(1).padStart(6)}s  ${result.name}`
  )
}
const failed = results.filter((result) => !result.ok)
for (const result of failed) {
  if (ci) console.log(`::error title=${result.name} failed::${CHECKS[result.name]}`)
}
if (failed.length > 0) {
  console.log(
    `\n${failed.length} of ${results.length} checks failed: ${failed.map((r) => r.name).join(', ')}`
  )
  process.exit(1)
}
