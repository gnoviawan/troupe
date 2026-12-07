import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'

const script = join(import.meta.dirname, 'install-wasm-bindgen.sh')

test('skips download and compile when matching wasm-bindgen is already on PATH', () => {
  const dir = mkdtempSync(join(tmpdir(), 'wb-test-'))
  try {
    const lock = join(dir, 'Cargo.lock')
    writeFileSync(lock, '[[package]]\nname = "wasm-bindgen"\nversion = "0.2.129"\n')
    const fakeBin = join(dir, 'wasm-bindgen')
    writeFileSync(fakeBin, '#!/usr/bin/env bash\necho "wasm-bindgen 0.2.129"\n')
    chmodSync(fakeBin, 0o755)
    const out = execFileSync('bash', [script, lock], {
      encoding: 'utf8',
      env: { ...process.env, PATH: `${dir}:${process.env.PATH}`, CARGO_HOME: dir }
    })
    assert.match(out, /wasm-bindgen 0\.2\.129 already installed/)
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})
