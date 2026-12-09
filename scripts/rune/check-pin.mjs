#!/usr/bin/env node
// Checks that apps/rune pins one Rune rev: the `rune` dependency's rev, every
// [patch.crates-io] entry's rev, every Rune git dependency in a member crate's
// Cargo.toml (`apps/rune/crates/*/Cargo.toml`, such as `rune-notify`) and
// `apps/rune/rune.pin` must all be the same 40-character commit. Prints each disagreement and exits 1 when they differ.
// `node scripts/rune/check-pin.mjs [--root DIR]` (default root: the repo).

import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const PIN_FILE = 'apps/rune/rune.pin'
export const WORKSPACE_TOML = 'apps/rune/Cargo.toml'
export const MEMBERS_DIR = 'apps/rune/crates'
export const EXPECTED_PATCHES = [
  'winit',
  'sctk-adwaita',
  'parley_engine',
  'wgpu-hal',
  'accesskit_windows',
  'accesskit_macos',
  'naga',
  'accesskit_atspi_common',
  'accesskit_unix'
]

const REV = /rev\s*=\s*"([0-9a-f]{40})"/
const GIT = /git\s*=\s*"([^"]+)"/
const TABLE = /^\[\s*([^\]]+?)\s*\]/
const ENTRY = /^([A-Za-z0-9_-]+)\s*=/
const RUNE_GIT = /github\.com\/anomalyco\/rune(?:\.git)?$/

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
  const errors = []
  const all = entries(toml)
  const rune = all.filter((e) => e.name === 'rune' && e.table.endsWith('dependencies'))
  if (rune.length === 0) errors.push('no `rune` dependency with a rev found')
  for (const e of rune) {
    if (e.rev !== pin) errors.push(`[${e.table}] rune rev ${e.rev} != rune.pin ${pin}`)
  }
  const patches = all.filter((e) => e.table === 'patch.crates-io')
  for (const name of EXPECTED_PATCHES) {
    const entry = patches.find((p) => p.name === name)
    if (!entry) errors.push(`missing [patch.crates-io] entry ${name}`)
  }
  for (const p of patches) {
    const isRunePatch = EXPECTED_PATCHES.includes(p.name) || p.git === null || RUNE_GIT.test(p.git)
    if (isRunePatch && p.rev !== pin) {
      errors.push(`[patch.crates-io] ${p.name} rev ${p.rev} != rune.pin ${pin}`)
    }
  }
  return errors
}

// The disagreements between one member crate's Cargo.toml and the pinned rev:
// any dependency taken from the Rune repository at another rev.
// A Rune git dependency without a full 40-character `rev` (a short rev, a
// branch or a tag) is a disagreement too. Both dependency forms are read: an
// inline table (`name = { git = "...", rev = "..." }`) and a dependency
// subtable (`[dependencies.name]` with `git` and `rev` on their own lines),
// with single- or double-quoted strings.
const STR = (key) => new RegExp(`(?:^|[\\s{,])${key}\\s*=\\s*(?:"([^"]*)"|'([^']*)')`)
const GIT_ANY = STR('git')
const REV_ANY = STR('rev')
const DEP_SUBTABLE = /^(.*dependencies)\.(["']?)([A-Za-z0-9_-]+)\2$/
const str = (m) => (m ? (m[1] ?? m[2]) : undefined)

export function checkMember(toml, pin, label) {
  const errors = []
  const verdict = (table, name, git, rev) => {
    if (git === undefined || !RUNE_GIT.test(git)) return
    if (rev === undefined)
      errors.push(`${label} [${table}] ${name} has no rev; pin it to rune.pin ${pin}`)
    else if (rev !== pin) errors.push(`${label} [${table}] ${name} rev ${rev} != rune.pin ${pin}`)
  }
  let table = ''
  let sub = null // { table, name, git, rev } while inside a dependency subtable
  const closeSub = () => {
    if (sub) verdict(sub.table, sub.name, sub.git, sub.rev)
    sub = null
  }
  for (const raw of toml.split('\n')) {
    const line = raw.replace(/#.*$/, '').trim()
    if (!line) continue
    const header = line.match(TABLE)
    if (header) {
      closeSub()
      table = header[1].trim()
      const dep = table.match(DEP_SUBTABLE)
      if (dep) sub = { table: dep[1], name: dep[3], git: undefined, rev: undefined }
      continue
    }
    if (sub) {
      if (/^git\s*=/.test(line)) sub.git = str(line.match(GIT_ANY))
      else if (/^rev\s*=/.test(line)) sub.rev = str(line.match(REV_ANY))
      continue
    }
    const git = str(line.match(GIT_ANY))
    if (git === undefined) continue
    verdict(table, line.match(ENTRY)?.[1] ?? '?', git, str(line.match(REV_ANY)))
  }
  closeSub()
  return errors
}

// Every member crate manifest under `root`, as [relative path, text].
function memberTomls(root) {
  const dir = join(root, MEMBERS_DIR)
  if (!existsSync(dir)) return []
  return readdirSync(dir, { withFileTypes: true })
    .filter((d) => d.isDirectory() && existsSync(join(dir, d.name, 'Cargo.toml')))
    .map((d) => {
      const rel = `${MEMBERS_DIR}/${d.name}/Cargo.toml`
      return [rel, readFileSync(join(root, rel), 'utf8')]
    })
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
  for (const [rel, text] of memberTomls(root)) errors.push(...checkMember(text, pin, rel))
  for (const error of errors) console.error(`check-pin: ${error}`)
  if (errors.length) return 1
  console.log(
    `check-pin: rune pinned at ${pin} (dependency and ${EXPECTED_PATCHES.length} patches agree)`
  )
  return 0
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const flag = process.argv.indexOf('--root')
  const root =
    flag > -1 ? process.argv[flag + 1] : join(dirname(fileURLToPath(import.meta.url)), '../..')
  process.exit(run(root))
}
