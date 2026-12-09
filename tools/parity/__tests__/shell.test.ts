import { describe, expect, test } from 'bun:test'
import { pickShell, type ShellProbe } from '../shell'

/** A host with these shells, bash at `bash` (e.g. '5.2'), and `$SHELL` set to `env`. */
function host(shells: string[], bash: string | null, env?: string): ShellProbe {
  return {
    exists: (p) => shells.includes(p),
    bashVersion: () => bash,
    envShell: env
  }
}

describe('pickShell (the parity server terminals’ shell)', () => {
  test('a Linux host opens its bash (>= 4.3, the integration floor)', () => {
    expect(pickShell(host(['/bin/bash', '/bin/zsh'], '5.2'))).toBe('/bin/bash')
    expect(pickShell(host(['/bin/bash'], '4.3'))).toBe('/bin/bash')
  })

  test('macOS bash 3.2 has no integration, so zsh wins over it', () => {
    expect(pickShell(host(['/bin/bash', '/bin/zsh'], '3.2'))).toBe('/bin/zsh')
    expect(pickShell(host(['/bin/bash', '/usr/bin/zsh'], '4.2'))).toBe('/usr/bin/zsh')
  })

  test('with no integrated shell, $SHELL is kept, and when it is unset the server picks the passwd shell', () => {
    expect(pickShell(host(['/bin/bash'], '3.2', '/usr/local/bin/fish'))).toBe('/usr/local/bin/fish')
    expect(pickShell(host([], null, undefined))).toBeUndefined()
    expect(pickShell(host(['/bin/bash'], '3.2', undefined))).toBeUndefined()
  })
})

test('a full `$BASH_VERSION` reads as its major and minor', () => {
  expect(pickShell(host(['/bin/bash', '/bin/zsh'], '3.2.57(1)-release'))).toBe('/bin/zsh')
  expect(pickShell(host(['/bin/bash', '/bin/zsh'], '5.2.21(1)-release'))).toBe('/bin/bash')
})
