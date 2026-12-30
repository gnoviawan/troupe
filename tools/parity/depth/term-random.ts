/**
 * Feeds random terminal output and random sizes to `@xterm/headless` and writes what it holds
 * at the end of each case, for `apps/rune/crates/term/tests/random.rs`.
 *
 *   bun tools/parity/depth/term-random.ts <seed> <cases> apps/rune/crates/term/tests/fixtures/random.jsonl
 *
 * Left out, as the Rune terminal does something else there on purpose or in a detail that no
 * program relies on: a new size with text below the cursor (xterm.js moves the cursor off its
 * line and drops text), marks without a character before them, restoring a cursor that was
 * never saved, and printing with autowrap off.
 */

import { writeFileSync } from 'node:fs'
import { dump, OPTIONS, Terminal } from './term-dump'

const ESC = '\x1b'
const CSI = `${ESC}[`
const [seedArg, casesArg, target] = process.argv.slice(2)
if (!target) {
  console.error('usage: term-random.ts <seed> <cases> <out.jsonl>')
  process.exit(2)
}

let seed = Number(seedArg)
/** mulberry32: the same seed gives the same file. */
function random(): number {
  seed = (seed + 0x6d2b79f5) | 0
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed)
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296
}
const below = (n: number): number => Math.floor(random() * n)
const pick = <T>(from: readonly T[]): T => from[below(from.length)]

const WORDS = ['a', 'b', 'xyz', 'hello', ' ', '  ', '中', '文字', '🚀', 'e\u0301', '#', 'q']
const CONTROLS = ['\r\n', '\r\n', '\r\n', '\n', '\r', '\t', '\b', '\r\n\r\n']
const COLORS = ['0', '', '1', '4', '7', '31', '44', '38;5;200', '48;2;1;2;3', '4:3', '22', '39;49']
const MODES = ['?6h', '?6l', '?45h', '?45l', '?25l', '?25h', '?2004h', '?1h', '4h', '4l']
const ESCAPES = ['D', 'E', 'M', '(0', '(B', '#8', '=', '>']

function piece(): string {
  const kind = below(100)
  const number = (): string => pick(['', '0', '1', '2', '3', '9'])
  if (kind < 45) return Array.from({ length: 1 + below(6) }, () => pick(WORDS)).join('')
  if (kind < 65) return pick(CONTROLS)
  if (kind < 85)
    return `${CSI}${number()}${pick(['', `;${number()}`])}${pick([...'@ABCDEFGHJKLMPSTXZd'])}`
  if (kind < 91) return `${CSI}${pick(COLORS)}m`
  if (kind < 95) return `${CSI}${pick(MODES)}`
  if (kind < 97) return `${CSI}${number()};${number()}r`
  return ESC + pick(ESCAPES)
}

function hasTextBelowCursor(term: any): boolean {
  const buffer = term.buffer.active
  for (let y = buffer.baseY + buffer.cursorY + 1; y < buffer.length; y++) {
    if (buffer.getLine(y).translateToString(true) !== '') return true
  }
  return false
}

function randomCase(): string | undefined {
  const size = (): [number, number] => [2 + below(14), 1 + below(5)]
  const [cols, rows] = size()
  const scrollback = pick([2, 5, 100])
  const term: any = new Terminal({ ...OPTIONS, cols, rows, scrollback, logLevel: 'off' })
  try {
    const steps: (string | [number, number])[] = []
    for (let left = 4 + below(16); left > 0; left--) {
      if (below(5) === 0) {
        if (hasTextBelowCursor(term)) return undefined
        const next = size()
        term.resize(...next)
        steps.push(next)
      } else {
        const text = piece()
        term._core.writeSync(text)
        steps.push(text)
      }
    }
    return JSON.stringify({ cols, rows, scrollback, steps, want: dump(term, 0) })
  } finally {
    // Its queued clean-up would hold on to the buffers.
    term.dispose()
  }
}

const cases: string[] = []
while (cases.length < Number(casesArg)) {
  const next = randomCase()
  if (next) cases.push(next)
}
writeFileSync(target, `${cases.join('\n')}\n`)
console.log(`${target}: ${cases.length} cases`)
