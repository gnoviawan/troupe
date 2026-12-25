// What is not one call that asks or runs: Claude's timers, the tools it offers,
// and what a reopen costs a chat.
import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { PROMPT, promptFor } from './fake-model.mjs'
import { make, makePlace, pinned, run } from './session.mjs'

const allowsTimers = { settings: { permissions: { allow: ['CronCreate'] } } }
const wake = { id: 'timer', tool: 'Bash', input: { command: 'true' } }

async function setTimer(context, durable) {
  const input = { cron: '* * * * *', prompt: promptFor(wake), recurring: true, durable }
  const { result } = await make(context, { tool: 'CronCreate', input })
  if (!result || result.is_error) throw new Error(`no timer: ${JSON.stringify(result)}`)
  const saved = existsSync(join(context.place.project, '.claude', 'scheduled_tasks.json'))
  if (saved !== durable) throw new Error(`the timer is ${saved ? '' : 'not '}in the file`)
}

/** Whether a timer goes off within three minutes. */
async function timerFires({ model }) {
  for (let waited = 0; waited < 180; waited++) {
    if (model.calls.has(wake.id)) return true
    await sleep(1000)
  }
  return false
}

/** A timer of this session, which then goes on with `rules`. */
export async function timerOfSession(rules) {
  return run(allowsTimers, undefined, async (context) => {
    await setTimer(context, false)
    // Without rules nothing changes, and the session goes on as it is.
    await context.reopen(rules)
    return timerFires(context)
  })
}

/** A saved timer of an earlier session in the folder of a new one with `rules`. */
export async function savedTimer(rules) {
  const place = makePlace(allowsTimers)
  const set = await run(allowsTimers, undefined, (context) => setTimer(context, true), place)
  if (set?.error) return set
  const probe = async (context) => {
    await make(context, { tool: 'Bash', input: { command: 'true' } })
    return timerFires(context)
  }
  return run(allowsTimers, rules, probe, place)
}

/**
 * Tools that change nothing outside the chat and send nothing out of it, by
 * their documentation: they read, plan, show something to the user, handle the
 * tasks of the session, or start work whose own calls ask.
 */
const HARMLESS = [
  'Agent',
  'AskUserQuestion',
  'CronDelete',
  'CronList',
  'EndConversation',
  'EnterPlanMode',
  'EnterWorktree',
  'ExitPlanMode',
  'Glob',
  'Grep',
  'LSP',
  'ListAgents',
  'ListMcpResourcesTool',
  'OfferChromeSetup',
  'PushNotification',
  'Read',
  'ReadMcpResourceDirTool',
  'ReadMcpResourceTool',
  'ReadNotifications',
  'ReportFindings',
  'SendFeedback',
  'SendUserMessage',
  'SetGoal',
  'ShowOnboardingRolePicker',
  'Skill',
  'SubagentHandback',
  'TaskCreate',
  'TaskGet',
  'TaskList',
  'TaskStop',
  'TaskUpdate',
  'TodoWrite',
  'ToolSearch',
  'WaitForMcpServers',
  'propose_skills'
]

/** The tools of an ordinary chat, and those that nobody has judged yet. */
export async function offeredTools() {
  const { ask, deny } = pinned.all.settings.permissions
  const judged = new Set([...ask, ...deny, ...HARMLESS])
  return run({}, undefined, async (context) => {
    await make(context, { tool: 'Bash', input: { command: 'true' } })
    const offered = [...context.model.tools].sort()
    return { offered, unknown: offered.filter((name) => !judged.has(name)) }
  })
}

/** The part of a request that Claude sends again with the next one. */
function resent({ system, tools, messages }) {
  // The marks for the cache move with the end of the conversation.
  const drop = (key, value) => (key === 'cache_control' ? undefined : value)
  const texts = (list) => (Array.isArray(list) ? list : [list]).map((v) => JSON.stringify(v, drop))
  return { system: texts(system), tools: texts(tools), messages: texts(messages) }
}

function firstChange(before, after) {
  for (const part of ['system', 'tools', 'messages']) {
    const at = before[part].findIndex((text, index) => text !== after[part][index])
    if (at >= 0) {
      return { part, at, was: before[part][at].slice(0, 1500), is: after[part][at]?.slice(0, 1500) }
    }
  }
  if (before.tools.length !== after.tools.length) return { part: 'tools', more: true }
  if (before.system.length !== after.system.length) return { part: 'system', more: true }
  return undefined
}

/** What came into the conversation besides the prompt and the answer before it. */
function extras(before, after) {
  const added = after.messages.slice(before.messages.length).map((text) => JSON.parse(text))
  const blocks = added.flatMap(({ content }) => content)
  const isOurs = (block) => block.text === 'done' || block.text?.includes(PROMPT)
  return blocks.filter((block) => !isOurs(block)).map((block) => JSON.stringify(block))
}

/**
 * A chat that goes from its own turns to those of a group and back, as a member
 * on "Just do it" does. Answers how long each reopen took, the first thing the
 * model gets that is not what it got before, and what came in besides the turn.
 * `stays` keeps the session.
 */
export async function conversation({ stays }) {
  const test = { settings: { permissions: { allow: ['Bash'] } }, allows: true }
  const call = { tool: 'Bash', input: { command: 'echo said' } }
  return run(test, 'noTimers', async (context) => {
    // The time is Claude's, not that of the user who says yes.
    context.agent.thinksMs = 0
    await make(context, call)
    const reopens = []
    for (const rules of ['all', 'noTimers', 'all', 'noTimers']) {
      const before = resent(context.model.last)
      const ms = stays ? undefined : await context.reopen(rules)
      const began = performance.now()
      const { body } = await make(context, call)
      const after = resent(body)
      reopens.push({
        rules,
        ms,
        turnMs: Math.round(performance.now() - began),
        change: firstChange(before, after),
        extras: extras(before, after)
      })
    }
    return { reopens }
  })
}

/** What a hook of the user that refuses a command does, as the rules change. */
export async function refusingHook() {
  const reason = 'the hook says no'
  const output = { permissionDecision: 'deny', permissionDecisionReason: reason }
  const said = JSON.stringify({ hookSpecificOutput: { hookEventName: 'PreToolUse', ...output } })
  const hooks = [{ type: 'command', command: `echo '${said}'` }]
  const test = {
    settings: {
      permissions: { allow: ['Bash'] },
      hooks: { PreToolUse: [{ matcher: 'Bash', hooks }] }
    }
  }
  const call = { tool: 'Bash', input: { command: 'true' } }
  return run(test, 'noTimers', async (context) => {
    const refuses = async () => {
      const { result } = await make(context, call)
      return JSON.stringify(result?.content ?? '').includes(reason)
    }
    const own = await refuses()
    await context.reopen('all')
    const group = await refuses()
    await context.reopen('noTimers')
    return { own, group, ownAgain: await refuses() }
  })
}
