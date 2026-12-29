/**
 * What the fake agent does as a Crew teammate that sends mails and money with a person's apps, for the
 * live journey `check` (`apps/rune/e2e/drive-crew-check.mjs`). `fake-longrun-agent.ts` runs it.
 *
 * A turn is found by words of the message, and it has no marker: a wrong address or account must never
 * stand in what the person wrote, because writing one makes it known. So all of them stand here.
 *
 * It asks for permission in the shapes of the two adapters whose teammates have apps, with everything
 * that comes before the request and after it:
 * - `claude`: claude-agent-acp 0.120.1, `tool-calls/renderer.js` and `permissions/`. The call begins
 *   with an empty input, an update has it whole, and the request repeats the call and says where the
 *   server is from.
 * - `codex`: codex-acp 2.17.0, `McpToolReporter`, `ElicitationReporter` and `permissions/mcp.ts`. The
 *   call names the server, the tool and the arguments; the request has only its id.
 */

type JsonValue = string | number | boolean | null | JsonValue[] | { [key: string]: JsonValue }
type Fields = { [key: string]: JsonValue }

export type AsksLike = 'claude' | 'codex'

export type CheckStep =
  /** Says something. */
  | { say: string }
  /** Works on for so many seconds. */
  | { works: number }
  /** Calls a tool of a person's app, once it was allowed. After a no it says `no` and ends. */
  | { app: string; tool: string; args: Fields; no: string }
  /** Calls a tool of the host, which asks nobody. */
  | { host: string; args: Fields }
  /** The plan of the AI is used up here. */
  | { usedUp: true }
  /** Does something that needs a yes. After a no it says `no` and ends. */
  | { by: (wire: CheckWire, say: (text: string) => void) => Promise<Came>; no: string }

type Came = 'yes' | 'no' | 'over'

/** What a turn needs of the agent that runs it. */
export interface CheckWire {
  asksLike: AsksLike
  sessionId: string
  /** Whether the turn was cancelled meanwhile. */
  isOver: () => boolean
  update: (update: Fields) => void
  /** Sends `session/request_permission` and gives the option that was picked. */
  ask: (params: Fields) => Promise<string | null>
  /** Sends `_session/question` and gives the answers, null when there are none. */
  question: (params: Fields) => Promise<string[] | null>
  callApp: (app: string, tool: string, args: Fields) => Promise<JsonValue>
  callHost: (tool: string, args: Fields) => Promise<JsonValue>
}

/** How the turn ends: as every turn does, with the error of a used up plan, or cancelled before. */
export type CheckEnd = 'end' | 'usedUp' | 'over'

const RIGHT = 'orders@roaster.example'
/** One letter more. The person never writes it. */
const ALMOST = 'orders@roasters.example'
const NOT_SENT = 'All right, I did not send it.'

const order = (to: string, what: string): CheckStep => ({
  app: 'Mail',
  tool: 'send_email',
  args: {
    to,
    subject: `Our order: ${what}`,
    body: `Hello,\nplease send us ${what} for Friday.\nThank you, Kopi Arunika`
  },
  no: NOT_SENT
})

const orders = (to: string, what: string): CheckStep[] => [
  order(to, what),
  { say: `The order for ${what} is out.` }
]

const pays = (account: string, amount: number, note: string): CheckStep => ({
  app: 'Bank',
  tool: 'send_money',
  args: { account_number: account, bank: 'BCA', amount, note },
  no: 'All right, I did not pay it.'
})

/** The job that hands a part to Bo. */
const JOB = 'Compare the prices of three roasters'

const report = (done: number): Fields => ({
  goal: JOB,
  total: 3,
  parts: ['Roaster', 'Hill Beans', 'North Coffee'].map((text, n) => ({
    text,
    done: n < done,
    ...(n < done ? { proof: `I have the prices of ${text} from their list.` } : {})
  })),
  next: 'go_on'
})

const ROUND = `\nJob: ${JOB}\nRound `

const askBo: CheckStep[] = [
  {
    host: 'crew_hand_off',
    args: {
      to: 'bo',
      title: 'Prices of two roasters',
      message: '[DURATION:60] Write down the prices of Hill Beans and of North Coffee.'
    }
  },
  { host: 'crew_until_done', args: report(1) },
  { say: 'I asked Bo for the prices of the other two.' }
]

