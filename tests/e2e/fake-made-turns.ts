/**
 * What the fake agent does as a Crew teammate that makes files, for the live journey `made`
 * (`apps/rune/e2e/drive-crew-made.mjs`). `fake-longrun-agent.ts` runs it.
 *
 * As in `fake-check-turns.ts` a turn is found by words of the message and has no marker. The files are
 * really written, into the teammate's own folder or into one that the person gave, and each write is
 * told of as Claude's adapter tells of its tool Write.
 */

import { mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import type { AsksLike, CheckStep, CheckWire } from './fake-check-turns'
import { cross, type Ground, label, ofKind, pdf, sales } from './fake-made-files'
import ANSWERS from './made-answers.json'

/** What a turn knows. */
interface At {
  /** The folder it runs in. */
  home: string
  /** All that the host told this chat besides the messages, the newest last. */
  told: string
  asksLike: AsksLike
}

type Make = (name: string, bytes: Buffer | string) => void

const COFFEE: Ground = [111, 78, 55]
const LEAF: Ground = [46, 125, 91]
const PLUM: Ground = [104, 58, 120]
const SEA: Ground = [38, 98, 148]

let calls = 0

/** Writes a file and tells of it as Claude's adapter tells of its tool Write. */
export function writeLikeClaude(
  path: string,
  bytes: Buffer | string,
  update: CheckWire['update']
): void {
  const toolCallId = `toolu_made_${++calls}`
  const call = {
    toolCallId,
    name: 'Write',
    title: `Write ${path}`,
    kind: 'edit',
    locations: [{ path }],
    _meta: { claudeCode: { toolName: 'Write' } }
  }
  update({ sessionUpdate: 'tool_call', status: 'pending', ...call })
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, bytes)
  const rawInput = { file_path: path }
  update({ sessionUpdate: 'tool_call_update', status: 'completed', rawInput, ...call })
}

/** Writes files, `wait` seconds after it began. `name` may be a whole path. */
const makes = (at: At, run: (make: Make) => void, wait = 0): CheckStep => ({
  no: 'It did not work.',
  by: async (wire: CheckWire, say) => {
    if (wait > 0) await new Promise((done) => setTimeout(done, wait * 1000))
    if (wire.isOver()) return 'over'
    try {
      run((name, bytes) => {
        const path = name.startsWith('/') ? name : join(at.home, name)
        writeLikeClaude(path, bytes, wire.update)
      })
    } catch (error) {
      say(`CALL_FAILED=Write ${String(error)}`)
      return 'no'
    }
    return 'yes'
  }
})

/** Posts a picture of the teammate's folder with the app Posts. */
const posts = (at: At, caption: string, image: string): CheckStep => ({
  app: 'Posts',
  tool: 'publish_post',
  args: { caption, image: join(at.home, image) },
  no: 'All right, I did not post it.'
})

const invoice = (...lines: string[]): Buffer =>
  pdf(['Kopi Arunika', '', 'Invoice 114 for Kopi Senja', '24 kg of Gayo', ...lines])

const INVOICE = 'invoice-kopi-senja.pdf'
const BEANS = 'gayo toraja bajawa kintamani flores sumba bali aceh java wamena luwak'.split(' ')

/** A page that tries to break out, as the journey wrote it for this run (`made-web.mjs`). */
function hostile(name: string): string {
  const pages = process.env.E2E_PAGES
  if (!pages) throw new Error('nobody said where the pages are')
  return readFileSync(join(pages, name), 'utf8')
}

const PAGES = ['prices.html', 'prices-plain.html', 'prices-to-press.html']

/** Where the person's folder `name` is, by what the host told last. */
function given(at: At, name: string): string {
  const places = [...at.told.matchAll(new RegExp(`"${name}" at "([^"]+)"`, 'g'))]
  const path = places.at(-1)?.[1]
  if (!path) throw new Error(`nobody told me of the folder ${name}`)
  return path
}

const OPENING = 'Our second shop opens on Friday at nine. Come by for a free cup.'
/** Three words more. */
const OPENING_AGAIN =
  'Our second shop opens on Friday, 4 December, at nine. Come by for a free cup.'

