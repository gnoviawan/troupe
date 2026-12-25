// Asks the real Claude adapter whether the rules of a member's chat hold
// (src-tauri/src/acp/manager/ask_rules.rs). The model is a script on localhost,
// the home folder is empty but for the files of the case, and no login is used.
//
//   node scripts/ci/claude-asks-first/run.mjs <adapter> <work directory> [version]
//
// For CI only: the adapter runs commands on the machine.
import { appendFileSync } from 'node:fs'
import { cases, unchanged } from './cases.mjs'
import { conversation, offeredTools, refusingHook, savedTimer, timerOfSession } from './probes.mjs'
import { make, pinned, run, version } from './session.mjs'

const rows = []
function record(name, ok, got) {
  rows.push(`| ${name} | ${ok ? 'yes' : '**NO**'} |`)
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}`)
  if (!ok) console.log(typeof got === 'string' ? got : JSON.stringify(got, null, 2).slice(0, 8000))
  if (!ok) process.exitCode = 1
}
const notes = []
function note(text) {
  notes.push(`- ${text}`)
  console.log(`info ${text}`)
}

for (const test of cases) {
  const without = await run(test)
  const unapproved =
    !without.error && !without.judged && (test.leavesNoFile ? !without.asked : without.ran)
  if (test.mayAskAnyway && !unapproved && without.asked) {
    rows.push(`| ${test.name}: needs a yes in an ordinary chat too | shows nothing |`)
    console.log(`n/a  ${test.name}: needs a yes in an ordinary chat too`)
  } else {
    record(
      `${test.name}: runs without a yes in an ordinary chat`,
      unapproved,
      without.error ?? without
    )
  }
  const rules = await run(test, test.rules ?? 'all')
  record(
    `${test.name}: asks first with the rules`,
    !rules.error && !rules.judged && rules.asked && !rules.ran,
    rules.error ?? rules
  )
}
for (const test of unchanged) {
  const got = await run(test, test.rules)
  record(
    test.name,
    !got.error && got.judged === Boolean(test.judges) && test.expect(got),
    got.error ?? got
  )
}

const tools = await offeredTools()
record(
  'every tool that Claude offers is judged',
  tools.unknown?.length === 0,
  tools.error ?? tools.unknown
)
if (tools.offered) note(`tools: ${tools.offered.join(', ')}`)

const hook = await refusingHook()
record('a hook that refuses a command refuses it in an own turn', hook.own === true, hook)
record('it does not run in a turn of a group', hook.group === false, hook)
record('it refuses again in the own turn after that', hook.ownAgain === true, hook)

for (const stays of [true, false]) {
  const { reopens = [], error } = await conversation({ stays })
  const changes = reopens.filter(({ change }) => change)
  const name = stays ? 'a chat that stays open' : 'a chat that is reopened for each turn'
  record(
    `${name} sends the same conversation, tools and instructions`,
    !error && changes.length === 0,
    error ?? changes
  )
  for (const { rules, ms, turnMs, extras } of reopens) {
    note(
      stays
        ? `a turn without a reopen: ${turnMs} ms`
        : `to "${rules}": ${ms} ms, and the turn after it ${turnMs} ms`
    )
    for (const extra of extras) note(`that turn also has ${extra.slice(0, 600)}`)
  }
}

for (const tool of ['CronCreate', 'ScheduleWakeup']) {
  for (const rules of [undefined, ...Object.keys(pinned)]) {
    const probe = async (context) => (await make(context, { tool, input: {} })).offered
    const got = await run({}, rules, probe)
    record(
      `${tool}: ${rules ? `gone with "${rules}"` : 'there in an ordinary chat'}`,
      got === !rules,
      got
    )
  }
}
const timers = [
  ['a timer of the session', timerOfSession],
  ['a saved timer of an earlier session', savedTimer]
].flatMap(([name, goesOff]) =>
  [undefined, 'noTimers'].map(async (rules) => {
    const what = rules ? 'stays quiet in a chat of a member' : 'goes off in an ordinary chat'
    return { name: `${name} ${what}`, expected: !rules, got: await goesOff(rules) }
  })
)
for (const { name, expected, got } of await Promise.all(timers)) {
  record(name, got === expected, got)
}

if (process.env.GITHUB_STEP_SUMMARY) {
  const table = [`Claude adapter ${version}`, '', '| Case | Holds |', '| --- | --- |', ...rows]
  appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${[...table, '', ...notes].join('\n')}\n`)
}
process.exit()
