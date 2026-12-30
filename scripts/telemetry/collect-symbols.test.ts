import { mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import tauriConf from '../../src-tauri/tauri.conf.json'
import tauriLinuxConf from '../../src-tauri/tauri.linux.conf.json'
// @ts-expect-error The script is plain ESM because workflows run it with node.
import { collectSourceMaps, ownCratesProfile } from './collect-symbols.mjs'
import symbolsConf from './tauri.symbols.json'
import symbolsLinuxConf from './tauri.symbols.linux.json'

function fixture(files: Record<string, string>) {
  const root = mkdtempSync(join(tmpdir(), 'troupe-symbols-'))
  mkdirSync(join(root, 'dist/assets'), { recursive: true })
  for (const [path, content] of Object.entries(files)) {
    writeFileSync(join(root, 'dist', path), content)
  }
  return { dist: join(root, 'dist'), symbols: join(root, 'symbols') }
}

describe('ownCratesProfile', () => {
  const lockfile = `version = 4

[[package]]
name = "anyhow"
version = "1.0.104"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "termul-manager"
version = "0.7.0"
dependencies = [
 "anyhow",
 "troupe-update",
]

[[package]]
name = "troupe-update"
version = "0.1.0"
`

  it('gives line tables to the crates of this repository and to no dependency', () => {
    expect(ownCratesProfile(lockfile, 'linux')).toBe(`[profile.release.package.termul-manager]
debug = "line-tables-only"

[profile.release.package.troupe-update]
debug = "line-tables-only"
`)
  })

  it('has macOS write a dSYM and strip the app', () => {
    expect(ownCratesProfile(lockfile, 'darwin')).toContain(`[profile.release.package.termul-manager]
debug = "line-tables-only"
split-debuginfo = "packed"
strip = "debuginfo"
`)
  })
})

describe('collectSourceMaps', () => {
  it('moves the maps out of the shipped folder and leaves the shipped code alone', () => {
    const { dist, symbols } = fixture({
      'index.html': '<script src="/assets/index-Ab12.js"></script>',
      'assets/index-Ab12.js': 'throw 1',
      'assets/index-Ab12.js.map': '{"version":3}',
      'assets/style-Cd34.css': 'a{}'
    })

    expect(collectSourceMaps(dist, symbols)).toBe(1)

    expect(readdirSync(join(dist, 'assets')).sort()).toEqual(['index-Ab12.js', 'style-Cd34.css'])
    expect(readFileSync(join(dist, 'assets/index-Ab12.js'), 'utf8')).toBe('throw 1')
    expect(readFileSync(join(symbols, 'js/assets/index-Ab12.js.map'), 'utf8')).toBe('{"version":3}')
  })

  it('keys each map by the asset path that $exception frames carry', () => {
    const { dist, symbols } = fixture({
      'assets/index-Ab12.js': 'throw 1',
      'assets/index-Ab12.js.map': '{"version":3}'
    })

    collectSourceMaps(dist, symbols)

    expect(readFileSync(join(symbols, 'js/assets/index-Ab12.js'), 'utf8')).toBe(
      'throw 1\n//# chunkId=assets/index-Ab12.js\n'
    )
  })

  it('refuses a build without maps and a build whose code names its map', () => {
    const none = fixture({ 'assets/index-Ab12.js': 'throw 1' })
    expect(() => collectSourceMaps(none.dist, none.symbols)).toThrow('no source maps in')

    const named = fixture({
      'assets/index-Ab12.js': 'throw 1\n//# sourceMappingURL=index-Ab12.js.map',
      'assets/index-Ab12.js.map': '{"version":3}'
    })
    expect(() => collectSourceMaps(named.dist, named.symbols)).toThrow('names its source map')
  })
})

// `--config` replaces a hook instead of adding to it, so the symbol configs
// repeat the hooks they replace.
describe('the Tauri symbol configs', () => {
  it('still run every build hook of the app config', () => {
    const plainBuild = symbolsConf.build.beforeBuildCommand
      .replaceAll(' --sourcemap hidden', '')
      .replace(/ && node scripts\/telemetry\/collect-symbols\.mjs js dist-(web|tauri)/g, '')
    expect(plainBuild).toBe(tauriConf.build.beforeBuildCommand)

    expect(symbolsLinuxConf.build.beforeBundleCommand).toBe(
      `${tauriLinuxConf.build.beforeBundleCommand} && node scripts/telemetry/collect-symbols.mjs native src-tauri/target/x86_64-unknown-linux-gnu/release/${tauriConf.mainBinaryName}`
    )
  })
})
