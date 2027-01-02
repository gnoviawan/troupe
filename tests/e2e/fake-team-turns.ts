/**
 * What the fake agent does as a Crew teammate that suggests a team, for a live journey.
 * `fake-longrun-agent.ts` runs it.
 */

const TEAM_MARKER = /\[TEAM:([^\]:]+)(?::([^\]:]+))?\]/
/** What the transcript shows for the press of the user. */
const PRESSED = 'I set up the team you suggested.'
const TEAM_BLOCK = /<troupe-team>([\s\S]*?)<\/troupe-team>/
/** One who was hired: `- "Scout" (scout), Price research`. */
const HIRED = /^- "([^"]+)" \([^)]+\), /gm

type JsonValue = string | number | boolean | null | JsonValue[] | { [key: string]: JsonValue }

/** The people a test can name have work that reads as somebody's. Everybody else has this one's. */
const PRICES = {
  title: 'Price research',
  role: 'Read the prices of five coffee shops every morning. Write them into one table, newest day first. Say which price moved and by how much. Ask before you write to a shop.',
  why: 'You ask for the prices of other shops every morning.',
  apps: ['Google Sheets']
}
const WORK: Record<string, typeof PRICES> = {
  Penny: {
    title: 'Writes the offers',
    role: 'Write one offer a week from what Scout found. Keep it under 80 words and use the tone of the shop. Ask before anything is sent.',
    why: 'The offers go out late because nobody writes them.',
    apps: []
  }
}

/**
 * The input of the host's tool for `[TEAM:<name>,<name>]`, or with a group for them that the member leads,
 * `[TEAM:<name>,<name>:<group>]`. Null for a prompt without the marker.
 */
export function teamTurn(text: string): { [key: string]: JsonValue } | null {
  const found = TEAM_MARKER.exec(text)
  if (!found) return null
  const names = found[1].split(',').map((name) => name.trim())
  const people = names.map((name) => ({ name, ...(WORK[name] ?? PRICES) }))
  const name = found[2]?.trim()
  if (!name) return { people }
  const brief = 'Know what the other shops ask, and answer it with our own offer.'
  return { people, group: { name, brief, members: [...names, 'me'], lead: 'me' } }
}

/** What the member says under the card, or the refusal of the host for a test to read. */
export function teamSays(result: unknown): string {
  const said = JSON.stringify(result)
  return said.includes('proposalId')
    ? 'Here is the team I would put on this. Change what you like.'
    : `TEAM_FAILED=${said}`
}

/** The answer in the turn after the user's yes. Null for every other prompt. */
export function afterTheYes(text: string, whole: string): string | null {
  const made = TEAM_BLOCK.exec(whole)?.[1]
  if (!made || !text.includes(PRESSED)) return null
  const names = [...made.matchAll(HIRED)].map((hired) => hired[1])
  return names.length > 0
    ? `${names.join(' and ')} can start. I will tell you what they find.`
    : 'The group is there. I will use it for this from now on.'
}
