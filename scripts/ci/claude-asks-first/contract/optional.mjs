// Newer parts of ACP that Troupe uses where the adapter has them. A part that
// the adapter does not support is skipped.
import { atLeast, capabilitiesWith, expect, until, withAdapter } from './harness.mjs'
import { say } from './model.mjs'

/** The adapter does not advertise these two. These versions brought them. */
const NOTICES_SINCE = '0.81.0'
const COMPACTION_SINCE = '0.78.0'

export class Skipped {
  constructor(why) {
    this.why = why
  }
}

const modeOf = (session) => session.configOptions?.find((option) => option.id === 'mode')

async function initialOptions(run) {
  return withAdapter(run, { open: false }, async ({ client, offered, open }) => {
    if (!offered.options) return new Skipped('no sessionCapabilities.options')
    const before = modeOf(await client.request('session/options', open))
    expect(before, 'session/options has no mode')
    const value = ['plan', 'acceptEdits'].find(
      (mode) => mode !== before.currentValue && before.options.some((each) => each.value === mode)
    )
    expect(value, 'no other mode to ask for', before)
    const session = await client.request('session/new', {
      ...open,
      configOptions: [{ configId: 'mode', value }]
    })
    expect(modeOf(session)?.currentValue === value, `the session did not start in ${value}`, {
      mode: modeOf(session),
      modes: session.modes
    })
  })
}

async function fork(run) {
  return withAdapter(run, {}, async ({ client, model, offered, open, prompt, sessionId }) => {
    if (!offered.fork) return new Skipped('no sessionCapabilities.fork')
    await prompt(sessionId, 'BEFORE-FORK')
    const forked = await client.request('session/fork', { ...open, sessionId })
    expect(forked.sessionId && forked.sessionId !== sessionId, 'the fork is no new session', forked)
    const conversation = async (id, words) => {
      await prompt(id, words)
      return model.requests.find((request) => request.last.includes(words))?.all ?? ''
    }
    const copy = await conversation(forked.sessionId, 'IN-FORK')
    expect(copy.includes('BEFORE-FORK'), 'the fork lacks the earlier conversation')
    const source = await conversation(sessionId, 'IN-SOURCE')
    expect(source.includes('BEFORE-FORK'), 'the source lost its conversation')
    expect(!source.includes('IN-FORK'), 'the fork changed its source')
  })
}

const withSession = (name) =>
  capabilitiesWith((capabilities) => {
    capabilities.session[name] = {}
  })

async function notices(run) {
  if (!atLeast(run.install.version, NOTICES_SINCE)) return new Skipped(`before ${NOTICES_SINCE}`)
  // An MCP server that cannot start gives a notice.
  const broken = { name: 'broken-server', command: '/bin/false', args: [], env: [] }
  const setup = { capabilities: withSession('notices'), session: { mcpServers: [broken] } }
  await withAdapter(run, setup, async ({ prompt, sessionId, updatesOf }) => {
    await prompt(sessionId, 'hello')
    const notice = await until('a notice', () =>
      updatesOf(sessionId).find(
        (update) =>
          update.sessionUpdate === 'notice' &&
          `${update.title} ${update.description ?? ''}`.includes(broken.name)
      )
    )
    expect(
      ['info', 'warning', 'error'].includes(notice.severity) && notice.title,
      'the notice has no severity or title',
      notice
    )
  })
}

async function compaction(run) {
  if (!atLeast(run.install.version, COMPACTION_SINCE)) {
    return new Skipped(`before ${COMPACTION_SINCE}`)
  }
  let compacting = false
  const summary = '<analysis>\nnone\n</analysis>\n\n<summary>\nTHE-SUMMARY\n</summary>'
  const answer = () => say(compacting ? summary : 'ok')
  // Claude may ask for the summary with or without tools.
  const setup = { capabilities: withSession('compaction'), answer, aside: answer }
  await withAdapter(run, setup, async ({ prompt, sessionId, updatesOf }) => {
    await prompt(sessionId, 'one')
    await prompt(sessionId, 'two')
    compacting = true
    await prompt(sessionId, '/compact')
    const reports = updatesOf(sessionId).filter(
      (update) => update.sessionUpdate === 'compaction_update'
    )
    const first = reports[0]
    expect(first?.compactionId && first.status === 'in_progress', 'no compaction began', reports)
    const last = reports.filter((report) => report.compactionId === first.compactionId).at(-1)
    expect(last.status === 'completed', 'the compaction did not complete', reports)
  })
}

export const optionalCases = [
  { name: 'initial configOptions apply to a new session', check: initialOptions },
  { name: 'session/fork copies a conversation into a new session', check: fork },
  { name: 'the notices capability gives notice updates', check: notices },
  { name: 'the compaction capability gives compaction_update', check: compaction }
]
