#!/usr/bin/env node
// Checks that apps/rune pins one Rune rev: every Rune git dependency in the workspace's,
// a member crate's (`apps/rune/crates/*`, such as `rune-notify`) and a vendored crate's
// (`apps/rune/vendor/*`) Cargo.toml, every Rune `[patch]` entry, and
// `apps/rune/rune.pin` must all be the same 40-character commit. Prints each disagreement
// and exits 1 when they differ.
// `node scripts/rune/check-pin.mjs [--root DIR]` (default root: the repo).

import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const PIN_FILE = 'apps/rune/rune.pin'
export const WORKSPACE_TOML = 'apps/rune/Cargo.toml'
export const CRATE_DIRS = ['apps/rune/crates', 'apps/rune/vendor']

const REV = /rev\s*=\s*"([0-9a-f]{40})"/
const GIT = /git\s*=\s*"([^"]+)"/
const TABLE = /^\[\s*([^\]]+?)\s*\]/
const ENTRY = /^([A-Za-z0-9_-]+)\s*=/
const RUNE_GIT = /github\.com\/anomalyco\/rune(?:\.git)?\/?$/i

// Every `{ ... rev = "..." }` dependency entry in the TOML text, tagged with the
// table it sits under. Dep lines in this repo are single-line; a `rev` inside a
// comment never reaches here because comments are stripped first.
export function entries(toml) {
  const out = []
  let table = ''
  for (const raw of toml.split('\n')) {
    const line = raw.replace(/#.*$/, '').trim()
    if (!line) continue
    const header = line.match(TABLE)
    if (header) {
      table = header[1].trim()
      continue
    }
    const name = line.match(ENTRY)
    const rev = line.match(REV)
    const git = line.match(GIT)
    if (name && rev) out.push({ table, name: name[1], rev: rev[1], git: git ? git[1] : null })
  }
  return out
}

// The disagreements between a workspace Cargo.toml and the pinned rev.
export function check(toml, pin) {
  const errors = checkMember(toml, pin, WORKSPACE_TOML)
  const rune = entries(toml).filter((e) => e.name === 'rune' && e.table.endsWith('dependencies'))
  if (rune.length === 0) errors.push('no `rune` dependency with a rev found')
  // `rune` itself follows the pin from a fork too, which checkMember leaves out.
  for (const e of rune) {
    if (e.rev !== pin && !RUNE_GIT.test(e.git ?? ''))
      errors.push(`[${e.table}] rune rev ${e.rev} != rune.pin ${pin}`)
  }
  return errors
}

// The disagreements between one member crate's Cargo.toml and the pinned rev:
// any dependency or `[patch]` entry taken from the Rune repository at another rev.
// A Rune git dependency without a full 40-character `rev` (a short rev, a
// branch or a tag) is a disagreement too.
//
// Each dependency's `git` and `rev` are collected before they are checked, so
// every way TOML can spell them is read: an inline table
// (`name = { git = "...", rev = "..." }`), a dependency subtable
// (`[dependencies.name]` with `git` and `rev` lines), dotted keys
// (`name.git = "..."`), and bare, single- or double-quoted keys and strings.
const KEY_PART = /\s*(?:"((?:[^"\\]|\\.)*)"|'([^']*)'|([A-Za-z0-9_-]+))\s*/y
const STRING = /\s*(?:"((?:[^"\\]|\\.)*)"|'([^']*)')\s*/y
const ESCAPES = { b: '\b', t: '\t', n: '\n', f: '\f', r: '\r', '"': '"', '\\': '\\' }

// A TOML basic string's body with its escapes decoded (`\\u0069` is `i`).
function decodeBasic(body) {
  return body.replace(/\\(?:u([0-9A-Fa-f]{4})|U([0-9A-Fa-f]{8})|(.))/g, (_, u4, u8, c) =>
    u4 || u8 ? String.fromCodePoint(Number.parseInt(u4 ?? u8, 16)) : (ESCAPES[c] ?? c)
  )
}

// A dotted TOML key at `pos` in `text`, as [parts, end] or null.
function readKey(text, pos) {
  const parts = []
  for (;;) {
    KEY_PART.lastIndex = pos
    const m = KEY_PART.exec(text)
    if (!m) return null
    parts.push(m[1] !== undefined ? decodeBasic(m[1]) : (m[2] ?? m[3]))
    pos = KEY_PART.lastIndex
    if (text[pos] !== '.') return [parts, pos]
    pos += 1
  }
}

// A string value at `pos`, as [value, end] or null.
function readString(text, pos) {
  STRING.lastIndex = pos
  const m = STRING.exec(text)
  return m ? [m[1] !== undefined ? decodeBasic(m[1]) : m[2], STRING.lastIndex] : null
}

