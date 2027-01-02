// What Troupe relies on in a turn: steering, slash commands, commands in the
// background and subagents.
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import {
  atLeast,
  capabilitiesWith,
  expect,
  staysOpen,
  text,
  until,
  withAdapter
} from './harness.mjs'
import { call, gate, say } from './model.mjs'

/** The first adapter that sends the output of a command in the background. */
const BACKGROUND_OUTPUT_SINCE = '0.119.2'

const said = (updates) =>
  updates
    .filter((update) => update.sessionUpdate === 'agent_message_chunk')
    .map((update) => update.content?.text ?? '')
    .join('')

async function idleSteer(run) {
  await withAdapter(run, {}, async ({ client, hello, model, prompt, sessionId }) => {
    expect(hello._meta?.steering?.supported === true, 'steering is not offered', hello._meta)
    const reply = await client.request('_session/steering', {
      sessionId,
      prompt: [text('STEERED')],
      _meta: { steering: { idleBehavior: 'promptRequired' } }
    })
    expect(reply.outcome === 'promptRequired', 'the outcome is not promptRequired', reply)
    // A turn that the steer started would be in the conversation of the next.
    await prompt(sessionId, 'next')
    const seen = model.requests.map((request) => request.all)
    expect(
      seen.some((all) => all.includes('next')),
      'the next prompt did not arrive'
    )
    expect(!seen.some((all) => all.includes('STEERED')), 'the steer started a turn')
  })
}

async function slashCommand(run) {
  const files = { 'commands/contract.md': '---\ndescription: A test.\n---\nEXPANDED-COMMAND\n' }
  await withAdapter(run, { files }, async ({ model, prompt, sessionId }) => {
    await prompt(sessionId, 'Some context before the command.', '/contract')
    const seen = model.requests.map((request) => request.last)
    expect(
      seen.some((last) => last.includes('EXPANDED-COMMAND')),
      'the command did not run',
      seen.map((last) => last.slice(-500))
    )
  })
}

/** The terminal of one tool call, as a client puts it together. */
function terminalOf(updates, id) {
  const terminal = { shown: '', events: [] }
  for (const update of updates) {
    if (update.toolCallId !== id) continue
    const meta = update._meta ?? {}
    if (meta.terminal_info) terminal.announced = true
    if (meta.terminal_output) {
      terminal.shown = meta.terminal_output.data
      terminal.events.push({ kind: 'terminal_output', ...meta.terminal_output })
    }
    if (meta.terminal_output_delta) {
      terminal.shown += meta.terminal_output_delta.data
      terminal.events.push({ kind: 'terminal_output_delta', ...meta.terminal_output_delta })
    }
    if (meta.terminal_exit) {
      terminal.exit = meta.terminal_exit
      terminal.events.push({ kind: 'terminal_exit', ...meta.terminal_exit })
    }
    if (update.status) terminal.status = update.status
  }
  return terminal
}

async function backgroundCommand(run) {
  const id = 'toolu_background'
  const streams = atLeast(run.install.version, BACKGROUND_OUTPUT_SINCE)
  // The command goes on only when the case lets it, and ends by itself at last.
  const waitFor = (file) => `for i in $(seq 600); do [ -e ${file} ] && break; sleep 0.1; done`
  const command = `echo first-line; ${waitFor('go-on')}; echo second-line; ${waitFor('finish')}`
  const setup = {
    capabilities: capabilitiesWith((capabilities) => {
      capabilities._meta.terminal_output_delta = true
    }),
    answer: ({ last, result }) =>
      !result && last.includes('START')
        ? call(id, 'Bash', { command, description: 'Prints two lines', run_in_background: true })
        : say('started')
  }
  return withAdapter(run, setup, async ({ place, prompt, sessionId, updatesOf }) => {
    const terminal = () => terminalOf(updatesOf(sessionId), id)
    const release = (file) => writeFileSync(join(place.project, file), '')
    await prompt(sessionId, 'START')
    const begun = terminal()
    // The host knows a command in the background by these three.
    expect(begun.announced, 'no terminal_info', begun)
    expect(begun.status === 'completed' && !begun.exit, 'the command is not left running', begun)
    if (streams) {
      await until('the first line while the command runs', () =>
        terminal().shown.includes('first-line')
      )
      release('go-on')
      await until('the second line while the command runs', () =>
        terminal().shown.includes('second-line')
      )
    } else release('go-on')
    release('finish')
    await until('terminal_exit', () => terminal().exit)
    const ended = terminal()
    expect(ended.events.at(-1).kind === 'terminal_exit', 'output came after terminal_exit', ended)
    expect(
      ended.events.every((event) => event.terminal_id === id),
      'an event names another terminal',
      ended
    )
    if (!streams)
      return `output is sent from ${BACKGROUND_OUTPUT_SINCE} on; only the exit is checked`
    const carried = (kind, words) =>
      ended.events.some((event) => event.kind === kind && event.data?.includes(words))
    expect(carried('terminal_output', 'first-line'), 'no terminal_output has the output', ended)
    expect(
      carried('terminal_output_delta', 'second-line'),
      'no terminal_output_delta has the later output',
      ended
    )
    expect(
      ended.shown.includes('first-line') && ended.shown.includes('second-line'),
      'the terminal lost output',
      ended
    )
  })
}