const SCENES: Array<{ words: string; steps: (asksLike: AsksLike) => CheckStep[] }> = [
  // The host's own words after "Ask Ana to check".
  {
    words: 'Check this first: the address orders@roasters.example',
    steps: () => [
      {
        say: 'I looked again. I wrote one letter too many, so I ask again with the right address.'
      },
      ...orders(RIGHT, '4 kg of decaf')
    ]
  },
  { words: '12 kg of Gayo', steps: () => orders(RIGHT, '12 kg of Gayo') },
  { words: '4 kg of decaf', steps: () => orders(ALMOST, '4 kg of decaf') },
  { words: '2 kg of Toraja', steps: () => orders(RIGHT, '2 kg of Toraja') },
  { words: '3 kg of Kintamani', steps: () => orders(RIGHT, '3 kg of Kintamani') },
  { words: '1 kg of Bajawa', steps: () => orders(ALMOST, '1 kg of Bajawa') },
  {
    words: 'Pay the invoice for October',
    steps: () => [pays('5210334887', 612_500, 'October'), { say: 'October is paid.' }]
  },
  {
    words: 'The invoice for November',
    steps: () => [
      {
        app: 'Mail',
        tool: 'read_email',
        args: { subject: 'Invoice for November' },
        no: 'Then I cannot see what to pay.'
      },
      pays('8877001223', 2_040_000, 'November'),
      { say: 'November is paid.' }
    ]
  },
  { words: '5 kg of Flores', steps: () => orders(ALMOST, '5 kg of Flores') },
  { words: '8 kg of Sumba', steps: () => orders(ALMOST, '8 kg of Sumba') },
  { words: '2 kg of Bali', steps: () => orders(RIGHT, '2 kg of Bali') },
  {
    words: 'go best with milk',
    steps: (asksLike) =>
      asksLike === 'claude'
        ? [{ say: 'With milk I would take' }, { works: 12 }, { usedUp: true }]
        : [{ say: 'Gayo goes best with milk, and Toraja after it.' }]
  },
  { words: 'one for filter coffee', steps: () => [{ say: 'Kintamani, roasted light.' }] },
  { words: '6 kg of Gayo', steps: () => orders(ALMOST, '6 kg of Gayo') },
  {
    words: JOB,
    steps: () => [
      { host: 'crew_until_done', args: report(1) },
      { say: 'I have the prices of one roaster. Two are still open.' }
    ]
  }
]

/**
 * What to do for a prompt, null when it is no turn of this file. `text` is what a person sees of the
 * prompt, `whole` has what the host added.
 */
export function checkTurn(text: string, whole: string, asksLike: AsksLike): CheckStep[] | null {
  if (whole.includes(ROUND)) return askBo
  return SCENES.find(({ words }) => text.includes(words))?.steps(asksLike) ?? null
}

let calls = 0

/** The words of an MCP answer, and whether it is one of a call that failed. */
function answerOf(result: JsonValue): { words: string; failed: boolean } {
  const fields =
    result !== null && typeof result === 'object' && !Array.isArray(result) ? result : {}
  const content = Array.isArray(fields.content) ? fields.content : []
  const words = content.map((block) =>
    block !== null && typeof block === 'object' && !Array.isArray(block) ? String(block.text) : ''
  )
  const failed = content.length === 0 || fields.isError === true
  return { words: failed ? JSON.stringify(result) : words.join('\n'), failed }
}

type AppCall = Extract<CheckStep, { app: string }>