// The `key = value` pairs of one line: [[keyParts, value]], where a value is a
// string, an inline table's pairs flattened under the key, or skipped.
function pairs(text) {
  const out = []
  let pos = 0
  const read = (prefix, stop) => {
    while (pos < text.length) {
      while (/[\s,]/.test(text[pos] ?? '')) pos++
      if (pos >= text.length || text[pos] === stop) return
      const key = readKey(text, pos)
      if (!key || text[key[1]] !== '=') return
      pos = key[1] + 1
      const parts = [...prefix, ...key[0]]
      while (text[pos] === ' ' || text[pos] === '\t') pos++
      if (text[pos] === '{') {
        pos++
        read(parts, '}')
        pos++
        continue
      }
      const str = readString(text, pos)
      if (str) {
        out.push([parts, str[0]])
        pos = str[1]
        continue
      }
      // Not a string or inline table (a number, bool or array): skip to the next pair.
      let depth = 0
      while (pos < text.length) {
        const c = text[pos]
        if (c === '[' || c === '{') depth++
        else if (c === ']' || c === '}') {
          if (depth === 0) break
          depth--
        } else if (c === ',' && depth === 0) break
        pos++
      }
    }
  }
  read([], null)
  return out
}

// The parts of a `[table]` header, with quoted parts unquoted.
function headerParts(header) {
  const key = readKey(header, 0)
  return key && key[1] === header.length ? key[0] : [header]
}

export function checkMember(toml, pin, label) {
  const deps = new Map() // "table\0name" -> { table, name, git, rev }
  const set = (table, name, field, value) => {
    const id = `${table}\0${name}`
    if (!deps.has(id)) deps.set(id, { table, name, git: undefined, rev: undefined })
    deps.get(id)[field] = value
  }
  let table = []
  for (const raw of toml.split('\n')) {
    const line = raw.replace(/(^|\s)#.*$/, '').trim()
    if (!line) continue
    const header = line.match(TABLE)
    if (header) {
      table = headerParts(header[1].trim())
      continue
    }
    for (const [parts, value] of pairs(line)) {
      const full = [...table, ...parts]
      // `[patch.<registry or URL>]` holds dependencies just as `[dependencies]` does.
      const at = full[0] === 'patch' ? 1 : full.findLastIndex((p) => /dependencies$/.test(p))
      if (at < 0 || full.length !== at + 3) continue
      const field = full[at + 2]
      if (field === 'git' || field === 'rev')
        set(full.slice(0, at + 1).join('.'), full[at + 1], field, value)
    }
  }
  const errors = []
  for (const { table: t, name, git, rev } of deps.values()) {
    if (git === undefined || !RUNE_GIT.test(git)) continue
    if (rev === undefined)
      errors.push(`${label} [${t}] ${name} has no rev; pin it to rune.pin ${pin}`)
    else if (rev !== pin) errors.push(`${label} [${t}] ${name} rev ${rev} != rune.pin ${pin}`)
  }
  return errors
}

// Every member and vendored crate manifest under `root`, as [relative path, text].
function crateTomls(root) {
  return CRATE_DIRS.filter((dir) => existsSync(join(root, dir))).flatMap((dir) =>
    readdirSync(join(root, dir), { withFileTypes: true })
      .map((d) => `${dir}/${d.name}/Cargo.toml`)
      .filter((rel) => existsSync(join(root, rel)))
      .map((rel) => [rel, readFileSync(join(root, rel), 'utf8')])
  )
}

// Reads the workspace files under `root` and returns the process exit code.
export function run(root) {
  let toml
  let pin
  try {
    toml = readFileSync(join(root, WORKSPACE_TOML), 'utf8')
    pin = readFileSync(join(root, PIN_FILE), 'utf8').trim()
  } catch (error) {
    console.error(`check-pin: ${error.message}`)
    return 1
  }
  if (!/^[0-9a-f]{40}$/.test(pin)) {
    console.error(`check-pin: ${PIN_FILE} holds ${JSON.stringify(pin)}, not a 40-char rev`)
    return 1
  }
  const errors = check(toml, pin)
  for (const [rel, text] of crateTomls(root)) errors.push(...checkMember(text, pin, rel))
  for (const error of errors) console.error(`check-pin: ${error}`)
  if (errors.length) return 1
  console.log(`check-pin: rune pinned at ${pin} (every Rune dependency agrees)`)
  return 0
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const flag = process.argv.indexOf('--root')
  const root =
    flag > -1 ? process.argv[flag + 1] : join(dirname(fileURLToPath(import.meta.url)), '../..')
  process.exit(run(root))
}
