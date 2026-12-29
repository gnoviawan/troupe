/**
 * What the fake agent does as a Crew teammate with a job it goes on with, and with its skills. Each
 * turn is one call of a host tool and what the teammate says after it; `fake-longrun-agent.ts` runs
 * it. Nothing here is kept between two turns: a round finds the job and how far it is in the block
 * the host wrote for it, as a real agent has to after a new session or with another AI.
 *
 * Markers in a person's message (its header lists them with the others):
 * - `[JOB:<name>]` ends the answer with part of the job done and `crew_until_done`, so an offer to
 *   go on stands under it. The rounds that follow need no marker.
 * - `[LEARN:<name>]` writes a skill down with `crew_skill_save`. The message has to hold the words
 *   in `because` for the host to save it at once.
 * - `[FOLLOW:<name>]` opens that skill with `crew_skill_read`.
 * - `[TOLD:<words>]` answers whether the host said `<words>` to this chat, see `toldOf`.
 */

type JsonValue = string | number | boolean | null | JsonValue[] | { [key: string]: JsonValue }

export interface CrewTurn {
  /** The host tool it calls. */
  tool: string
  args: { [key: string]: JsonValue }
  /** How long it works before the call. */
  seconds: number
  /** What it writes into its home folder before the call: the proofs of the parts. */
  files: Array<{ path: string; text: string }>
  say: (result: JsonValue) => string
  /** It stays at work after the call, until somebody stops it. */
  holds?: boolean
}

interface Part {
  text: string
  /** The file it is in. Without one the teammate only says that it is done. */
  file?: string
  /** What the teammate says of a part without a file. */
  word?: string
}

interface Job {
  goal: string
  /** With these words of the person it begins without a marker, and goes on without an offer. */
  asked?: string
  parts: Part[]
  /** How many parts are done in the answer that offers to go on. */
  first: number
  /** How long a round works. */
  seconds: number
  /** Why a round brings nothing new. */
  stuck?: string
  /** A round starts a sub-agent and works on until it is stopped. */
  helper?: boolean
}

const file = (text: string, path: string): Part => ({ text, file: path })

const JOBS: { [name: string]: Job } = {
  suppliers: {
    goal: 'Find five bean suppliers',
    parts: [
      file('Aceh Highland', 'suppliers/aceh-highland.md'),
      file('Toraja Utara Coop', 'suppliers/toraja-utara-coop.md'),
      file('Kintamani Growers', 'suppliers/kintamani-growers.md'),
      file('Bajawa Union', 'suppliers/bajawa-union.md'),
      file('Gayo Mountain', 'suppliers/gayo-mountain.md')
    ],
    first: 2,
    seconds: 20
  },
  reviews: {
    goal: 'Answer the open shop reviews',
    parts: [
      file('The review of Sari', 'reviews/sari.md'),
      file('The review of Andi', 'reviews/andi.md'),
      file('The review of Wulan', 'reviews/wulan.md')
    ],
    first: 1,
    seconds: 4,
    stuck: 'The shop page asks for a sign-in that I do not have.'
  },
  prices: {
    goal: 'Make the price table',
    asked: 'go on until the price table is done',
    parts: [
      file('Prices of the beans', 'prices/beans.md'),
      file('Prices of the drinks', 'prices/drinks.md'),
      { text: 'Compared with last month', word: 'I compared each price with the list of November.' }
    ],
    first: 1,
    seconds: 8
  },
  menu: {
    goal: 'Write the new menu',
    parts: [
      file('Coffee', 'menu/coffee.md'),
      file('Tea', 'menu/tea.md'),
      file('Cakes', 'menu/cakes.md')
    ],
    first: 1,
    seconds: 25
  },
  stock: {
    goal: 'Count the stock',
    parts: [
      file('Beans', 'stock/beans.md'),
      file('Cups', 'stock/cups.md'),
      file('Milk', 'stock/milk.md')
    ],
    first: 1,
    seconds: 2,
    helper: true
  }
}

