import { join, resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { resolveServerBinary, seededServerArgs } from './seeded-server-args'

function flagValue(args: string[], flag: string): string | undefined {
  const i = args.indexOf(flag)
  return i === -1 ? undefined : args[i + 1]
}

describe('seededServerArgs', () => {
  const stateDir = join('tmp', 'termul-e2e-state-abc')
  const args = seededServerArgs({ port: 8188, stateDir })

  it('pins the store file inside the state dir so TERMUL_STORE_FILE cannot redirect it', () => {
    expect(flagValue(args, '--store-file')).toBe(join(stateDir, 'store.json'))
  })

  it('pins the sessions dir and projects file inside the state dir', () => {
    expect(flagValue(args, '--state-dir')).toBe(stateDir)
    expect(flagValue(args, '--sessions-dir')).toBe(join(stateDir, 'sessions'))
    expect(flagValue(args, '--projects-file')).toBe(join(stateDir, 'projects.json'))
  })

  it('binds loopback on the requested port', () => {
    expect(flagValue(args, '--host')).toBe('127.0.0.1')
    expect(flagValue(args, '--port')).toBe('8188')
  })
})

describe('resolveServerBinary', () => {
  const repoRoot = resolve('repo-root')

  it('defaults to the release troupe-server binary when TROUPE_SERVER_BIN is unset', () => {
    expect(resolveServerBinary(repoRoot, 'troupe-server', undefined)).toBe(
      join(repoRoot, 'src-tauri', 'target', 'release', 'troupe-server')
    )
    expect(resolveServerBinary(repoRoot, 'troupe-server', '   ')).toBe(
      join(repoRoot, 'src-tauri', 'target', 'release', 'troupe-server')
    )
  })

  it('resolves TROUPE_SERVER_BIN relative to the repository root', () => {
    expect(
      resolveServerBinary(repoRoot, 'troupe-server', 'src-tauri/target/debug/troupe-server')
    ).toBe(join(repoRoot, 'src-tauri', 'target', 'debug', 'troupe-server'))
  })
})
