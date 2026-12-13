import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'

const script = join(import.meta.dirname, 'install-binaryen.sh')
const linuxX64 = { skip: process.platform !== 'linux' || process.arch !== 'x64' }

function fakeBin(dir, version) {
  const bin = join(dir, 'fake-bin')
  mkdirSync(bin, { recursive: true })
  writeFileSync(
    join(bin, 'wasm-opt'),
    `#!/usr/bin/env bash\necho "wasm-opt version ${version}"\n`,
    {
      mode: 0o755
    }
  )
  return bin
}

function releaseFixture(dir) {
  const tag = 'version_134.a'
  const src = join(dir, 'release-src')
  mkdirSync(join(src, `binaryen-${tag}`, 'bin'), { recursive: true })
  writeFileSync(
    join(src, `binaryen-${tag}`, 'bin', 'wasm-opt'),
    '#!/usr/bin/env bash\necho "wasm-opt version 134"\n',
    { mode: 0o755 }
  )
  mkdirSync(join(dir, 'releases', tag), { recursive: true })
  const tarball = join(dir, 'releases', tag, `binaryen-${tag}-x86_64-linux.tar.gz`)
  execFileSync('tar', ['-czf', tarball, '-C', src, `binaryen-${tag}`])
  const sha = execFileSync('sha256sum', [tarball], { encoding: 'utf8' }).split(/\s+/)[0]
  return { releaseBase: `file://${join(dir, 'releases')}`, sha }
}

function run(dir, env) {
  return spawnSync('bash', [script], {
    encoding: 'utf8',
    env: { ...process.env, CARGO_HOME: join(dir, 'cargo-home'), ...env }
  })
}

test('does nothing when wasm-opt 134 is already on PATH', () => {
  const dir = mkdtempSync(join(tmpdir(), 'binaryen-'))
  try {
    const r = run(dir, {
      PATH: `${fakeBin(dir, 134)}:${process.env.PATH}`,
      BINARYEN_RELEASE_BASE: 'file:///nonexistent'
    })
    assert.equal(r.status, 0)
    assert.equal(r.stdout, '')
    assert.equal(existsSync(join(dir, 'cargo-home', 'bin', 'wasm-opt')), false)
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('installs the pinned tarball over an older wasm-opt', linuxX64, () => {
  const dir = mkdtempSync(join(tmpdir(), 'binaryen-'))
  try {
    const { releaseBase, sha } = releaseFixture(dir)
    const r = run(dir, {
      PATH: `${fakeBin(dir, 116)}:${process.env.PATH}`,
      BINARYEN_RELEASE_BASE: releaseBase,
      BINARYEN_TEST_SHA256: sha
    })
    assert.equal(r.status, 0, r.stderr)
    assert.match(r.stdout, /Installed wasm-opt version 134/)
    const installed = join(dir, 'cargo-home', 'bin', 'wasm-opt')
    assert.equal(
      execFileSync(installed, ['--version'], { encoding: 'utf8' }),
      'wasm-opt version 134\n'
    )
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test('refuses a tarball whose SHA-256 does not match', linuxX64, () => {
  const dir = mkdtempSync(join(tmpdir(), 'binaryen-'))
  try {
    const { releaseBase } = releaseFixture(dir)
    const r = run(dir, {
      PATH: `${fakeBin(dir, 116)}:${process.env.PATH}`,
      BINARYEN_RELEASE_BASE: releaseBase
    })
    assert.equal(r.status, 1)
    assert.match(r.stderr, /Binaryen version_134\.a checksum mismatch/)
    assert.equal(existsSync(join(dir, 'cargo-home', 'bin', 'wasm-opt')), false)
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})
