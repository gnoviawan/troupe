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

function buildReleaseFixture(dir, version = '0.2.129') {
  const slug = `wasm-bindgen-${version}-x86_64-unknown-linux-musl`
  const pkgDir = join(dir, 'release-src', slug)
  const outDir = join(dir, 'releases', version)
  execFileSync('mkdir', ['-p', pkgDir, outDir])
  writeFileSync(
    join(pkgDir, 'wasm-bindgen'),
    `#!/usr/bin/env bash\necho "wasm-bindgen ${version}"\n`,
    {
      mode: 0o755
    }
  )
  writeFileSync(join(pkgDir, 'wasm-bindgen-test-runner'), '#!/usr/bin/env bash\nexit 0\n', {
    mode: 0o755
  })
  const tarball = join(outDir, `${slug}.tar.gz`)
  execFileSync('tar', ['-czf', tarball, '-C', join(dir, 'release-src'), slug])
  const sha = execFileSync('sha256sum', [tarball], { encoding: 'utf8' }).trim().split(/\s+/)[0]
  return { releaseBase: `file://${join(dir, 'releases')}`, sha }
}

test('extracts prebuilt Linux x86_64 archive when SHA-256 matches without calling cargo', {
  skip: process.platform !== 'linux' || process.arch !== 'x64'
}, () => {
  const dir = mkdtempSync(join(tmpdir(), 'wb-ok-'))
  try {
    const lock = join(dir, 'Cargo.lock')
    writeFileSync(lock, '[[package]]\nname = "wasm-bindgen"\nversion = "0.2.129"\n')
    const { releaseBase, sha } = buildReleaseFixture(dir)
    const cargoHome = join(dir, 'cargo-home')
    const fakeBinDir = join(dir, 'fake-bin')
    execFileSync('mkdir', ['-p', fakeBinDir])
    writeFileSync(
      join(fakeBinDir, 'wasm-bindgen'),
      '#!/usr/bin/env bash\necho "wasm-bindgen 0.0.0"\n',
      { mode: 0o755 }
    )
    writeFileSync(join(fakeBinDir, 'cargo'), '#!/usr/bin/env bash\nexit 99\n', { mode: 0o755 })
    const cleanPath = process.env.PATH.split(':')
      .filter((p) => !p.includes('.cargo'))
      .join(':')
    const out = execFileSync('bash', [script, lock], {
      encoding: 'utf8',
      env: {
        ...process.env,
        PATH: `${fakeBinDir}:${cleanPath}`,
        CARGO_HOME: cargoHome,
        WASM_BINDGEN_RELEASE_BASE: releaseBase,
        WASM_BINDGEN_TEST_SHA256: sha
      }
    })
    assert.match(out, /Installed prebuilt wasm-bindgen 0\.2\.129/)
    const installedVer = execFileSync(join(cargoHome, 'bin', 'wasm-bindgen'), ['--version'], {
      encoding: 'utf8'
    })
    assert.equal(installedVer.trim(), 'wasm-bindgen 0.2.129')
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('rejects archive on SHA-256 mismatch and falls back to cargo install', {
  skip: process.platform !== 'linux' || process.arch !== 'x64'
}, () => {
  const dir = mkdtempSync(join(tmpdir(), 'wb-bad-'))
  try {
    const lock = join(dir, 'Cargo.lock')
    writeFileSync(lock, '[[package]]\nname = "wasm-bindgen"\nversion = "0.2.129"\n')
    const { releaseBase } = buildReleaseFixture(dir)
    const cargoHome = join(dir, 'cargo-home')
    const fakeBinDir = join(dir, 'fake-bin')
    const marker = join(dir, 'cargo-called.txt')
    execFileSync('mkdir', ['-p', fakeBinDir])
    writeFileSync(
      join(fakeBinDir, 'wasm-bindgen'),
      '#!/usr/bin/env bash\necho "wasm-bindgen 0.0.0"\n',
      { mode: 0o755 }
    )
    writeFileSync(join(fakeBinDir, 'cargo'), `#!/usr/bin/env bash\necho "$*" > "${marker}"\n`, {
      mode: 0o755
    })
    const cleanPath = process.env.PATH.split(':')
      .filter((p) => !p.includes('.cargo'))
      .join(':')
    execFileSync('bash', [script, lock], {
      encoding: 'utf8',
      env: {
        ...process.env,
        PATH: `${fakeBinDir}:${cleanPath}`,
        CARGO_HOME: cargoHome,
        WASM_BINDGEN_RELEASE_BASE: releaseBase
      }
    })
    const recorded = execFileSync('cat', [marker], { encoding: 'utf8' }).trim()
    assert.equal(recorded, 'install wasm-bindgen-cli --version 0.2.129 --locked --force')
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})
