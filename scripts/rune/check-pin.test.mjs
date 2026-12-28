import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { check, checkMember } from './check-pin.mjs'

const PIN = '9d4b4636f1f7e6d172053a0b6469a334c0bfc227'
const OTHER = '0123456789abcdef0123456789abcdef01234567'
const SCRIPT = new URL('./check-pin.mjs', import.meta.url).pathname

const toml = (runeRev, patchRev = PIN) =>
  `
[workspace]
members = ["crates/hello"]

[workspace.dependencies]
rune = { git = "https://github.com/anomalyco/rune.git", rev = "${runeRev}" }

[patch.crates-io]
rune-shim = { git = "https://github.com/anomalyco/rune.git", rev = "${patchRev}" }
`

const member = (rev) =>
  `
[package]
name = "desktop"

[dependencies]
rune = { workspace = true }
rune-notify = { git = "https://github.com/anomalyco/rune.git", rev = "${rev}" }
`

const fixture = (tomlText, pin, memberToml = null) => {
  const dir = mkdtempSync(join(tmpdir(), 'check-pin-'))
  mkdirSync(join(dir, 'apps/rune'), { recursive: true })
  writeFileSync(join(dir, 'apps/rune/Cargo.toml'), tomlText)
  writeFileSync(join(dir, 'apps/rune/rune.pin'), `${pin}\n`)
  if (memberToml) {
    mkdirSync(join(dir, 'apps/rune/crates/desktop'), { recursive: true })
    writeFileSync(join(dir, 'apps/rune/crates/desktop/Cargo.toml'), memberToml)
  }
  return dir
}

test('passes when the dependency and a Rune patch rev equal rune.pin', () => {
  assert.deepEqual(check(toml(PIN), PIN), [])
})

test('allows non-Rune [patch.crates-io] entries such as FigCraft egui forks', () => {
  const withEgui = `${toml(PIN)}egui = { git = "https://github.com/storytold/egui.git", rev = "${OTHER}" }\n`
  assert.deepEqual(check(withEgui, PIN), [])
})

test('fails when `rune` comes from a fork at another rev', () => {
  const fork = (rev) => toml(rev).replace('anomalyco/rune.git"', 'example/rune.git"')
  assert.deepEqual(check(fork(PIN), PIN), [])
  assert.deepEqual(check(fork(OTHER), PIN), [
    `[workspace.dependencies] rune rev ${OTHER} != rune.pin ${PIN}`
  ])
})

test('fails when a Rune patch rev differs', () => {
  const errors = check(toml(PIN, OTHER), PIN)
  assert.equal(errors.length, 1)
  assert.match(errors[0], /rune-shim/)
})

test('fails when a Rune patch entry names a branch, a short rev or a URL spelled another way', () => {
  const patch = (spec) => `${toml(PIN)}rune-kit = { ${spec} }\n`
  const url = 'https://github.com/anomalyco/rune.git'
  assert.match(check(patch(`git = "${url}", branch = "dev"`), PIN)[0], /rune-kit has no rev/)
  assert.match(check(patch(`"git" = "${url}", rev = "0123456"`), PIN)[0], /rune-kit rev 0123456/)
  assert.match(
    check(patch(`git = "https://github.com/Anomalyco/Rune/", rev = "${OTHER}"`), PIN)[0],
    /rune-kit rev 0123/
  )
  const byUrl = `${toml(PIN)}\n[patch."${url}"]\nrune-kit = { git = "${url}", rev = "${OTHER}" }\n`
  assert.match(check(byUrl, PIN)[0], /rune-kit rev 0123/)
})

test('fails when the rune dependency rev differs', () => {
  const errors = check(toml(OTHER), PIN)
  assert.equal(errors.length, 1)
  assert.match(errors[0], /rune rev/)
})

test('fails when another Rune workspace dependency differs', () => {
  const kit = `rune-kit = { git = "https://github.com/anomalyco/rune.git", rev = "${OTHER}" }`
  const errors = check(toml(PIN).replace('[patch', `${kit}\n\n[patch`), PIN)
  assert.equal(errors.length, 1)
  assert.match(errors[0], /rune-kit rev/)
})

test('the script exits 0 on a matching tree and 1 on a differing patch rev', () => {
  execFileSync(process.execPath, [SCRIPT, '--root', fixture(toml(PIN), PIN)], { stdio: 'pipe' })
  assert.throws(
    () =>
      execFileSync(process.execPath, [SCRIPT, '--root', fixture(toml(PIN, OTHER), PIN)], {
        stdio: 'pipe'
      }),
    (error) => error.status === 1
  )
})

test('a member crate passes when its Rune git dependency rev equals rune.pin', () => {
  assert.deepEqual(checkMember(member(PIN), PIN, 'desktop'), [])
})

test('a member crate fails when its Rune git dependency rev differs', () => {
  const errors = checkMember(member(OTHER), PIN, 'desktop')
  assert.equal(errors.length, 1)
  assert.match(errors[0], /rune-notify/)
})

test('the script exits 1 when a member crate pins another Rune rev', () => {
  execFileSync(process.execPath, [SCRIPT, '--root', fixture(toml(PIN), PIN, member(PIN))], {
    stdio: 'pipe'
  })
  assert.throws(
    () =>
      execFileSync(process.execPath, [SCRIPT, '--root', fixture(toml(PIN), PIN, member(OTHER))], {
        stdio: 'pipe'
      }),
    (error) => error.status === 1
  )
})