interface Skill {
  name: string
  when: string
  steps: string[]
  lookOut: string[]
  /** What the person has to have written. */
  because: string
}

const SKILLS: { [name: string]: Skill } = {
  invoices: {
    name: 'Monthly invoices',
    when: 'An invoice goes out',
    steps: ['Put the total on top.', 'List what was bought, one line each.', 'Save it as a PDF.'],
    lookOut: ['The total has to be the sum of the lines.'],
    because: 'Always put the total on top'
  },
  labels: {
    name: 'Shelf labels',
    when: 'A shelf gets a new label',
    steps: ['Write the price first.', 'Write the name of the bean under it.'],
    lookOut: [],
    because: 'Write the price first on every label'
  },
  till: {
    name: 'Counting the till',
    when: 'The shop closes in the evening',
    steps: ['Count the notes.', 'Count the coins.', 'Write both down.'],
    lookOut: [],
    because: 'Count the notes before the coins'
  }
}

const JOB_MARKER = /\[JOB:([a-z]+)\]/
const LEARN_MARKER = /\[LEARN:([a-z]+)\]/
const FOLLOW_MARKER = /\[FOLLOW:([a-z]+)\]/
const TOLD_MARKER = /\[TOLD:([^\]]+)\]/
/** The host's block of a round, not the one that goes with a person's message. */
const ROUND_BLOCK =
  /<troupe-work>[^<]*?\nJob: (.+)\nRound \d+ of \d+\. Done (\d+) of \d+\.\n[\s\S]*?<\/troupe-work>/

/** Whether `result` is an answer of the host with `sign` in it, and no refusal. */
const has = (result: JsonValue, sign: string): boolean => {
  const text = JSON.stringify(result) ?? ''
  return text.includes(sign) && !text.includes('"isError":true')
}

const names = (parts: Part[]): string => parts.map((part) => part.text).join(', ')

/** The call that says how far `job` is, with its first `done` parts done. */
function report(job: Job, done: number, next: string): CrewTurn['args'] {
  return {
    goal: job.goal,
    total: job.parts.length,
    parts: job.parts.map((part, n) => ({
      text: part.text,
      done: n < done,
      ...(n < done ? { proof: part.file ?? part.word ?? '' } : {})
    })),
    next
  }
}

const proofs = (parts: Part[]): CrewTurn['files'] =>
  parts.flatMap((part) =>
    part.file ? [{ path: part.file, text: `# ${part.text}\n\nWritten for the live E2E.\n` }] : []
  )

/** The answer that ends with a part of the job and offers to go on, or does: the person `said` so. */
function offer(job: Job, said?: string): CrewTurn {
  const [done, open] = [job.parts.slice(0, job.first), job.parts.slice(job.first)]
  return {
    tool: 'crew_until_done',
    args: { ...report(job, job.first, 'go_on'), ...(said ? { user_said: said } : {}) },
    seconds: 1,
    files: proofs(done),
    say: (result) =>
      has(result, 'rounds')
        ? `${done.length} of ${job.parts.length} are done: ${names(done)}. Still open: ${names(open)}.`
        : `UNTIL_DONE_FAILED=${JSON.stringify(result)}`
  }
}

function round(job: Job, done: number, block: string): CrewTurn {
  const all = job.parts.length
  const isLastLook = block.includes('This is the last look.')
  const failed = (result: JsonValue): string => `UNTIL_DONE_FAILED=${JSON.stringify(result)}`
  if (job.helper) {
    const args = {
      agent: 'fake-second',
      task: '[DURATION:12] Count the cups.',
      workspace: 'shared'
    }
    return {
      tool: 'subagent_start',
      args,
      seconds: job.seconds,
      files: [],
      say: (result) =>
        has(result, 'subagentId')
          ? 'Somebody counts the cups for me while I count the milk.'
          : `SUBAGENT_FAILED=${JSON.stringify(result)}`,
      holds: true
    }
  }
  if (job.stuck) {
    return {
      tool: 'crew_until_done',
      args: report(job, done, 'go_on'),
      seconds: job.seconds,
      files: [],
      say: (result) => (has(result, 'rounds') ? `Nothing new. ${job.stuck}` : failed(result))
    }
  }
  const now = Math.min(isLastLook ? done : done + 1, all)
  const fresh = job.parts.slice(done, now)
  const wrote = block.includes('The user wrote in this chat since the last round.')
    ? ' You wrote in between, and I answered that first.'
    : ''
  const said =
    now < all
      ? `New: ${names(fresh)}.${wrote}`
      : `${isLastLook ? 'I looked at each once more. ' : ''}All ${all} are here: ${names(job.parts)}.${wrote}`
  return {
    tool: 'crew_until_done',
    args: report(job, now, now < all ? 'go_on' : 'done'),
    seconds: job.seconds,
    files: proofs(fresh),
    say: (result) => (has(result, 'rounds') ? said : failed(result))
  }
}

