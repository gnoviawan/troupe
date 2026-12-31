/**
 * Runs random searches and replacements in the real CodeMirror and writes what they find, the
 * text and the selection, for `apps/rune/crates/editor/tests/codemirror.rs`.
 *
 *   bun tools/parity/depth/find-random.ts <seed> <cases> apps/rune/crates/editor/tests/fixtures/codemirror-find.jsonl
 *
 * Left out is what CodeMirror gets wrong: see `isWrong` and `isBlind`.
 */

import { writeFileSync } from 'node:fs'
import { points, randomFrom } from './codemirror-random'

const [seedArg, casesArg, target] = process.argv.slice(2)
if (!target) {
  console.error('usage: find-random.ts <seed> <cases> <out.jsonl>')
  process.exit(2)
}

const search = await import('@codemirror/search')
const { EditorState, findClusterBreak } = await import('@codemirror/state')
const { EditorView } = await import('@codemirror/view')
const { below, pick } = randomFrom(Number(seedArg))

const TEXT = [
  ...['a', 'A', 'b', 'ab', 'aa', '_', ' ', '.', '$', '\n', '\t', '\\n', '\\', '(', ')', '1', 'E'],
  ...['é', 'e\u0301', 'ß', 'İ', 'ﬁ', 'fi', '中', '👍🏽']
]
const REGEX = [
  ...[
    'a',
    'b',
    'A',
    '.',
    '\\w',
    '\\W',
    '\\s',
    '\\b',
    '^',
    '$',
    'a*',
    'a+',
    'a?',
    'a+?',
    '[ab]',
    '[^a]'
  ],
  ...[
    '(a)',
    '(a|b)',
    '(a)?',
    '(?:b)',
    '(?=b)',
    '(?<=a)',
    '\\1',
    '\\n',
    '\\t',
    '\\d',
    '\\.',
    'é',
    '中',
    '('
  ],
  ...['\\S+', '.*', '\\u0061', '\\x61']
]
const REPLACE = [
  '',
  'x',
  'yy',
  '$1',
  '$&',
  '$$',
  '$2',
  '$',
  '$0',
  '$10',
  '\\n',
  '\\r',
  '\\r\\n',
  '\\t',
  '\\\\',
  '\\',
  '中'
]
const KEYS = {
  next: search.findNext,
  previous: search.findPrevious,
  replace: search.replaceNext,
  all: search.replaceAll
}
type Spec = {
  search: string
  replace: string
  caseSensitive: boolean
  wholeWord: boolean
  regexp: boolean
}

const parts = (from: readonly string[], least: number, most: number): string =>
  Array.from({ length: least + below(most - least + 1) }, () => pick(from)).join('')

/** An expression that can match a line break gets a text that starts at the caret. */
const overLines = (query: Spec): boolean => query.regexp && /\\[sWDnr]|\[\^/.test(query.search)

/** Whole words over lines: it stops at the first match that is none. */
const isWrong = (query: Spec): boolean => query.wholeWord && overLines(query)

/** From the caret on it doesn't see what stands before it, which these ask for. */
const isBlind = (query: Spec): boolean =>
  query.wholeWord || (overLines(query) && /\\b|\^|\$|\?<=/.test(query.search))

function randomCase(): string | null {
  const regexp = below(2) === 0
  const doc = parts(TEXT, 0, 13)
  const query: Spec = {
    search: parts(regexp ? REGEX : TEXT, 1, 3),
    replace: parts(REPLACE, 0, 2),
    caseSensitive: below(2) === 0,
    wholeWord: below(3) === 0,
    regexp
  }
  if (isWrong(query)) return null
  const spec = new search.SearchQuery(query)
  const places = [0]
  while (places[places.length - 1] < doc.length) {
    places.push(findClusterBreak(doc, places[places.length - 1]))
  }
  const anchor = pick(places)
  const selection = { anchor, head: below(2) === 0 ? anchor : pick(places) }
  const view = new EditorView({
    parent: document.body,
    state: EditorState.create({ doc, extensions: search.search() })
  })
  search.openSearchPanel(view)
  view.dispatch({ effects: search.setSearchQuery.of(spec), selection })

  const found: number[][] = []
  const steps: object[] = []
  if (spec.valid) {
    const cursor = spec.getCursor(view.state)
    for (let step = cursor.next(); !step.done; step = cursor.next()) {
      const { from, to } = step.value
      if (from < to) found.push([points(doc, from), points(doc, to)])
    }
    for (let left = 1 + below(4); left > 0; left--) {
      const key = isBlind(query) ? 'all' : pick(Object.keys(KEYS) as (keyof typeof KEYS)[])
      KEYS[key](view)
      const text = view.state.doc.toString()
      // It writes "undefined" for a group that has no match.
      if (text.includes('undefined')) break
      const { main } = view.state.selection
      steps.push({ key, text, selection: [points(text, main.anchor), points(text, main.head)] })
    }
  }
  view.destroy()
  const at = [points(doc, selection.anchor), points(doc, selection.head)]
  return JSON.stringify({ doc, query, valid: spec.valid, selection: at, found, steps })
}

const cases: string[] = []
while (cases.length < Number(casesArg)) {
  const next = randomCase()
  if (next) cases.push(next)
}
writeFileSync(target, `${cases.join('\n')}\n`)
console.log(`${target}: ${cases.length} cases`)
process.exit(0)
