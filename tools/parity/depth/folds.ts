/**
 * Writes the folds that the real CodeMirror offers in files, for
 * `apps/rune/crates/editor/src/fold/recorded_tests.rs`.
 *
 *   bun tools/parity/depth/folds.ts <out.jsonl> <file>...
 *
 * A fold is the line it starts on and the line it ends on, from 0.
 */

import { readFileSync, writeFileSync } from 'node:fs'
import { css } from '@codemirror/lang-css'
import { html } from '@codemirror/lang-html'
import { javascript } from '@codemirror/lang-javascript'
import { json } from '@codemirror/lang-json'
import { markdown } from '@codemirror/lang-markdown'
import { python } from '@codemirror/lang-python'
import { rust } from '@codemirror/lang-rust'
import { yaml } from '@codemirror/lang-yaml'
import { ensureSyntaxTree, foldable, type LanguageSupport } from '@codemirror/language'
import { EditorState } from '@codemirror/state'

/** As `use-codemirror.ts` picks them. */
const LANGUAGES: Record<string, () => LanguageSupport> = {
  ts: () => javascript({ typescript: true, jsx: true }),
  tsx: () => javascript({ typescript: true, jsx: true }),
  js: () => javascript({ jsx: true }),
  jsx: () => javascript({ jsx: true }),
  json,
  css,
  html: () => html(),
  md: () => markdown(),
  py: python,
  rs: rust,
  yml: yaml,
  yaml
}

const [target, ...files] = process.argv.slice(2)
if (!target || !files.length) {
  console.error('usage: folds.ts <out.jsonl> <file>...')
  process.exit(2)
}

const rows = files.map((file) => {
  const doc = readFileSync(file, 'utf8')
  const extension = file.slice(file.lastIndexOf('.') + 1)
  const language = LANGUAGES[extension]
  if (!language) throw new Error(`${file}: no language for .${extension}`)
  const parsed = EditorState.create({ doc, extensions: language() })
  ensureSyntaxTree(parsed, doc.length, 60_000)
  // A tree that is parsed on demand counts from the next state on.
  const state = parsed.update({ selection: { anchor: 0 } }).state
  const folds: number[][] = []
  for (let n = 1; n <= state.doc.lines; n++) {
    const line = state.doc.line(n)
    const fold = foldable(state, line.from, line.to)
    if (fold) folds.push([n - 1, state.doc.lineAt(fold.to).number - 1])
  }
  return JSON.stringify({ name: `file.${extension}`, doc, folds })
})
writeFileSync(target, `${rows.join('\n')}\n`)
console.log(`${target}: ${rows.length} files`)