function learn(skill: Skill): CrewTurn {
  const { name, when, steps, lookOut, because } = skill
  return {
    tool: 'crew_skill_save',
    args: { name, when, steps, lookOut, because },
    seconds: 1,
    files: [],
    say: (result) => {
      if (has(result, 'waits')) return 'I would like to do it like this every time. May I?'
      if (has(result, 'saved')) return 'I do it like this from now on.'
      return `SKILL_SAVE_FAILED=${JSON.stringify(result)}`
    }
  }
}

function follow(skill: Skill): CrewTurn {
  return {
    tool: 'crew_skill_read',
    args: { skill: skill.name },
    seconds: 1,
    files: [],
    say: (result) =>
      has(result, 'Use when: ')
        ? `Done in ${skill.steps.length} steps, as you want it.`
        : `SKILL_READ_FAILED=${JSON.stringify(result)}`
  }
}

/**
 * The turn a prompt asks for. `text` is what a person sees of it, `whole` has what the host added.
 * Null when it is no turn of this file.
 */
export function crewTurn(text: string, whole: string): CrewTurn | null {
  const known = <T>(marker: RegExp, all: { [name: string]: T }): T | undefined => {
    const name = marker.exec(text)?.[1]
    return name === undefined ? undefined : all[name]
  }
  // A round before any marker: after a change of the AI its prompt repeats what was said before it,
  // with the markers in it.
  const block = ROUND_BLOCK.exec(whole)
  const job = block && Object.values(JOBS).find((one) => one.goal === block[1])
  if (block && job) return round(job, Number(block[2]), block[0])
  const began = known(JOB_MARKER, JOBS)
  if (began) return offer(began)
  const asked = Object.values(JOBS).find((one) => one.asked && text.includes(one.asked))
  if (asked) return offer(asked, asked.asked)
  const learned = known(LEARN_MARKER, SKILLS)
  if (learned) return learn(learned)
  const followed = known(FOLLOW_MARKER, SKILLS)
  return followed ? follow(followed) : null
}

const BLOCK = /<(troupe-[a-z-]+)\b[^>]*>[\s\S]*?<\/\1>/gi

/** The blocks that the host added to a prompt, which is all a chat is told besides the messages. */
export const hostBlocks = (whole: string): string[] =>
  [...whole.matchAll(BLOCK)].map((block) => block[0])

/**
 * The answer to `[TOLD:<words>]`: whether `<words>` stood in anything the host ever told this chat.
 * The newest list of skills replaces the ones before it. Null for a prompt without the marker.
 */
export function toldOf(text: string, blocks: string[]): string | null {
  const words = TOLD_MARKER.exec(text)?.[1]
  if (words === undefined) return null
  const holds = (block: string | undefined): boolean =>
    block?.toLowerCase().includes(words.toLowerCase()) ?? false
  if (!blocks.some(holds)) return `Nobody told me of “${words}” in this chat.`
  const lists = blocks.filter((block) => block.startsWith('<troupe-skills>'))
  return lists.some(holds) && !holds(lists.at(-1))
    ? `I was told of “${words}” in this chat, and it no longer counts.`
    : `I was told of “${words}” in this chat.`
}
