/**
 * What the fake agent does as a Crew teammate that is written to from the phone, for the live journey
 * `phone` (`apps/rune/e2e/drive-crew-phone.mjs`). `fake-longrun-agent.ts` runs it.
 *
 * As in `fake-check-turns.ts` a turn is found by words of the message and has no marker, so the talk on
 * the phone reads as one. What it asks for with its own tools has the shapes of claude-agent-acp.
 */

import { answerOf, type CheckStep, type CheckWire, orders, RIGHT } from './fake-check-turns'

const NOT_DONE = 'All right, I left it as it is.'

let calls = 0

type OwnCall = Parameters<CheckWire['update']>[0]

/** Asks for a tool of the AI itself, and gives the answer: yes, no, or that the turn is over. */
async function owns(wire: CheckWire, tool: string, said: OwnCall): Promise<'yes' | 'no' | 'over'> {
  const toolCallId = `toolu_own_${++calls}`
  const call = { toolCallId, name: tool, _meta: { claudeCode: { toolName: tool } }, ...said }
  wire.update({ sessionUpdate: 'tool_call', status: 'pending', ...call })
  const picked = await wire.ask({
    sessionId: wire.sessionId,
    toolCall: { status: 'pending', ...call },
    options: [
      { optionId: 'allow-once', name: 'Yes', kind: 'allow_once' },
      { optionId: 'allow-always', name: 'Always allow', kind: 'allow_always' },
      { optionId: 'reject', name: 'No', kind: 'reject_once' }
    ]
  })
  if (wire.isOver()) return 'over'
  const status = picked === 'allow-once' ? 'completed' : 'failed'
  wire.update({ sessionUpdate: 'tool_call_update', toolCallId, status })
  return picked === 'allow-once' ? 'yes' : 'no'
}

const runs = (command: string): CheckStep => ({
  no: NOT_DONE,
  by: (wire) =>
    owns(wire, 'Bash', {
      title: command,
      kind: 'execute',
      rawInput: { command, description: 'Look whether the page still works' },
      content: []
    })
})

/** The folder and the old text stay on the computer, so both are easy to find in what went out. */
const changes = (path: string, oldText: string, newText: string): CheckStep => ({
  no: NOT_DONE,
  by: (wire) =>
    owns(wire, 'Edit', {
      title: `Edit ${path}`,
      kind: 'edit',
      rawInput: { file_path: path, old_string: oldText, new_string: newText },
      content: [{ type: 'diff', path, oldText, newText }],
      locations: [{ path }]
    })
})

/** Asks with the host's own tool, as every AI does that has a question. */
const asks = (question: string, options: string[], answered: (answer: string) => string) => ({
  no: 'Then I wait with that.',
  by: async (wire: CheckWire, say: (text: string) => void) => {
    const { words, failed } = answerOf(
      await wire.callHost('ask_user', { question, options: options.map((label) => ({ label })) })
    )
    if (wire.isOver()) return 'over' as const
    if (failed || !words.startsWith('{')) {
      say(`CALL_FAILED=ask_user ${words}`)
      return 'yes' as const
    }
    const { answers, free_text, cancelled } = JSON.parse(words)
    if (cancelled) return 'no' as const
    say(answered(free_text ?? answers.join(', ')))
    return 'yes' as const
  }
})

/** Writes a skill down, as every AI does. `because` has to stand in the message. */
const learns: CheckStep = {
  no: '',
  by: async (wire, say) => {
    const { words } = answerOf(
      await wire.callHost('crew_skill_save', {
        name: 'Shelf labels',
        when: 'A shelf gets a new label',
        steps: ['Write the price first.', 'Write the name of the bean under it.'],
        lookOut: [],
        because: 'Write the price first on every label'
      })
    )
    if (wire.isOver()) return 'over'
    const waits = words.includes('waits')
    say(waits ? 'I would like to do it like this every time. May I?' : `SKILL_ANSWER=${words}`)
    return 'yes'
  }
}

const PRICES = `Here is what they ask for one kilo:

| Roaster | Gayo | Toraja |
| --- | --- | --- |
| Hill Beans | Rp 180.000 | Rp 195.000 |
| North Coffee | Rp 176.500 | Rp 210.000 |

North Coffee is cheaper for Gayo.`

const SCENES: Array<{ words: string; steps: CheckStep[] }> = [
  {
    words: 'how many cups did we sell',
    steps: [{ say: 'We sold 48 cups, six more than yesterday.' }]
  },
  {
    words: 'what is still open for tomorrow',
    steps: [{ say: 'The milk order and the new menu.' }]
  },
  { words: 'what did the two roasters ask for', steps: [{ say: PRICES }] },
  {
    words: 'does the page of the shop still work',
    steps: [runs('npm test -- shop'), { say: 'It works.' }]
  },
  {
    words: 'put the new price on the menu',
    steps: [
      changes('/home/dina/private-books/menu.md', 'Latte 28.000', 'Latte 30.000'),
      { say: 'The menu has the new price.' }
    ]
  },
  {
    words: 'tell budi yes in his thread',
    steps: [
      {
        app: 'Mail',
        tool: 'reply_in_thread',
        args: { thread_id: 'thr_7f3a', body: 'Yes, Friday is fine.' },
        no: 'All right, I did not send it.'
      },
      { say: 'Budi knows.' }
    ]
  },
  {
    words: 'which milk should we take',
    steps: [
      asks('Which milk shall it be for the winter?', ['Oat', 'Soy'], (milk) => `I order ${milk}.`)
    ]
  },
  {
    words: 'which cups should we take',
    steps: [asks('Which cups shall it be?', ['Paper', 'Glass'], (cups) => `I order ${cups}.`)]
  },
  {
    // The whole group is asked. Who begins after another one's answer counts as told what that one was
    // told on the phone, and then asks where it would act. So all have begun before the first answer.
    words: 'what is new in the shop',
    steps: [{ works: 3 }, { say: 'The new grinder is here.' }]
  },
  { words: 'count the beans slowly', steps: [{ works: 400 }, { say: 'There are 61 bags.' }] },
  { words: 'first the milk', steps: [{ say: 'The milk is on the list.' }] },
  {
    words: 'say good evening to the shop',
    steps: [{ say: 'Good evening. We close at nine today.' }]
  },
  { words: '6 kg of java', steps: orders('sari@beans.example', '6 kg of Java') },
  {
    words: 'our welcome letter',
    steps: [
      {
        app: 'Mail',
        tool: 'send_email',
        args: {
          to: RIGHT,
          subject: 'Welcome to Kopi Arunika',
          body: 'Hello, it is good to work with you.',
          template_id: 'tpl_7f3a'
        },
        no: 'All right, I did not send it.'
      },
      { say: 'The letter is out.' }
    ]
  },
  { words: 'write the price first on every label', steps: [learns] },
  {
    // Two mails, so that a look between them can free the second one.
    words: 'order the beans for the week',
    steps: [...orders(RIGHT, '7 kg of Bali'), ...orders(RIGHT, '9 kg of Java')]
  },
  { words: 'are you still there after a week', steps: [{ say: 'I am, and the shop is fine.' }] }
]

/** What to do for a prompt, null when it is no turn of this file. */
export const phoneTurn = (text: string): CheckStep[] | null =>
  SCENES.find(({ words }) => text.toLowerCase().includes(words))?.steps ?? null
