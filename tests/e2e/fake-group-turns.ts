/**
 * What the fake agent does as a Crew teammate when a message to its group names nobody. The host has
 * everyone hear such a message and tells each to answer or to pass, so this decides as a real agent
 * has to: by its own role and what the host said. `fake-longrun-agent.ts` runs it.
 *
 * Markers in the person's message, which count only for somebody who may pass:
 * - `[FITS:<words>,<words>]` is for each teammate whose ROLE.md has one of those words, in small or
 *   capital letters. Who it fits answers as the other markers say, everybody else passes. Without it
 *   the one who leads answers, so a message that has no marker brings one answer.
 * - `[PASS_AFTER:<seconds>]` is how long a teammate reads before it passes (1).
 * - `[ANSWER_AFTER:<seconds>]` is how long one reads before it answers (0).
 * - `[SLOW:<words>=<seconds>]` is that time for whose role has the words.
 * - `[REACTS:<emoji>]` has who it fits put that emoji on the message before it reads on.
 * - `[ONLY_REACTS:<emoji>]` is the same, and then it ends without a word.
 * - `[LEAVES:<file>]` has who it fits write that file in its own folder and end without a word.
 * - `[LEAVES_AND_PASSES:<file>]` is the same, and then it passes.
 */

import { hostBlocks } from './fake-crew-turns'

/** How a teammate puts `emoji` on the message it was told. */
export const reactsWith = (emoji: string): string => `<react ${emoji}/>`

/** How a teammate passes, in two pieces, so that a part of the word is on its way for a moment. */
export const PASS = ['<pa', 'ss/>'] as const

/** What a teammate says to `[CARD]`. Its button sends words that the fake agent answers at once. */
export const CARD = `Two stories are left.

\`\`\`openui
root = Card([Title("Stories for Saturday", "sm"), Select($many, ["One picture", "Three pictures"], "How many"), Button("Start on this", @ToAssistant("[REPLY:60] Start on the first story"))])
$many = "One picture"
\`\`\`
`

const HEARS = 'The message below names nobody.'
const STEPS_IN = 'Everyone in the group could answer the message below, and nobody did.'

/** How the host asked: everybody hears it, or this one has to answer because nobody did. */
export function heardAs(whole: string): { hears: boolean; stepsIn: boolean } {
  const told = hostBlocks(whole).join('\n')
  return { hears: told.includes(HEARS), stepsIn: told.includes(STEPS_IN) }
}

export interface Choice {
  /** What it does once it has read the message. `quits` ends without a word. */
  end: 'answers' | 'passes' | 'quits'
  /** How long it reads first. */
  seconds: number
  /** The emoji it puts on the message before it reads on. */
  reacts?: string
  /** A file it writes before that. */
  file?: string
}

/** `text` is what a person sees of the prompt, `whole` has what the host added, `role` is ROLE.md. */
export function choiceOf(text: string, whole: string, role: string): Choice | null {
  if (!heardAs(whole).hears) return null
  const isIn = (words: string): boolean => role.toLowerCase().includes(words.trim().toLowerCase())
  const fits = /\[FITS:([^\]]+)\]/.exec(text)?.[1].split(',')
  const answers = fits
    ? fits.some(isIn)
    : hostBlocks(whole).some((block) => block.includes('You lead the group'))
  const marker = answers ? /\[ANSWER_AFTER:(\d+)\]/ : /\[PASS_AFTER:(\d+)\]/
  const slow = /\[SLOW:([^\]=]+)=(\d+)\]/.exec(text)
  const seconds = answers && slow && isIn(slow[1]) ? slow[2] : marker.exec(text)?.[1]
  const reacts = answers ? /\[(ONLY_)?REACTS:([^\]]+)\]/.exec(text) : null
  const leaves = answers ? /\[LEAVES(_AND_PASSES)?:([^\]]+)\]/.exec(text) : null
  const quits = (leaves && !leaves[1]) || reacts?.[1]
  return {
    end: quits ? 'quits' : leaves || !answers ? 'passes' : 'answers',
    seconds: seconds ? Number(seconds) : answers ? 0 : 1,
    reacts: reacts?.[2],
    file: leaves?.[2]
  }
}
