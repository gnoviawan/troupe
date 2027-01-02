// Asks the real `opencode acp` whether what Troupe's adapter assumes of its
// wire holds. The model is a script on localhost, each case has a home folder
// of its own, and no login is used.
//
//   node scripts/ci/opencode-contract/contract.mjs <opencode binary> <work directory> [version]
//
// Without [version] the binary must be the release in pin.json.
//
// For CI only: OpenCode runs commands on the machine.
import { appendFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { commandCases } from './commands.mjs'
import { endAll, pinnedVersion } from './harness.mjs'
import { sessionCases } from './sessions.mjs'
import { subagentCases } from './subagents.mjs'
import { toolCases } from './tools.mjs'
import { turnCases } from './turns.mjs'

/** How many cases run at once. Each starts one OpenCode and its server. */
const AT_ONCE = 4
/** Longer than any wait inside a case, for one that hangs where none is. */
const CASE_LIMIT_MS = 90_000

const [binary, work, newest] = process.argv.slice(2)
if (!process.env.CI || !binary || !work) {
  console.error('usage, in CI only: contract.mjs <opencode binary> <work directory> [version]')
  process.exit(2)
}

const run = { binary: resolve(binary), work, version: newest ?? pinnedVersion }

process.on('exit', endAll)
for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => process.exit(130))

const cases = [...sessionCases, ...subagentCases, ...turnCases, ...toolCases, ...commandCases]
const outcomes = []
let next = 0
async function worker() {
  while (next < cases.length) {
    const index = next++
    const began = performance.now()
    let outcome
    try {
      const late = sleep(CASE_LIMIT_MS, undefined, { ref: false }).then(() => {
        throw new Error(`the case took over ${CASE_LIMIT_MS / 1000} s`)
      })
      const note = await Promise.race([cases[index].check(run), late])
      outcome = { mark: 'ok  ', holds: 'yes', note }
    } catch (error) {
      outcome = { mark: 'FAIL', holds: '**NO**', failure: error.message || String(error) }
    }
    outcomes[index] = { ...outcome, ms: Math.round(performance.now() - began) }
  }
}
await Promise.all(Array.from({ length: AT_ONCE }, worker))

const rows = []
for (const [index, { mark, holds, note, failure, ms }] of outcomes.entries()) {
  const name = cases[index].name
  rows.push(`| ${name} | ${holds}${note ? ` (${note})` : ''} |`)
  console.log(`${mark} ${name} (${ms} ms)${note ? `: ${note}` : ''}`)
  if (failure) {
    console.log(failure)
    process.exitCode = 1
  }
}

if (process.env.GITHUB_STEP_SUMMARY) {
  const table = [`OpenCode ${run.version}: wire contract`, '', '| Case | Holds |', '| --- | --- |']
  appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${[...table, ...rows].join('\n')}\n`)
}
process.exit()
