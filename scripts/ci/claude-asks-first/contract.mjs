// Asks the real Claude adapter whether what Troupe assumes of its wire holds.
// The model is a script on localhost, each case has a home folder of its own,
// and the only login is a made-up one.
//
//   node scripts/ci/claude-asks-first/contract.mjs <npm prefix> <work directory> [version]
//
// <npm prefix> is a folder with the adapter installed as the app installs it:
//   npm install --ignore-scripts --prefix <npm prefix> @agentclientprotocol/claude-agent-acp@X.Y.Z
//
// For CI only: the adapter runs commands on the machine.
import { appendFileSync } from 'node:fs'
import { setTimeout as sleep } from 'node:timers/promises'
import { accountCases } from './contract/account.mjs'
import { endAll, findInstall, pinnedVersion } from './contract/harness.mjs'
import { optionalCases, Skipped } from './contract/optional.mjs'
import { turnCases } from './contract/turns.mjs'

/** How many cases run at once. Each starts one or two Claude processes. */
const AT_ONCE = 4
/** Longer than any wait inside a case, for one that hangs where none is. */
const CASE_LIMIT_MS = 120_000

const [prefix, work, newest] = process.argv.slice(2)
if (!process.env.CI || !prefix || !work) {
  console.error('usage, in CI only: contract.mjs <npm prefix> <work directory> [version]')
  process.exit(2)
}

const version = newest ?? pinnedVersion
const install = findInstall(prefix)
if (install.version !== version) {
  console.error(`FAIL the adapter is ${install.version}, not ${version}`)
  process.exit(1)
}

process.on('exit', endAll)
for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => process.exit(130))

const cases = [...accountCases, ...turnCases, ...optionalCases]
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
      const got = await Promise.race([cases[index].check({ install, work }), late])
      outcome =
        got instanceof Skipped
          ? { mark: 'n/a ', holds: 'not supported', note: got.why }
          : { mark: 'ok  ', holds: 'yes', note: got }
    } catch (error) {
      outcome = { mark: 'FAIL', holds: '**NO**', failure: error.message }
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
  const table = [
    `Claude adapter ${version}: wire contract`,
    '',
    '| Case | Holds |',
    '| --- | --- |'
  ]
  appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${[...table, ...rows].join('\n')}\n`)
}
process.exit()