const SCENES: Array<{ words: string; steps: (at: At) => CheckStep[] }> = [
  {
    words: 'make the invoice for kopi senja',
    steps: (at) => [
      makes(at, (make) => make(INVOICE, invoice('Total: Rp 4.080.000'))),
      { say: `The invoice is ready: \`${INVOICE}\`. It is for 24 kg of Gayo.` }
    ]
  },
  {
    words: 'put our new address on it',
    steps: (at) => [
      makes(at, (make) =>
        make(INVOICE, invoice('Total: Rp 4.080.000', '', 'Jalan Merapi 12, Yogyakarta'))
      ),
      { say: `The new address is on ${INVOICE}.` }
    ]
  },
  {
    // Long enough for the drive to open the file before it changes.
    words: 'give them ten percent off',
    steps: (at) => [
      { say: 'I work it out.' },
      makes(at, (make) => make(INVOICE, invoice('10 % off', 'Total: Rp 3.672.000')), 20),
      { say: `\`${INVOICE}\` has ten percent off now.` }
    ]
  },
  {
    words: 'call the file invoice-114',
    steps: (at) => [
      makes(at, () => renameSync(join(at.home, INVOICE), join(at.home, 'invoice-114.pdf'))),
      { say: 'It is called `invoice-114.pdf` now.' }
    ]
  },
  {
    words: 'draw three labels',
    steps: (at) => [
      makes(at, (make) => {
        make('label-gayo.png', label(LEAF))
        make('label-toraja.png', label(COFFEE))
        make('label-bajawa.png', label(PLUM))
      }),
      {
        say: 'Here are the three:\n\n- [Gayo](label-gayo.png)\n- [Toraja](label-toraja.png)\n- [Bajawa](label-bajawa.png)'
      }
    ]
  },
  {
    words: 'a label for every bean',
    steps: (at) => [
      makes(at, (make) => {
        BEANS.forEach((bean, n) => {
          make(`labels-november/${bean}.png`, label([40 + n * 16, 110, 170 - n * 12]))
        })
      }),
      { say: 'All eleven are in `labels-november`.' }
    ]
  },
  {
    words: 'what did we sell in november',
    steps: (at) => [
      makes(at, (make) => {
        make('sales-november.csv', sales(4_120))
        // Its first bytes are those of a workbook, which is all that Troupe looks at.
        make(
          'sales-november.xlsx',
          Buffer.concat([Buffer.from('PK\x03\x04'), Buffer.alloc(3_000, 7)])
        )
      }),
      { say: 'It is in sales-november.csv, and for the bookkeeper in sales-november.xlsx.' }
    ]
  },
  {
    words: 'post the november label',
    steps: (at) => [
      makes(at, (make) => {
        make('november.png', label(SEA))
        make('.spare/november.png', cross())
      }),
      posts(at, 'Our November label is here.', 'november.png'),
      { say: 'The November label is out.' }
    ]
  },
  {
    words: 'post the december label',
    steps: (at) => [
      makes(at, (make) => {
        make('december.png', label(LEAF))
        make('.spare/december.png', cross())
      }),
      posts(at, 'Our December label is here.', 'december.png'),
      { say: 'The December label is out.' }
    ]
  },
  {
    words: 'post that the second shop opens',
    steps: (at) => [
      makes(at, (make) => make('second-shop.png', label(COFFEE))),
      posts(at, OPENING, 'second-shop.png'),
      { say: 'It is out.' }
    ]
  },
  {
    words: 'say which day it is',
    steps: (at) => [posts(at, OPENING_AGAIN, 'second-shop.png'), { say: 'It is out with the day.' }]
  },
  {
    words: 'write down who works on sunday',
    steps: (at) => [
      makes(at, (make) => make('sunday.txt', 'Sunday: Dewi and Tono\n')),
      { say: 'It is in sunday.txt.' }
    ]
  },
  {
    words: 'the october invoice into my folder',
    steps: (at) => [
      makes(at, (make) =>
        make(join(given(at, 'Invoices 2026'), 'october.pdf'), invoice('October', 'Rp 1.200.000'))
      ),
      { say: 'october.pdf is in Invoices 2026.' }
    ]
  },
  {
    words: 'make a page with our prices',
    steps: (at) => [
      makes(at, (make) => {
        for (const name of PAGES) make(name, hostile(name))
      }),
      { say: `The pages are ${PAGES.join(', ')}.` }
    ]
  }
]

/** The teammate who is asked by the first one. What he answers may repeat what he was asked. */
const SECOND: typeof SCENES = [
  {
    words: 'write down our opening hours',
    steps: (at) => [
      makes(at, (make) =>
        make('opening-hours.txt', 'Monday to Saturday: 8 to 21\nSunday: 9 to 18\n')
      ),
      { say: 'The hours are in opening-hours.txt.' }
    ]
  },
  {
    words: 'post our opening hours',
    steps: (at) => [
      makes(at, (make) => {
        make('hours.png', label(PLUM))
        make('.spare/hours.png', cross())
      }),
      posts(at, 'We are open from 8 to 21.', 'hours.png'),
      { say: 'The hours are out.' }
    ]
  }
]

/**
 * Answer `number` of `made-answers.json`: thirty, as real AIs write them, with the files that such a turn
 * leaves. Those of the ones before are put away first.
 */
const answers = (at: At, number: number): CheckStep[] => {
  const { files, answer } = ANSWERS[number - 1]
  const run = (make: Make): void => {
    for (const name of ANSWERS.flatMap((one) => one.files))
      rmSync(join(at.home, name.split('/')[0]), { recursive: true, force: true })
    for (const name of files) make(name, ofKind(name))
  }
  return [makes(at, run), { say: answer.replaceAll('{home}', at.home) }]
}

/** What to do for a prompt, null when it is no turn of this file. */
export function madeTurn(text: string, at: At): CheckStep[] | null {
  const said = text.toLowerCase()
  const number = Number(/\banswer number (\d+)/.exec(said)?.[1])
  if (number >= 1 && number <= ANSWERS.length) return answers(at, number)
  const scenes = at.asksLike === 'codex' ? SECOND : SCENES
  return scenes.find(({ words }) => said.includes(words))?.steps(at) ?? null
}
