// What Troupe relies on in a turn: steering, rejected requests, questions and
// compaction.
import { begin, capabilitiesWith, expect, pick, text, until, withOpenCode } from './harness.mjs'
import { call, gate, say, script } from './model.mjs'

async function steering(run) {
  const held = gate()
  const answer = script([
    async () => {
      await held.opened
      // A tool call keeps the turn going, so that the steer has a next step.
      return call('shell', { command: 'true' })
    }
  ])
  await withOpenCode(run, { answer }, async ({ client, model, prompt, sessionId }) => {
    const steer = (words) =>
      client.request('_session/steering', { sessionId, prompt: [text(words)] })
    const idle = await steer('IDLE-STEER')
    expect(idle.outcome === 'promptRequired', 'an idle steer did not get promptRequired', idle)

    const turn = begin(prompt('START'))
    await until('the turn to reach the model', () => model.requests.length > 0)
    const busy = await steer('BUSY-STEER')
    expect(busy.outcome === 'injected', 'a steer in a turn did not get injected', busy)
    held.open()
    const { stopReason } = await turn
    expect(stopReason === 'end_turn', 'the turn did not end well', stopReason)
    await until('the steer to reach the model', () =>
      model.requests.some((request) => request.all.includes('BUSY-STEER'))
    )
    expect(
      !model.requests.some((request) => request.all.includes('IDLE-STEER')),
      'the idle steer was kept'
    )
  })
}

async function reject(run) {
  const setup = {
    config: { permissions: [{ action: 'shell', resource: '*', effect: 'ask' }] },
    answer: script([call('shell', { command: 'true' })], say('went-on')),
    permit: (params) => pick(params, 'reject_once')
  }
  await withOpenCode(run, setup, async ({ client, prompt, said }) => {
    const { stopReason } = await prompt('START')
    expect(client.asked.length === 1, 'OpenCode did not ask once', client.asked)
    expect(stopReason === 'cancelled', 'a reject did not cancel the turn', stopReason)
    expect(!said().includes('went-on'), 'the turn went on')
  })
}

const question = () =>
  call('question', {
    questions: [
      {
        question: 'Which one?',
        header: 'Choice',
        options: [{ label: 'First', description: 'The first one' }]
      }
    ]
  })

/** Runs a turn with one question and gives how it ended. */
function askQuestion(run, setup, check) {
  const answer = script([question()], say('went-on'))
  return withOpenCode(run, { ...setup, answer }, async ({ client, model, prompt, said }) => {
    const { stopReason } = await prompt('START')
    check({
      stopReason,
      asked: client.asked.map(({ method }) => method),
      wentOn: said().includes('went-on'),
      result: model.requests[1]?.result
    })
  })
}

const dismiss = (run) =>
  askQuestion(run, { elicit: () => ({ action: 'cancel' }) }, (end) => {
    expect(end.asked.join() === 'elicitation/create', 'OpenCode did not ask once', end)
    expect(end.stopReason === 'cancelled' && !end.wentOn, 'a dismissal did not cancel', end)
  })

const emptyAccept = (run) =>
  askQuestion(run, { elicit: () => ({ action: 'accept', content: {} }) }, (end) => {
    expect(end.asked.join() === 'elicitation/create', 'OpenCode did not ask once', end)
    expect(end.stopReason === 'end_turn' && end.wentOn, 'an empty accept stopped the turn', end)
    expect(end.result !== undefined, 'the model got no tool result', end)
  })

const noElicitation = (run) =>
  askQuestion(
    run,
    {
      capabilities: capabilitiesWith((capabilities) => {
        delete capabilities.elicitation
      })
    },
    (end) => {
      expect(end.asked.length === 0, 'OpenCode asked without the capability', end)
      expect(end.stopReason === 'end_turn' && end.wentOn, 'the turn stopped', end)
      expect(end.result !== undefined, 'the model got no tool result', end)
    }
  )

const compactions = (updates) =>
  updates.filter((update) => update.sessionUpdate === 'compaction_update')

async function compaction(run) {
  let compacting = false
  const answer = ({ last }) => {
    if (!compacting) return say('fine')
    // OpenCode accepts only a summary under one of the headings that it asks for.
    const heading = last.split('\n').find((line) => line.startsWith('## ')) ?? '## Objective'
    return say(`${heading}\n- THE-SUMMARY`)
  }
  await withOpenCode(run, { answer }, async ({ prompt, updates }) => {
    await prompt('Something to remember.')
    compacting = true
    const { stopReason } = await prompt('/compact')
    expect(stopReason === 'end_turn', '/compact did not end well', stopReason)
    const [begun, ended] = compactions(updates())
    expect(
      begun?.status === 'in_progress' && begun.compactionId,
      'no start',
      compactions(updates())
    )
    expect(
      ended?.status === 'completed' && ended.compactionId === begun.compactionId,
      'no end of the same compaction',
      compactions(updates())
    )
    expect(
      ended.summary?.some((block) => block.type === 'text' && block.text.includes('THE-SUMMARY')),
      'the summary is missing',
      ended
    )
  })
}

async function failedCompaction(run) {
  await withOpenCode(run, {}, async ({ prompt, updates }) => {
    // An empty session has nothing to compact.
    const { stopReason } = await prompt('/compact')
    const ended = compactions(updates()).at(-1)
    expect(ended?.status === 'failed', 'no failed compaction_update', compactions(updates()))
    expect(typeof ended.error === 'string' && ended.error, 'the failure has no error', ended)
    // The update is the only report, so Troupe has to read it.
    expect(stopReason === 'end_turn', '/compact did not end with end_turn', stopReason)
  })
}

export const turnCases = [
  { name: 'a steer is injected in a turn and gets promptRequired when idle', check: steering },
  { name: 'a rejected permission ends the turn cancelled', check: reject },
  { name: 'a dismissed question ends the turn cancelled', check: dismiss },
  { name: 'an empty accept of a question continues the turn', check: emptyAccept },
  { name: 'without elicitation a question continues the turn', check: noElicitation },
  { name: 'compaction updates carry the summary', check: compaction },
  { name: 'a failed /compact is reported as a failed compaction', check: failedCompaction }
]
