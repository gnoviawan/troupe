/**
 * Runs random carets, moves and deletes in the real CodeMirror and writes the text and the
 * selection after each, for `apps/rune/crates/editor/tests/codemirror.rs`.
 *
 *   bun tools/parity/depth/editor-random.ts <seed> <cases> apps/rune/crates/editor/tests/fixtures/codemirror.jsonl
 *
 * Offsets count code points, as the Rune editor's do. Moves by row are left out: jsdom has no
 * layout to measure them in.
 */

import { writeFileSync } from 'node:fs'
import { JSDOM } from 'jsdom'

const [seedArg, casesArg, target] = process.argv.slice(2)
if (!target) {
  console.error('usage: editor-random.ts <seed> <cases> <out.jsonl>')
  process.exit(2)
}

const { window } = new JSDOM('<!doctype html><body></body>', { pretendToBeVisual: true })
for (const name of [
  'document',
  'MutationObserver',
  'Node',
  'HTMLElement',
  'Window',
  'getComputedStyle',
  'requestAnimationFrame',
  'cancelAnimationFrame'
]) {
  Object.defineProperty(globalThis, name, { value: window[name], configurable: true })
}
Object.defineProperty(globalThis, 'window', { value: window, configurable: true })

const commands = await import('@codemirror/commands')
const { EditorState, findClusterBreak } = await import('@codemirror/state')
const { EditorView } = await import('@codemirror/view')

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

const PARTS = [
  ...['a', 'foo', 'bar_1', ' ', ' ', '  ', '    ', '\t', '\n', '\n', '{', ')', '.', '=>', ';'],
  ...['中', 'é', 'e\u0301', '👍🏽', '👨‍👩‍👧', '❤️', '🇮🇩', '🇮🇩🇳🇱', '1️⃣']
]
const KEYS = {
  Backspace: commands.deleteCharBackward,
  Delete: commands.deleteCharForward,
  DeleteWordBackward: commands.deleteGroupBackward,
  DeleteWordForward: commands.deleteGroupForward,
  Left: commands.cursorCharLeft,
  Right: commands.cursorCharRight,
  WordLeft: commands.cursorGroupLeft,
  WordRight: commands.cursorGroupRight,
  SelectLeft: commands.selectCharLeft,
  SelectRight: commands.selectCharRight,
  SelectWordLeft: commands.selectGroupLeft,
  SelectWordRight: commands.selectGroupRight
}

function characterStarts(text: string): number[] {
  const starts = [0]
  while (starts[starts.length - 1] < text.length) {
    starts.push(findClusterBreak(text, starts[starts.length - 1]))
  }
  return starts
}

const points = (text: string, at: number): number => [...text.slice(0, at)].length

function randomCase(): string {
  const doc = Array.from({ length: 1 + below(12) }, () => pick(PARTS)).join('')
  const starts = characterStarts(doc)
  const anchor = pick(starts)
  const head = below(3) === 0 ? pick(starts) : anchor
  const view = new EditorView({
    parent: document.body,
    state: EditorState.create({
      doc,
      selection: { anchor, head },
      extensions: EditorView.lineWrapping
    })
  })
  const steps = Array.from({ length: 1 + below(5) }, () => {
    const key = pick(Object.keys(KEYS) as (keyof typeof KEYS)[])
    KEYS[key](view)
    const text = view.state.doc.toString()
    const { main } = view.state.selection
    return { key, text, selection: [points(text, main.anchor), points(text, main.head)] }
  })
  view.destroy()
  return JSON.stringify({ doc, selection: [points(doc, anchor), points(doc, head)], steps })
}

const cases = Array.from({ length: Number(casesArg) }, randomCase)
writeFileSync(target, `${cases.join('\n')}\n`)
console.log(`${target}: ${cases.length} cases`)
process.exit(0)
