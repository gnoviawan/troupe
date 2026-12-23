import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'

const SCRIPT = join(dirname(fileURLToPath(import.meta.url)), 'native-legs.mjs')

// A repo whose second commit writes `after` over `before`, and the verdict for it.
function verdict(before, after, { base = 'HEAD~1', paths = ['src'] } = {}) {
  const repo = mkdtempSync(join(tmpdir(), 'native-legs-'))
  const env = { ...process.env }
  for (const key of Object.keys(env)) if (key.startsWith('GIT_')) delete env[key]
  const git = (...args) =>
    execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', ...args], { cwd: repo, env })
  const commit = (files) => {
    for (const [name, text] of Object.entries(files)) {
      mkdirSync(dirname(join(repo, name)), { recursive: true })
      writeFileSync(join(repo, name), text)
    }
    git('add', '-A')
    git('commit', '-q', '--no-verify', '--allow-empty', '-m', 'c')
  }
  try {
    git('init', '-q')
    commit(before)
    commit(after)
    return execFileSync('node', [SCRIPT, '--base', base, ...paths], {
      cwd: repo,
      env,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore']
    }).trim()
  } finally {
    rmSync(repo, { recursive: true, force: true })
  }
}

test('an ordinary Rust change stays on Linux', () => {
  assert.equal(verdict({ 'src/a.rs': 'fn a() {}\n' }, { 'src/a.rs': 'fn a() { b() }\n' }), 'linux')
})

for (const line of [
  '#[cfg(windows)]',
  '#[cfg(all(test, unix))]',
  'if cfg!(target_os = "macos") {}',
  'use std::os::unix::fs::PermissionsExt;'
]) {
  test(`adding or removing \`${line}\` needs every OS`, () => {
    const plain = { 'src/a.rs': 'fn a() {}\n' }
    const gated = { 'src/a.rs': `${line}\nfn a() {}\n` }
    assert.equal(verdict(plain, gated), 'all')
    assert.equal(verdict(gated, plain), 'all')
  })
}

test('an untouched platform line next to the change does not count', () => {
  assert.equal(
    verdict(
      { 'src/a.rs': '#[cfg(windows)]\nfn a() {}\nfn b() {}\n' },
      { 'src/a.rs': '#[cfg(windows)]\nfn a() {}\nfn b() { c() }\n' }
    ),
    'linux'
  )
})

for (const file of [
  'src/Cargo.lock',
  'src/x/Cargo.toml',
  'src/rune.pin',
  'src/pty/conpty.rs',
  'src/browser_automation/engine.rs'
]) {
  test(`a change to ${file} needs every OS`, () => {
    assert.equal(verdict({ [file]: 'a\n' }, { [file]: 'b\n' }), 'all')
  })
}

test('platform code outside the given paths does not count', () => {
  assert.equal(verdict({}, { 'other/a.rs': '#[cfg(windows)]\n' }), 'linux')
})

test('a base that cannot be read runs every OS', () => {
  assert.equal(verdict({}, { 'src/a.rs': 'fn a() {}\n' }, { base: '0'.repeat(40) }), 'all')
})
