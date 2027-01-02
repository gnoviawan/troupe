// What Troupe relies on for subagents: the launch call, the child updates and
// the permission requests of a child.
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import {
  begin,
  CHILD,
  endsEarly,
  expect,
  metadataOf,
  pick,
  said,
  toolCall,
  toolCalls,
  until,
  withOpenCode
} from './harness.mjs'
import { byMarker, call, gate, say, script } from './model.mjs'

const INPUT = { agent: 'general', description: 'Look around', prompt: 'CHILD-TASK' }
const launch = () => call('subagent', INPUT)

async function launchCall(run) {
  const child = gate()
  const answer = byMarker({
    LAUNCH: script([launch()], say('parent-is-done')),
    'CHILD-TASK': async () => {
      await child.opened
      return say('child-is-done')
    }
  })
  await withOpenCode(run, { answer }, async ({ model, prompt, sessionId, updates }) => {
    // The child cannot end before this, so an answer means that nobody waited.
    const { stopReason } = await endsEarly(prompt('LAUNCH'), 'the parent turn waited for its child')
    expect(stopReason === 'end_turn', 'the parent turn did not end well', stopReason)
    const offered = model.requests[0].body.tools.find((tool) => tool.function.name === 'subagent')
    const required = offered?.function.parameters.required ?? []
    const launched = toolCall(updates(), 'subagent')
    for (const [key, value] of Object.entries(INPUT)) {
      expect(required.includes(key), `the tool does not require ${key}`, required)
      expect(launched.rawInput[key] === value, `rawInput.${key} differs`, launched.rawInput)
    }
    expect(launched.status === 'completed', 'the call is not completed', launched)
    const metadata = metadataOf(launched)
    expect(metadata.status === 'running', 'metadata.status is not running', metadata)
    expect(
      typeof metadata.sessionID === 'string' && metadata.sessionID !== sessionId,
      'metadata.sessionID names no child',
      metadata
    )
    child.open()
  })
}

const inner = (client) =>
  client.children.filter((each) => each.type === 'update').map((each) => each.update)
const statuses = (client) =>
  client.children.filter((each) => each.type === 'status').map((each) => each.status)

async function childUpdates(run) {
  const child = gate()
  const answer = byMarker({
    LAUNCH: script([
      launch(),
      // The parent turn stays open while the child speaks, where child text
      // would otherwise land on the parent.
      async () => {
        await child.opened
        return say('parent-is-done')
      }
    ]),
    'CHILD-TASK': script([call('read', { path: 'notes.txt' })], say('child-text'))
  })
  const setup = { answer, project: { 'notes.txt': 'notes\n' } }
  await withOpenCode(run, setup, async ({ client, prompt, said: parent, sessionId, updates }) => {
    const turn = begin(prompt('LAUNCH'))
    await until('the end of the child', () => statuses(client).includes('completed'))
    child.open()
    await turn

    const childId = metadataOf(toolCall(updates(), 'subagent')).sessionID
    for (const each of client.children) {
      expect(
        each.rootSessionId === sessionId &&
          each.parentSessionId === sessionId &&
          each.childSessionId === childId &&
          each.depth === 1 &&
          each.title === INPUT.description,
        'a child update names the wrong session',
        each
      )
    }
    const order = statuses(client).join(',')
    expect(order === 'created,running,completed', 'the statuses differ', order)
    expect(said(inner(client)) === 'child-text', 'no inner text', inner(client))
    expect(toolCall(inner(client), 'read').status === 'completed', 'no inner read', inner(client))
    expect(parent().includes('parent-is-done'), 'the parent said nothing', parent())
    expect(!parent().includes('child-text'), 'child text is on the parent', parent())
    expect(
      !toolCalls(updates()).some((each) => each.name === 'read'),
      'a child call is on the parent',
      toolCalls(updates())
    )
  })
}

async function childPermission(run) {
  const asked = gate()
  const allow = gate()
  const setup = {
    config: { permissions: [{ action: 'shell', resource: '*', effect: 'ask' }] },
    answer: byMarker({
      LAUNCH: script([
        launch(),
        // The request is open before the parent turn ends.
        async () => {
          await asked.opened
          return say('parent-is-done')
        }
      ]),
      'CHILD-TASK': script([call('shell', { command: 'touch allowed' })], say('child-is-done'))
    }),
    permit: async (params) => {
      asked.open(params)
      await allow.opened
      return pick(params, 'allow_once')
    }
  }
  await withOpenCode(run, setup, async ({ client, place, prompt, sessionId, updates }) => {
    const { stopReason } = await endsEarly(
      prompt('LAUNCH'),
      'the parent turn waited for the request of its child'
    )
    expect(stopReason === 'end_turn', 'the parent turn did not end well', stopReason)
    const request = await asked.opened
    const childId = metadataOf(toolCall(updates(), 'subagent')).sessionID
    expect(request.sessionId === sessionId, 'the request is not on the root session', request)
    const mark = request.toolCall?._meta?.[CHILD]
    expect(
      mark?.id === childId && mark.parentID === sessionId,
      'the request names no child',
      request
    )
    const file = join(place.project, 'allowed')
    expect(!existsSync(file), 'the command ran before the answer')
    allow.open()
    await until('the command that was allowed', () => existsSync(file))
    await until('the end of the child', () => statuses(client).includes('completed'))
  })
}

export const subagentCases = [
  { name: 'a subagent call completes at once with a running child', check: launchCall },
  { name: 'child updates carry the child and stay off the parent', check: childUpdates },
  { name: 'a child permission outlives the parent turn', check: childPermission }
]