test('a member crate fails on a short Rune rev or a branch, and passes on the full pin', () => {
  const dep = (spec) =>
    `[dependencies]\nrune-notify = { git = "https://github.com/anomalyco/rune.git", ${spec} }\n`
  assert.match(checkMember(dep('rev = "9d4b463"'), PIN, 'desktop')[0], /rev 9d4b463 != rune.pin/)
  assert.match(checkMember(dep('branch = "dev"'), PIN, 'desktop')[0], /has no rev/)
  assert.deepEqual(checkMember(dep(`rev = "${PIN}"`), PIN, 'desktop'), [])
})

test('a member crate reads single-quoted inline Rune deps', () => {
  const dep = (spec) =>
    `[dependencies]\nrune-notify = { git = 'https://github.com/anomalyco/rune.git', ${spec} }\n`
  assert.deepEqual(checkMember(dep(`rev = '${PIN}'`), PIN, 'desktop'), [])
  assert.match(
    checkMember(dep(`rev = '${OTHER}'`), PIN, 'desktop')[0],
    /rev 0123456789ab.* != rune.pin/
  )
  assert.match(checkMember(dep("branch = 'dev'"), PIN, 'desktop')[0], /has no rev/)
})

test('a member crate reads a Rune dep written as a dependency subtable', () => {
  const sub = (rev, quote = '"') =>
    `[package]\nname = "x"\n\n[target.'cfg(unix)'.dependencies.rune-notify]\n` +
    `git = ${quote}https://github.com/anomalyco/rune.git${quote}\n` +
    (rev ? `rev = ${quote}${rev}${quote}\n` : '') +
    `features = ["x"]\n\n[dev-dependencies]\nserde = "1"\n`
  assert.deepEqual(checkMember(sub(PIN), PIN, 'desktop'), [])
  assert.deepEqual(checkMember(sub(PIN, "'"), PIN, 'desktop'), [])
  assert.match(checkMember(sub(OTHER), PIN, 'desktop')[0], /rune-notify rev 0123.* != rune.pin/)
  assert.match(checkMember(sub(null), PIN, 'desktop')[0], /rune-notify has no rev/)
  assert.deepEqual(
    checkMember(`[dependencies.other]\ngit = "https://github.com/x/y"\n`, PIN, 'desktop'),
    []
  )
})

test('a member crate reads quoted keys and dotted keys', () => {
  const git = 'https://github.com/anomalyco/rune'
  const quotedSub = (rev) => `[dependencies.rune-notify]\n'git' = '${git}'\n"rev" = '${rev}'\n`
  assert.deepEqual(checkMember(quotedSub(PIN), PIN, 'desktop'), [])
  assert.match(
    checkMember(quotedSub(OTHER), PIN, 'desktop')[0],
    /rune-notify rev 0123.* != rune.pin/
  )
  const quotedInline = (rev) =>
    `[dependencies]\n"rune-notify" = { "git" = "${git}", 'rev' = "${rev}" }\n`
  assert.deepEqual(checkMember(quotedInline(PIN), PIN, 'desktop'), [])
  assert.match(checkMember(quotedInline(OTHER), PIN, 'desktop')[0], /rev 0123.* != rune.pin/)
  const dotted = (rev) =>
    `[target.'cfg(unix)'.dependencies]\nrune-notify.git = "${git}"\n` +
    (rev ? `rune-notify.rev = "${rev}"\n` : '')
  assert.deepEqual(checkMember(dotted(PIN), PIN, 'desktop'), [])
  assert.match(checkMember(dotted(OTHER), PIN, 'desktop')[0], /rev 0123.* != rune.pin/)
  assert.match(checkMember(dotted(null), PIN, 'desktop')[0], /has no rev/)
  const urlWithHash = `[dependencies]\nrune-notify = { git = "${git}", rev = "${OTHER}" } # note\n`
  assert.match(checkMember(urlWithHash, PIN, 'desktop')[0], /rev 0123.* != rune.pin/)
})

test('a member crate decodes escapes in basic-string keys and values', () => {
  const escapedKey = `[dependencies.rune-notify]\n"g\\u0069t" = "https://github.com/anomalyco/rune"\nrev = "${OTHER}"\n`
  assert.match(checkMember(escapedKey, PIN, 'desktop')[0], /rune-notify rev 0123.* != rune.pin/)
  const escapedValue = `[dependencies]\nrune-notify = { git = "https://github.com/anomalyco/r\\u0075ne", "r\\U00000065v" = "${PIN}" }\n`
  assert.deepEqual(checkMember(escapedValue, PIN, 'desktop'), [])
  const literalKeepsBackslash = `[dependencies.rune-notify]\n'g\\u0069t' = "https://github.com/anomalyco/rune"\nrev = "${OTHER}"\n`
  assert.deepEqual(checkMember(literalKeepsBackslash, PIN, 'desktop'), [])
})

test('the script exits 1 when a vendored crate pins another Rune rev', () => {
  const root = fixture(toml(PIN), PIN)
  mkdirSync(join(root, 'apps/rune/vendor/egui-wgpu'), { recursive: true })
  writeFileSync(join(root, 'apps/rune/vendor/egui-wgpu/Cargo.toml'), member(OTHER))
  assert.throws(
    () => execFileSync(process.execPath, [SCRIPT, '--root', root], { stdio: 'pipe' }),
    (error) => error.status === 1 && /vendor\/egui-wgpu.*rune-notify/.test(String(error.stderr))
  )
})
