import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, test } from 'vitest'
// @ts-expect-error The production helper is plain ESM for direct workflow use.
import * as manifest from './rune-nightly-manifest.mjs'

const { buildManifest, desktopArchive, TARGETS, validateManifest, webArchive } = manifest

const HERE = path.dirname(fileURLToPath(import.meta.url))
const SCRIPT = path.join(HERE, 'package-nightly.sh')
const MANIFEST = path.join(HERE, 'rune-nightly-manifest.mjs')
const BASE = 'https://github.com/o/r/releases/download/nightly'

const temp = () => mkdtempSync(path.join(tmpdir(), 'rune-nightly-'))
const run = (cmd: string, args: string[]) => {
  const r = spawnSync(cmd, args, { encoding: 'utf8' })
  return { code: r.status, out: r.stdout.trim(), err: r.stderr }
}
const pack = (...args: string[]) => run('bash', [SCRIPT, ...args])
const list = (archive: string) => run('tar', ['-tzf', archive]).out.split('\n').sort()
const extract = (archive: string, file: string) => run('tar', ['-xzOf', archive, file]).out

function binaries(dir: string) {
  writeFileSync(path.join(dir, 'desktop'), '#!/bin/sh\necho rune\n')
  writeFileSync(path.join(dir, 'server'), '#!/bin/sh\necho server\n')
  return [path.join(dir, 'desktop'), path.join(dir, 'server')]
}