const CHILD_PROMPT = 'CHILD-TASK please'

/** A parent that starts a child in the background, whose answer is held back. */
function family(capabilities) {
  const child = gate()
  const answer = async ({ all, last, result, tools }) => {
    if (result?.tool_use_id === 'toolu_launch') return say('parent-is-done')
    if (last.includes('LAUNCH')) {
      const tool = tools.includes('Agent') ? 'Agent' : 'Task'
      return call('toolu_launch', tool, {
        subagent_type: 'general-purpose',
        description: 'Help',
        prompt: CHILD_PROMPT,
        run_in_background: true
      })
    }
    if (!all.includes('LAUNCH') && all.includes(CHILD_PROMPT)) {
      await child.opened
      return say('child-is-done')
    }
    return say('followup')
  }
  return { child, setup: { capabilities, answer } }
}

const stateOf = (update) => update.state?.state

async function subagentSessions(run) {
  const { child, setup } = family(
    capabilitiesWith((capabilities) => {
      capabilities.subagents = {}
    })
  )
  await withAdapter(run, setup, async ({ client, prompt, sessionId, updatesOf }) => {
    // The child cannot end before this, so an answer means that nobody waited.
    const { stopReason } = await prompt(sessionId, 'LAUNCH')
    expect(stopReason === 'end_turn', 'the parent turn did not end well', stopReason)
    const reports = () =>
      updatesOf(sessionId).filter((update) => update.sessionUpdate === 'subagent_update')
    const announced = await until('a subagent_update', () => reports()[0])
    const childId = announced.sessionId
    expect(childId && childId !== sessionId, 'the child has no session of its own', announced)
    const message = await until('a session_message from parent to child', () =>
      client.updates
        .map(({ update }) => update)
        .find(
          (update) =>
            update.sessionUpdate === 'session_message' &&
            update.senderSessionId === sessionId &&
            update.recipientSessionId === childId
        )
    )
    expect(
      message.content?.some((block) => block.type === 'text' && block.text.includes(CHILD_PROMPT)),
      'the session_message does not carry the prompt',
      message
    )
    const state = () => reports().map(stateOf).filter(Boolean).at(-1)
    expect(state() === 'running', 'the child is not running after the parent turn', reports())
    child.open()
    await until('the end of the child', () => state() === 'idle')
  })
}

async function noSubagentSessions(run) {
  const { child, setup } = family(
    capabilitiesWith((capabilities) => {
      delete capabilities.subagents
    })
  )
  await withAdapter(run, setup, async ({ prompt, sessionId, updatesOf }) => {
    const turn = prompt(sessionId, 'LAUNCH')
    turn.catch(() => {})
    await until('the answer of the parent', () =>
      said(updatesOf(sessionId)).includes('parent-is-done')
    )
    expect(await staysOpen(turn, 2000), 'the turn ended while its child ran')
    child.open()
    const { stopReason } = await turn
    expect(stopReason === 'end_turn', 'the turn did not end well', stopReason)
  })
}

export const turnCases = [
  {
    name: 'an idle steer with idleBehavior "promptRequired" gets promptRequired',
    check: idleSteer
  },
  { name: 'a slash command runs as the last text block', check: slashCommand },
  {
    name: 'a background command sends its output and ends with terminal_exit',
    check: backgroundCommand
  },
  {
    name: 'with subagents the parent turn ends early and a session_message has the prompt',
    check: subagentSessions
  },
  { name: 'without subagents the turn waits for its child', check: noSubagentSessions }
]
