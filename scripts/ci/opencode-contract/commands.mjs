// What Troupe relies on for slash commands: their order, when they end, how to
// stop them, their arguments and goals.
import { setTimeout as sleep } from 'node:timers/promises'
import { endsEarly, expect, until, withOpenCode } from './harness.mjs'
import { gate, say, script } from './model.mjs'

const GOAL = 'opencode/goal'
const config = {
  commands: { 'zz-contract': { description: 'A test.', template: 'EXPANDED[$ARGUMENTS]' } }
}

async function order(run) {
  // The names are against the alphabet, so that sorting would show.
  const files = {
    'skills/aa-contract/SKILL.md': '---\nname: aa-contract\ndescription: A test.\n---\nBody\n'
  }
  await withOpenCode(run, { config, files }, async ({ updates }) => {
    const names = await until('the command list', () => {
      const list = updates().findLast(
        (update) => update.sessionUpdate === 'available_commands_update'
      )
      const found = list?.availableCommands.map((each) => each.name) ?? []
      return found.includes('zz-contract') && found.includes('aa-contract') && found
    })
    const compact = names.indexOf('compact')
    expect(compact >= 0, 'no compact command', names)
    expect(names.indexOf('zz-contract') < compact, 'a command is after compact', names)
    expect(names.indexOf('aa-contract') > compact, 'a skill is before compact', names)
  })
}

/** An answer that waits for its gate. */
function held(words) {
  const { opened, open } = gate()
  const step = async () => {
    await opened
    return say(words)
  }
  return { step, open }
}

async function earlyEnd(run) {
  const first = held('after-cancel')
  const second = held('after-close')
  const answer = script([first.step, second.step], say('resumed'))
  await withOpenCode(
    run,
    { config, answer },
    async ({ client, model, open, prompt, said, sessionId }) => {
      // The model holds its answer, so a reply means that nobody waited.
      const { stopReason } = await endsEarly(
        prompt('/zz-contract one'),
        'the command waited for its output'
      )
      expect(stopReason === 'end_turn', 'the command did not end well', stopReason)
      expect(said() === '', 'output came before the reply', said())
      const work = await until('the command to reach the model', () => model.requests[0])

      client.notify('session/cancel', { sessionId })
      // An interrupt would take a moment to reach the model.
      await client.request('session/list', { cwd: open.cwd })
      await sleep(500)
      expect(!work.aborted, 'session/cancel stopped the command')
      first.open()
      await until('the output after session/cancel', () => said().includes('after-cancel'))

      await endsEarly(prompt('/zz-contract two'), 'the next command waited for its output')
      const more = await until('the next command to reach the model', () =>
        model.requests.find((request) => request.last.includes('EXPANDED[two]'))
      )
      await client.request('session/close', { sessionId })
      await until('session/close to interrupt the command', () => more.aborted)
      second.open()

      // Troupe goes on in the same session after it stopped work this way.
      await client.request('session/resume', { ...open, sessionId })
      const next = await prompt('AGAIN')
      expect(next.stopReason === 'end_turn', 'the resumed session failed', next)
    }
  )
}

async function assistantOnly(run) {
  const hidden = (words) => ({
    type: 'text',
    text: words,
    annotations: { audience: ['assistant'] }
  })
  await withOpenCode(run, { config }, async ({ model, prompt }) => {
    await prompt(hidden('LEADING-CONTEXT'), '/zz-contract ARG', hidden('TRAILING-CONTEXT'))
    const work = await until('the command to reach the model', () => model.requests[0])
    const expanded = work.messages.find((message) => message.text.includes('EXPANDED['))
    expect(expanded, 'the command did not run', work.all)
    expect(expanded.text.trim() === 'EXPANDED[ARG]', 'context is in the arguments', expanded.text)
    for (const words of ['LEADING-CONTEXT', 'TRAILING-CONTEXT']) {
      expect(work.all.includes(words), `${words} did not reach the model`, work.all)
    }
  })
}

async function goal(run) {
  const { step } = held('never')
  await withOpenCode(run, { answer: () => step() }, async ({ prompt, updates }) => {
    const goals = () =>
      updates()
        .filter((update) => update._meta && GOAL in update._meta)
        .map((update) => update._meta[GOAL])
    await prompt('/goal Ship the contract')
    const active = await until('an active goal', () => goals()[0])
    expect(active.objective === 'Ship the contract', 'the objective differs', active)
    expect(active.status === 'active', 'the goal is not active', active)
    expect(
      Number.isInteger(active.rounds) && Number.isInteger(active.maxRounds),
      'the goal has no rounds',
      active
    )
    await prompt('/goal pause')
    await until('a paused goal', () => goals().some((each) => each?.status === 'paused'))
    await prompt('/goal clear')
    await until('the goal to clear', () => goals().at(-1) === null)
  })
}

export const commandCases = [
  { name: 'available commands list commands, then compact, then skills', check: order },
  { name: 'a slash command ends early and only session/close stops it', check: earlyEnd },
  { name: 'assistant-only text is not part of command arguments', check: assistantOnly },
  { name: '_meta["opencode/goal"] reports the goal state', check: goal }
]