describe('package-nightly.sh', () => {
  test('a desktop archive holds both binaries and VERSION at its root', () => {
    const dir = temp()
    const [desktop, server] = binaries(dir)
    const r = pack('desktop', '0.6.42', 'linux-x64', desktop, server, path.join(dir, 'out'))
    expect(r.code).toBe(0)
    expect(r.out).toBe(path.join(dir, 'out', 'troupe-rune-0.6.42-linux-x64.tar.gz'))
    expect(list(r.out)).toEqual(['VERSION', 'troupe-rune', 'troupe-server'])
    expect(extract(r.out, 'VERSION')).toBe('0.6.42')
    expect(extract(r.out, 'troupe-server')).toContain('echo server')
    const modes = run('tar', ['-tvzf', r.out]).out
    expect(modes).toMatch(/^-rwxr-xr-x .* troupe-rune$/m)
    expect(modes).toMatch(/^-rwxr-xr-x .* troupe-server$/m)
    const owners = run('tar', ['--numeric-owner', '-tvzf', r.out]).out
    expect(owners).toMatch(/^-\S+ 0\/0 /m)
    expect(owners).not.toMatch(/^-\S+ [1-9]\d*\//m)
  })

  test('a web archive holds the bundle and VERSION at its root', () => {
    const dir = temp()
    const bundle = path.join(dir, 'web')
    mkdirSync(path.join(bundle, 'fonts'), { recursive: true })
    writeFileSync(path.join(bundle, 'index.html'), '<html></html>')
    writeFileSync(path.join(bundle, 'app_bg.wasm'), 'wasm')
    writeFileSync(path.join(bundle, 'fonts', 'Inter.woff2'), 'font')
    const r = pack('web', '0.6.42', bundle, path.join(dir, 'out'))
    expect(r.code).toBe(0)
    expect(path.basename(r.out)).toBe('troupe-rune-web-0.6.42.tar.gz')
    expect(list(r.out)).toEqual(['VERSION', 'app_bg.wasm', 'fonts/Inter.woff2', 'index.html'])
  })

  test('refuses a bad version, an unknown target or a missing binary', () => {
    const dir = temp()
    const [desktop, server] = binaries(dir)
    expect(pack('desktop', 'nightly', 'linux-x64', desktop, server, dir).code).toBe(2)
    expect(pack('desktop', '0.6.42', 'windows-x64', desktop, server, dir).code).toBe(2)
    expect(pack('desktop', '0.6.42', 'linux-x64', desktop, path.join(dir, 'nope'), dir).code).toBe(
      1
    )
    expect(pack('web', '0.6.42', dir, dir).code).toBe(1)
  })
})

function releaseDir(version: string) {
  const dir = temp()
  for (const file of [
    ...TARGETS.map((t: string) => desktopArchive(version, t)),
    webArchive(version)
  ]) {
    writeFileSync(path.join(dir, file), `bytes of ${file}`)
    writeFileSync(path.join(dir, `${file}.sig`), `sig of ${file}\n`)
  }
  return dir
}

describe('rune-nightly-manifest.mjs', () => {
  test('lists every target and the web bundle with url, sha256 and signature', async () => {
    const dir = releaseDir('0.6.42')
    const m = await buildManifest({
      version: '0.6.42',
      baseUrl: `${BASE}/`,
      dir,
      commit: 'abc1234'
    })
    expect(Object.keys(m.platforms).sort()).toEqual([...TARGETS].sort())
    expect(m.platforms['windows-x64'].file).toBe('troupe-rune-0.6.42-windows-x64.zip')
    expect(m.platforms['linux-x64']).toEqual({
      file: 'troupe-rune-0.6.42-linux-x64.tar.gz',
      url: `${BASE}/troupe-rune-0.6.42-linux-x64.tar.gz`,
      sha256: createHash('sha256')
        .update('bytes of troupe-rune-0.6.42-linux-x64.tar.gz')
        .digest('hex'),
      size: 'bytes of troupe-rune-0.6.42-linux-x64.tar.gz'.length,
      signature: 'sig of troupe-rune-0.6.42-linux-x64.tar.gz'
    })
    expect(m.web.url).toBe(`${BASE}/troupe-rune-web-0.6.42.tar.gz`)
    expect(m).toMatchObject({ schema: 1, version: '0.6.42', commit: 'abc1234' })
    expect(validateManifest(m)).toBe(m)
  })

  test('a stable manifest may carry defaultClient and another name', async () => {
    const dir = releaseDir('0.6.42')
    const m = await buildManifest({
      version: '0.6.42',
      baseUrl: BASE,
      dir,
      name: 'rune-stable.json',
      defaultClient: 'rune'
    })
    expect(m.defaultClient).toBe('rune')
    expect(validateManifest(m, 'rune-stable.json')).toBe(m)
    expect(validateManifest({ ...m, defaultClient: 'react' }, 'rune-stable.json')).toBeTruthy()
    expect(() => validateManifest({ ...m, defaultClient: 'firefox' }, 'rune-stable.json')).toThrow(
      'rune-stable.json: defaultClient must be rune or react'
    )
    await expect(
      buildManifest({ version: '0.6.42', baseUrl: BASE, dir, defaultClient: 'firefox' })
    ).rejects.toThrow('defaultClient must be rune or react')
    await expect(
      buildManifest({ version: '0.6.43', baseUrl: BASE, dir, name: 'rune-stable.json' })
    ).rejects.toThrow('missing archive')
  })

  test('a nightly manifest carries no defaultClient', async () => {
    const m = await buildManifest({ version: '0.6.42', baseUrl: BASE, dir: releaseDir('0.6.42') })
    expect(m).not.toHaveProperty('defaultClient')
  })

  test('fails when an archive or its signature is missing', async () => {
    const dir = releaseDir('0.6.42')
    writeFileSync(path.join(dir, `${webArchive('0.6.42')}.sig`), '')
    await expect(buildManifest({ version: '0.6.42', baseUrl: BASE, dir })).rejects.toThrow(
      'empty signature'
    )
    await expect(buildManifest({ version: '0.6.43', baseUrl: BASE, dir })).rejects.toThrow(
      'missing archive'
    )
  })

  test('the schema rejects a missing target, a bad sha256 or a foreign url', async () => {
    const m = await buildManifest({ version: '0.6.42', baseUrl: BASE, dir: releaseDir('0.6.42') })
    const broken = (edit: (c: typeof m) => void) => {
      const copy = structuredClone(m)
      edit(copy)
      return () => validateManifest(copy)
    }
    expect(broken((c) => delete c.platforms['macos-x64'])).toThrow('platforms must be exactly')
    expect(broken((c) => (c.web.sha256 = 'xyz'))).toThrow('web.sha256')
    expect(broken((c) => (c.platforms['linux-x64'].url = 'https://evil.example/x'))).toThrow('url')
    expect(broken((c) => (c.schema = 2))).toThrow('schema')
  })

  test('the CLI writes the manifest file', () => {
    const dir = releaseDir('0.6.42')
    const out = path.join(dir, 'rune-nightly.json')
    const r = run('node', [
      MANIFEST,
      '--version',
      '0.6.42',
      '--base-url',
      BASE,
      '--dir',
      dir,
      '--out',
      out
    ])
    expect(r.code).toBe(0)
    expect(validateManifest(JSON.parse(readFileSync(out, 'utf8'))).version).toBe('0.6.42')
    expect(
      run('node', [
        MANIFEST,
        '--version',
        '0.6.42',
        '--base-url',
        BASE,
        '--dir',
        temp(),
        '--out',
        out
      ]).code
    ).toBe(1)
  })

  test('the CLI writes a stable manifest from --name and --default-client', () => {
    const dir = releaseDir('0.8.0')
    const out = path.join(dir, 'rune-stable.json')
    const r = run('node', [
      MANIFEST,
      '--version',
      '0.8.0',
      '--base-url',
      'https://github.com/o/r/releases/download/v0.8.0',
      '--dir',
      dir,
      '--name',
      'rune-stable.json',
      '--default-client',
      'rune',
      '--out',
      out
    ])
    expect(r.code).toBe(0)
    const written = JSON.parse(readFileSync(out, 'utf8'))
    expect(written.defaultClient).toBe('rune')
    expect(validateManifest(written, 'rune-stable.json').version).toBe('0.8.0')
    expect(
      run('node', [
        MANIFEST,
        '--version',
        '0.8.0',
        '--base-url',
        BASE,
        '--dir',
        dir,
        '--default-client',
        'firefox',
        '--out',
        out
      ]).code
    ).toBe(1)
  })
})