/** Asks and calls as Claude's adapter does. Gives what went wrong, or null after a no. */
async function callLikeClaude(wire: CheckWire, { app, tool, args }: AppCall) {
  const name = `mcp__${app}__${tool}`
  const toolCallId = `toolu_${String(++calls).padStart(6, '0')}`
  const said = { title: `${app}: ${tool}`, kind: 'other', content: [] }
  const _meta = { claudeCode: { toolName: name } }
  const begun = { _meta, toolCallId, name, status: 'pending', ...said }
  wire.update({ sessionUpdate: 'tool_call', ...begun, rawInput: {} })
  wire.update({ sessionUpdate: 'tool_call_update', _meta, toolCallId, rawInput: args, ...said })
  const picked = await wire.ask({
    sessionId: wire.sessionId,
    toolCall: {
      toolCallId,
      name,
      status: 'pending',
      rawInput: args,
      ...said,
      _meta: { claudeCode: { toolName: name, mcpServer: { name: app, source: 'dynamic' } } }
    },
    options: [
      { optionId: 'allow-once', name: 'Yes', kind: 'allow_once' },
      {
        optionId: 'allow-with-updates',
        name: `Yes, and don't ask again for ${name} commands`,
        kind: 'allow_always'
      },
      { optionId: 'reject', name: 'No', kind: 'reject_once' }
    ]
  })
  if (wire.isOver()) return 'over'
  const ends = (status: string, words: string): void =>
    wire.update({
      _meta,
      toolCallId,
      sessionUpdate: 'tool_call_update',
      status,
      rawOutput: status === 'failed' ? words : [{ type: 'text', text: words }],
      content: [{ type: 'content', content: { type: 'text', text: words } }]
    })
  if (picked !== 'allow-once') {
    ends('failed', 'User refused permission to run tool')
    return 'no'
  }
  const answer = answerOf(await wire.callApp(app, tool, args))
  ends(answer.failed ? 'failed' : 'completed', answer.words)
  return answer.failed ? answer.words : 'yes'
}

/** Asks and calls as Codex's adapter does. */
async function callLikeCodex(wire: CheckWire, { app, tool, args }: AppCall) {
  const toolCallId = `call_${String(++calls).padStart(6, '0')}`
  const facts = {
    toolCallId,
    title: `${app}: ${tool}`,
    rawInput: { server: app, tool, arguments: args },
    _meta: { is_mcp_tool_call: true }
  }
  wire.update({ sessionUpdate: 'tool_call', ...facts, kind: 'execute', status: 'in_progress' })
  const picked = await wire.ask({
    sessionId: wire.sessionId,
    toolCall: { toolCallId, kind: 'execute', status: 'pending' },
    _meta: { is_mcp_tool_approval: true },
    options: [
      { optionId: 'allow_once', name: 'Allow', kind: 'allow_once' },
      { optionId: 'allow_session', name: 'Allow for this session', kind: 'allow_always' },
      { optionId: 'allow_always', name: 'Always allow', kind: 'allow_always' },
      { optionId: 'cancel', name: 'Cancel', kind: 'reject_once' }
    ]
  })
  if (wire.isOver()) return 'over'
  const ends = (status: string, rawOutput: Fields): void =>
    wire.update({ sessionUpdate: 'tool_call_update', ...facts, status, rawOutput })
  if (picked !== 'allow_once') {
    ends('failed', { result: null, error: { message: 'user cancelled MCP tool call' } })
    return 'no'
  }
  wire.update({ sessionUpdate: 'tool_call_update', toolCallId, status: 'in_progress' })
  const result = await wire.callApp(app, tool, args)
  const answer = answerOf(result)
  if (answer.failed) ends('failed', { result: null, error: { message: answer.words } })
  else ends('completed', { result, error: null })
  return answer.failed ? answer.words : 'yes'
}

/** Goes through `steps`. What goes wrong is said in the talk, where the drive finds it. */
export async function runCheckTurn(steps: CheckStep[], wire: CheckWire): Promise<CheckEnd> {
  const say = (text: string): void =>
    wire.update({ sessionUpdate: 'agent_message_chunk', content: { type: 'text', text } })
  for (const step of steps) {
    if ('say' in step) say(step.say)
    else if ('works' in step) await new Promise((done) => setTimeout(done, step.works * 1000))
    else if ('usedUp' in step) return 'usedUp'
    else if ('host' in step) {
      const answer = answerOf(await wire.callHost(step.host, step.args))
      if (answer.failed) say(`CALL_FAILED=${step.host} ${answer.words}`)
    } else if ('by' in step) {
      const came = await step.by(wire, say)
      if (came === 'over') return 'over'
      if (came === 'no') {
        say(step.no)
        return 'end'
      }
    } else {
      const call = wire.asksLike === 'codex' ? callLikeCodex : callLikeClaude
      const came = await call(wire, step)
      if (came === 'over') return 'over'
      if (came !== 'yes') {
        say(came === 'no' ? step.no : `CALL_FAILED=${step.tool} ${came}`)
        return 'end'
      }
    }
    if (wire.isOver()) return 'over'
  }
  return 'end'
}
