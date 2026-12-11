/**
 * The shell the parity server's terminals open. Troupe's prompt integration (`inject.rs`)
 * draws the command separators and status dots, but only in zsh and in bash 4.3 or newer
 * (`bash.sh`), so the terminal surfaces need one of those to show what they compare.
 */

import { existsSync } from 'node:fs'

const BASHES = ['/bin/bash', '/usr/bin/bash']
const ZSHES = ['/bin/zsh', '/usr/bin/zsh']
/** The oldest bash `bash.sh` integrates. */
const BASH_FLOOR: [number, number] = [4, 3]

/** What `pickShell` asks of the host. */
export interface ShellProbe {
  exists: (path: string) => boolean
  /** The bash at `path`'s `$BASH_VERSION` (`5.2.21(1)-release`), or null when unreadable. */
  bashVersion: (path: string) => string | null
  /** `$SHELL`, which may be unset. */
  envShell: string | undefined
}

function integrates(version: string | null): boolean {
  const [major, minor] = (version ?? '').split('.').map((part) => Number.parseInt(part, 10))
  if (!Number.isFinite(major)) return false
  return major > BASH_FLOOR[0] || (major === BASH_FLOOR[0] && (minor ?? 0) >= BASH_FLOOR[1])
}

/**
 * An integrated shell: a bash new enough, else a zsh (macOS ships bash 3.2 with zsh).
 * Without one, `$SHELL` stays as it is; when it is unset this returns undefined so the
 * server picks the passwd login shell itself (`pty/manager/resolve.rs`), never `/bin/sh`.
 */
export function pickShell(probe: ShellProbe): string | undefined {
  const bash = BASHES.find((path) => probe.exists(path) && integrates(probe.bashVersion(path)))
  if (bash) return bash
  const zsh = ZSHES.find((path) => probe.exists(path))
  if (zsh) return zsh
  return probe.envShell
}

/** `pickShell` on this machine. */
export function hostShell(): string | undefined {
  const shell = pickShell({
    exists: existsSync,
    bashVersion: (path) => {
      const out = Bun.spawnSync([path, '-c', 'echo "$BASH_VERSION"'])
      return out.exitCode === 0 ? out.stdout.toString().trim() : null
    },
    envShell: process.env.SHELL
  })
  if (!shell || !(BASHES.includes(shell) || ZSHES.includes(shell))) {
    console.error(
      '[parity] no zsh or bash >= 4.3 found: terminal surfaces will show no command separators'
    )
  }
  return shell
}
