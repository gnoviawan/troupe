import { afterEach, describe, expect, test } from 'bun:test'
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync
} from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { JSDOM } from 'jsdom'
import { validatePort } from '../ports'
import {
  buildServerEnv,
  checkGhAuthIsolated,
  descendantPids,
  dumpTraceJsonl,
  EXECVP_DEFAULT_PATH,
  GH_MISSING_MESSAGE,
  isolateGitHub,
  resolveBombadilBinary,
  runExitCode,
  runOutputFiles,
  stopPids
} from '../run'
import { parseSeedArgs, seedServer, waitForHealth } from '../seed'
import {
  fingerprintControl,
  hasVisibleComposer,
  isDefaultActionAllowed,
  nonChatSurfaceActive,
  snapshotUi
} from '../snapshot'
import { convertTraceJsonl, formatAction, isKnownConsoleViolation } from '../states'

const FIXTURES_DIR = path.join(import.meta.dir, 'fixtures')
const scratch: string[] = []

function tempDir(prefix: string): string {
  const dir = mkdtempSync(path.join(os.tmpdir(), prefix))
  scratch.push(dir)
  return dir
}

/** A directory holding a fake `gh` that runs `body` as a shell script. */
function fakeGh(body: string): string {
  const dir = tempDir('bombadil-fake-gh-')
  const bin = path.join(dir, 'gh')
  writeFileSync(bin, `#!/bin/sh\n${body}\n`)
  chmodSync(bin, 0o755)
  return dir
}

afterEach(() => {
  for (const dir of scratch.splice(0)) rmSync(dir, { recursive: true, force: true })
})

function dom(html: string, url = 'http://127.0.0.1:8196/#/c/chat-1') {
  const { window } = new JSDOM(html, { url })
  return { document: window.document, window }
}

describe('port guard (shared by run.ts and seed.ts)', () => {
  test('refuses unsafe and malformed ports with the literal message', () => {
    for (const port of [8080, 8189, 8200, NaN, 8190.5]) {
      expect(() => validatePort(port)).toThrow(
        `refusing port ${port}: test servers may use ports 8190-8199 only`
      )
    }
    for (const port of [8190, 8196, 8197, 8199]) expect(() => validatePort(port)).not.toThrow()
  })

  test('seed CLI refuses port 8080 before any request', () => {
    expect(() => parseSeedArgs(['--port', '8080'])).toThrow(
      'refusing port 8080: test servers may use ports 8190-8199 only'
    )
    expect(() => parseSeedArgs([])).toThrow('--port <8190-8199> is required')
    expect(parseSeedArgs(['--port', '8197']).port).toBe(8197)
    // No predictable /tmp default: without --root the CLI makes a fresh private directory.
    expect(parseSeedArgs(['--port', '8197']).root).toBe(undefined)
  })

  test('seedServer refuses port 8080 before touching the network', async () => {
    await expect(seedServer({ port: 8080, root: tempDir('bombadil-seed-') })).rejects.toThrow(
      'refusing port 8080: test servers may use ports 8190-8199 only'
    )
  })
})

describe('GitHub guard', () => {
  test('refuses an unset GH_CONFIG_DIR', () => {
    expect(() => checkGhAuthIsolated({ PATH: '' })).toThrow(
      'refusing to start: GH_CONFIG_DIR must point at a fresh empty directory'
    )
  })

  test('refuses a GH_CONFIG_DIR holding hosts.yml, even without gh', () => {
    const dir = tempDir('bombadil-gh-cfg-')
    writeFileSync(path.join(dir, 'hosts.yml'), 'github.com:\n  user: someone\n')
    expect(() => checkGhAuthIsolated({ GH_CONFIG_DIR: dir, PATH: '' })).toThrow(
      'refusing to start: GH_CONFIG_DIR contains hosts.yml'
    )
  })

  test('proceeds without gh on PATH: the server then cannot file issues', () => {
    expect(checkGhAuthIsolated({ GH_CONFIG_DIR: tempDir('bombadil-gh-cfg-'), PATH: '' })).toBe(
      'no-gh'
    )
    const dir = isolateGitHub({ PATH: tempDir('bombadil-empty-path-') })
    scratch.push(dir)
    expect(readdirSync(dir)).toEqual([])
    expect(GH_MISSING_MESSAGE).toBe('gh not on PATH: server cannot file issues')
  })

  test('still refuses a caller GH_CONFIG_DIR and hosts.yml when gh is missing', () => {
    expect(() => isolateGitHub({ GH_CONFIG_DIR: '/root/.config/gh', PATH: '' })).toThrow(
      'refusing to start: GH_CONFIG_DIR is set by the caller'
    )
    const dir = tempDir('bombadil-gh-cfg-')
    writeFileSync(path.join(dir, 'hosts.yml'), 'github.com:\n  user: someone\n')
    expect(() => checkGhAuthIsolated({ GH_CONFIG_DIR: dir, PATH: '' })).toThrow(
      'refusing to start: GH_CONFIG_DIR contains hosts.yml'
    )
  })

  test('refuses when `gh auth token` exits 0', () => {
    const env = {
      GH_CONFIG_DIR: tempDir('bombadil-gh-cfg-'),
      PATH: fakeGh('echo gho_fake; exit 0')
    }
    expect(() => checkGhAuthIsolated(env)).toThrow(
      'refusing to start: `gh auth token` succeeded under the server environment; unset GH_TOKEN and GH_CONFIG_DIR'
    )
  })

  test('refuses when `gh auth token` hangs past the timeout', () => {
    const env = { GH_CONFIG_DIR: tempDir('bombadil-gh-cfg-'), PATH: fakeGh('exec /bin/sleep 5') }
    expect(() => checkGhAuthIsolated(env, 200)).toThrow(
      'refusing to start: `gh auth token` did not finish within 200 ms under the server environment'
    )
  })

  test('with PATH unset, finds gh where execvp would (/bin:/usr/bin) and checks it', () => {
    // The server spawns `gh` by name; with PATH unset execvp falls back to its default path.
    const onDefaultPath = Bun.which('gh', { PATH: EXECVP_DEFAULT_PATH }) !== null
    const env = { GH_CONFIG_DIR: tempDir('bombadil-gh-cfg-') }
    expect(checkGhAuthIsolated(env)).toBe(onDefaultPath ? 'no-login' : 'no-gh')
    expect(EXECVP_DEFAULT_PATH).toBe('/bin:/usr/bin')
  })

  test('checks without GH_HOST, as the server runs: a host without a login cannot pass', () => {
    // This gh has a login for the default host only, as gh does with a caller GH_HOST elsewhere.
    const env = {
      GH_CONFIG_DIR: tempDir('bombadil-gh-cfg-'),
      GH_HOST: 'unauthed.example',
      PATH: fakeGh('[ -n "$GH_HOST" ] && exit 1; echo gho_fake; exit 0')
    }
    expect(() => checkGhAuthIsolated(env)).toThrow('`gh auth token` succeeded')
  })

  test('passes when `gh auth token` reports no login', () => {
    const env = { GH_CONFIG_DIR: tempDir('bombadil-gh-cfg-'), PATH: fakeGh('exit 1') }
    expect(checkGhAuthIsolated(env)).toBe('no-login')
  })

  test('isolateGitHub refuses a caller-set GH_CONFIG_DIR and never passes it through', () => {
    expect(() =>
      isolateGitHub({ GH_CONFIG_DIR: '/root/.config/gh', PATH: fakeGh('exit 1') })
    ).toThrow(
      'refusing to start: GH_CONFIG_DIR is set by the caller; unset it (run.ts always uses a fresh empty one)'
    )
  })

  test('isolateGitHub returns a fresh empty dir and checks it with blank tokens', () => {
    // The fake gh prints a token only when GH_TOKEN leaks through.
    const ghPath = fakeGh('[ -n "$GH_TOKEN" ] && exit 0; exit 1')
    const dir = isolateGitHub({ PATH: ghPath, GH_TOKEN: 'gho_leaked' })
    scratch.push(dir)
    expect(path.basename(dir).startsWith('bombadil-gh-')).toBe(true)
    expect(readdirSync(dir)).toEqual([])
  })

  test('isolateGitHub removes its dir when the check refuses', () => {
    const before = new Set(readdirSync(os.tmpdir()).filter((e) => e.startsWith('bombadil-gh-')))
    expect(() => isolateGitHub({ PATH: fakeGh('exit 0') })).toThrow('succeeded')
    const leaked = readdirSync(os.tmpdir()).filter(
      (e) => e.startsWith('bombadil-gh-') && !before.has(e) && existsSync(path.join(os.tmpdir(), e))
    )
    expect(leaked).toEqual([])
  })
})

describe('server environment and exit code', () => {
  test('strips inherited TROUPE_*/TERMUL_* and GitHub credentials, keeps the ones run.ts sets', () => {
    const env = buildServerEnv(
      {
        PATH: '/usr/bin',
        TROUPE_SERVER_UPDATE_ENABLED: '1',
        TROUPE_RUNE_WEB_DIR: '/x',
        TERMUL_SERVER_ALLOW_REMOTE_WRITES: '1',
        TROUPE_WEB_AUTH_TOKEN: 'inherited',
        GH_HOST: 'ghe.example',
        GH_TOKEN: 'gho_a',
        GITHUB_TOKEN: 'gho_b',
        GH_ENTERPRISE_TOKEN: 'gho_c',
        GITHUB_ENTERPRISE_TOKEN: 'gho_d',
        GH_CONFIG_DIR: '/root/.config/gh'
      },
      { homeDir: '/tmp/s/home', ghConfigDir: '/tmp/gh-fresh', token: 'run-token' }
    )
    expect(env).toEqual({
      PATH: '/usr/bin',
      GH_TOKEN: '',
      GITHUB_TOKEN: '',
      GH_ENTERPRISE_TOKEN: '',
      GITHUB_ENTERPRISE_TOKEN: '',
      SHELL: '/bin/bash',
      HOME: '/tmp/s/home',
      XDG_CONFIG_HOME: '/tmp/s/home/.config',
      XDG_DATA_HOME: '/tmp/s/home/.local/share',
      XDG_STATE_HOME: '/tmp/s/home/.local/state',
      XDG_CACHE_HOME: '/tmp/s/home/.cache',
      GH_CONFIG_DIR: '/tmp/gh-fresh',
      TROUPE_WEB_AUTH_TOKEN: 'run-token',
      RUST_LOG: 'termul_manager_lib=info'
    })
  })

  test('keeps the caller SHELL and sets one when unset, so the server can spawn agents', () => {
    const opts = { homeDir: '/tmp/s/home', ghConfigDir: '/tmp/gh', token: 't' }
    expect(buildServerEnv({ SHELL: '/usr/bin/zsh' }, opts).SHELL).toBe('/usr/bin/zsh')
    expect(buildServerEnv({}, opts).SHELL).toBe('/bin/bash')
  })

  test('exits 2 on unknown violations, and on a violation exit unless every parsed violation is known', () => {
    const trace = (dumped: boolean, violations: number, unknown: number, malformed = 0) => ({
      dumped,
      violations,
      unknown,
      malformed
    })
    expect(runExitCode(0, trace(true, 0, 0))).toBe(0)
    expect(runExitCode(0, trace(true, 3, 3))).toBe(2)
    expect(runExitCode(1, trace(true, 0, 0))).toBe(1)
    expect(runExitCode(2, trace(true, 4, 0))).toBe(0)
    expect(runExitCode(2, trace(true, 4, 1))).toBe(2)
    // The trace dump failed: nothing was parsed, so the violation is unknown.
    expect(runExitCode(2, trace(false, 0, 0))).toBe(2)
    // Bombadil found a violation but none was parsed (rows without a UiState count as unknown).
    expect(runExitCode(2, trace(true, 0, 0))).toBe(2)
    // A line that was not JSON may hold the violation.
    expect(runExitCode(2, trace(true, 2, 0, 1))).toBe(2)
  })
})

describe('trace dump and run outputs', () => {
  /** A fake `bombadil` whose `trace --json` prints `out` and exits `code`. */
  function fakeBombadil(out: string, code: number): string {
    const bin = path.join(tempDir('bombadil-fake-bin-'), 'bombadil')
    writeFileSync(bin, `#!/bin/sh\nprintf '%s' '${out}'\nexit ${code}\n`)
    chmodSync(bin, 0o755)
    return bin
  }

  test('a dump that exits non-zero is not dumped, even with complete lines on stdout', () => {
    const dir = tempDir('bombadil-dump-')
    const bin = path.join(dir, 'trace.bin')
    writeFileSync(bin, 'x')
    const partial = '{"index":0,"metadata":{}}\n{"index":1,"metadata":{}}\n'
    const jsonl = path.join(dir, 'trace.jsonl')
    expect(dumpTraceJsonl(fakeBombadil(partial, 1), bin, jsonl)).toBe(false)
    // The partial lines stay for inspection; the run still counts the trace as unread.
    expect(readFileSync(jsonl, 'utf8')).toBe(partial)
    expect(runExitCode(2, { dumped: false, violations: 0, unknown: 0, malformed: 0 })).toBe(2)
    const whole = path.join(dir, 'whole.jsonl')
    expect(dumpTraceJsonl(fakeBombadil(partial, 0), bin, whole)).toBe(true)
    expect(dumpTraceJsonl(fakeBombadil('', 0), path.join(dir, 'missing.bin'), jsonl)).toBe(false)
  })

  test('a run refuses an --out that holds any output already', () => {
    expect(runOutputFiles('/tmp/out').map((file) => path.basename(file))).toEqual([
      'trace.bin',
      'trace.jsonl',
      'states.jsonl',
      'escape-observations.jsonl',
      'server.log',
      'bombadil.log'
    ])
  })
})

test.skipIf(process.platform !== 'linux')(
  'agents a server spawned are found before it stops and stopped by PID after',
  async () => {
    // A stand-in server whose two children (agents) outlive it when it is killed.
    const server = Bun.spawn(['sh', '-c', 'sleep 30 & sleep 30 & wait'])
    await Bun.sleep(200)
    const agents = descendantPids(server.pid)
    expect(agents.length).toBe(2)
    server.kill('SIGKILL')
    await server.exited
    const alive = (pid: number) => {
      try {
        process.kill(pid, 0)
        return true
      } catch {
        return false
      }
    }
    expect(agents.every(alive)).toBe(true)
    await stopPids(agents, 1_000)
    expect(agents.some(alive)).toBe(false)
  }
)

describe('health wait', () => {
  test('fails when the spawned server has exited, even if another server answers', async () => {
    let probes = 0
    const probe = async () => {
      probes++
      return true
    }
    await expect(
      waitForHealth('http://127.0.0.1:8196', { serverExitCode: () => 101, probe })
    ).rejects.toThrow('troupe-server exited (code 101) before /health answered')
    expect(probes).toBe(0)
  })

  test('fails when the server exits while the probe is in flight', async () => {
    let exit: number | null = null
    const probe = async () => {
      exit = 1
      return true
    }
    await expect(
      waitForHealth('http://127.0.0.1:8196', { serverExitCode: () => exit, probe })
    ).rejects.toThrow('troupe-server exited (code 1) before /health answered')
  })

  test('returns once health answers while the server runs', async () => {
    let calls = 0
    const probe = async () => ++calls >= 2
    await waitForHealth('http://127.0.0.1:8196', { serverExitCode: () => null, probe })
    expect(calls).toBe(2)
  })
})

describe('Report a bug default-action guard', () => {
  const cancel = { tag: 'button', accessibleName: 'Cancel' }
  const rect = { left: 900, top: 700, right: 1000, bottom: 740 }

  test('drops every default click on Rune while Report a bug is open', () => {
    const state = { client: 'rune' as const, dialog: 'Report a bug' }
    expect(
      isDefaultActionAllowed({ kind: 'click', fingerprint: cancel, x: 100, y: 100 }, state, [])
    ).toBe(false)
    expect(
      isDefaultActionAllowed(
        { kind: 'click', fingerprint: {}, x: [0, 1280], y: [0, 800] },
        state,
        []
      )
    ).toBe(false)
    expect(isDefaultActionAllowed({ kind: 'key', code: 27 }, state, [])).toBe(true)
    expect(isDefaultActionAllowed({ kind: 'key', code: 13 }, state, [])).toBe(false)
    // Space presses a focused Submit as Enter does.
    expect(isDefaultActionAllowed({ kind: 'key', code: 32 }, state, [])).toBe(false)
    expect(isDefaultActionAllowed({ kind: 'other' }, state, [])).toBe(true)
  })

  test('keeps Rune default clicks when the dialog is closed or another dialog is open', () => {
    expect(
      isDefaultActionAllowed(
        { kind: 'click', fingerprint: cancel, x: 100, y: 100 },
        { client: 'rune', dialog: null },
        []
      )
    ).toBe(true)
    expect(
      isDefaultActionAllowed(
        { kind: 'click', fingerprint: cancel, x: 100, y: 100 },
        { client: 'rune', dialog: 'Preferences' },
        []
      )
    ).toBe(true)
  })

  test('on React drops Submit by name or box, keeps other clicks', () => {
    const state = { client: 'react' as const, dialog: 'Report a bug' }
    expect(
      isDefaultActionAllowed({ kind: 'click', fingerprint: cancel, x: 100, y: 100 }, state, [rect])
    ).toBe(true)
    expect(
      isDefaultActionAllowed({ kind: 'click', fingerprint: cancel, x: 899, y: 741 }, state, [rect])
    ).toBe(false)
    // `accessibleName` "" falls back to the text content (the `||` fix).
    expect(
      isDefaultActionAllowed(
        {
          kind: 'click',
          fingerprint: { tag: 'button', accessibleName: '', textContent: 'Submit report' },
          x: 10,
          y: 10
        },
        state,
        []
      )
    ).toBe(false)
  })
})

describe('click names use the snapshot normalization', () => {
  test('fingerprintControl maps roles and strips (active) like UiState', () => {
    expect(
      fingerprintControl({ tag: 'button', accessible_name: 'Project: alpha (active)' })
    ).toEqual({
      role: 'button',
      name: 'Project: alpha'
    })
    expect(
      fingerprintControl({ tag: 'button', accessibleName: '', textContent: '  Submit\n report ' })
    ).toEqual({
      role: 'button',
      name: 'Submit report'
    })
    expect(
      fingerprintControl({ tag: 'input', input_type: 'checkbox', accessible_name: 'Notify' })
    ).toEqual({
      role: 'checkbox',
      name: 'Notify'
    })
    expect(fingerprintControl({ tag: 'div', role: 'Tab', text_content: 'Changes' })).toEqual({
      role: 'tab',
      name: 'Changes'
    })
    expect(fingerprintControl({ tag: 'a', href: '#/x', text_content: 'createHashRouter' })).toEqual(
      {
        role: 'link',
        name: 'createHashRouter'
      }
    )
  })

  test('recorded clicks print the normalized UiState key', () => {
    expect(
      formatAction({
        Click: {
          fingerprint: {
            accessible_name: 'Project: alpha (active)',
            tag: 'button',
            input_type: 'button'
          },
          point: { x: 124, y: 242 }
        }
      })
    ).toBe('Click(button, "Project: alpha")')
    expect(
      formatAction({ Click: { fingerprint: { tag: 'div' }, point: { x: 1.4, y: 2.6 } } })
    ).toBe('Click(1, 3)')
  })
})

describe('composer, non-chat surface, focus and dialog count', () => {
  test('a display:none composer does not count', () => {
    const hidden = dom(
      '<main><div data-composer-editor="true" style="display:none"></div><button style="display:none">Send message</button></main>'
    )
    expect(hasVisibleComposer(hidden.document, hidden.window)).toBe(false)
    const shown = dom('<main><div data-composer-editor="true"></div></main>')
    expect(hasVisibleComposer(shown.document, shown.window)).toBe(true)
    const button = dom('<main><button aria-label="Send message" disabled></button></main>')
    expect(hasVisibleComposer(button.document, button.window)).toBe(true)
    const bySubstring = dom('<main><button>Resend message now</button></main>')
    expect(hasVisibleComposer(bySubstring.document, bySubstring.window)).toBe(false)
  })

  test('the real captures have a visible composer', () => {
    for (const [file, url] of [
      ['react-alpha-chat.dom', 'http://127.0.0.1:8196/#/c/chat-2647487-1'],
      ['rune-alpha-chat.dom', 'http://127.0.0.1:8196/rune/#/c/chat-2647487-1']
    ] as const) {
      const { document, window } = dom(readFileSync(path.join(FIXTURES_DIR, file), 'utf8'), url)
      expect(hasVisibleComposer(document, window)).toBe(true)
      expect(nonChatSurfaceActive(document, window)).toBe(false)
    }
  })

  test('non-chat surfaces are detected through normalized visible controls', () => {
    const settings = dom('<main><button> Back   to app </button></main>')
    expect(nonChatSurfaceActive(settings.document, settings.window)).toBe(true)
    const terminalTab = dom('<div role="tab" aria-selected="true">Terminal 1</div>')
    expect(nonChatSurfaceActive(terminalTab.document, terminalTab.window)).toBe(true)
    const idleTab = dom('<div role="tab" aria-selected="false">Terminal 1</div>')
    expect(nonChatSurfaceActive(idleTab.document, idleTab.window)).toBe(false)
  })

  test('focus is a control role or null', () => {
    const onDialog = dom(
      '<div role="dialog" aria-label="Agent launcher" tabindex="-1"><button>Close</button></div>'
    )
    ;(onDialog.document.querySelector('[role="dialog"]') as HTMLElement).focus()
    expect(snapshotUi(onDialog.document, onDialog.window).focus).toBe(null)
    const onApp = dom('<div role="application" tabindex="0"></div>')
    ;(onApp.document.querySelector('[role="application"]') as HTMLElement).focus()
    expect(snapshotUi(onApp.document, onApp.window).focus).toBe(null)
    const onButton = dom('<button>Close</button>')
    ;(onButton.document.querySelector('button') as HTMLElement).focus()
    expect(snapshotUi(onButton.document, onButton.window).focus).toBe('button')
  })
})

test('a non-string captured console entry makes the violation unknown', () => {
  const known = 'Failed to load terminal layout: Key not found: terminals/example'
  const violation = (value: unknown) => ({
    name: 'noConsoleErrors',
    violation: { snapshots: [{ name: 'consoleErrors', value }] }
  })
  expect(isKnownConsoleViolation(violation([{ message: known }]))).toBe(true)
  expect(
    isKnownConsoleViolation(violation([{ message: known }, { message: { text: 'boom' } }]))
  ).toBe(false)
  expect(isKnownConsoleViolation(violation([{ message: known }, null]))).toBe(false)
  expect(isKnownConsoleViolation(violation([{ message: known }, 'raw string']))).toBe(false)
  expect(isKnownConsoleViolation(violation({ message: known }))).toBe(false)
})

test('a violation on a row without a UiState is counted as unknown', () => {
  const violation = { name: 'chatRouteHasComposer', violation: { Always: {} } }
  const row = JSON.stringify({
    index: 1,
    metadata: { timestamp: 1, action: null, snapshots: [], violations: [violation] }
  })
  const result = convertTraceJsonl(`${row}\n{"truncated`)
  expect([result.written, result.skipped, result.malformed]).toEqual([0, 2, 1])
  expect([result.violations, result.unknown]).toEqual([1, 1])
})

test('runs the native Bombadil binary, not the Node shim that drops signals', () => {
  const repo = tempDir('bombadil-repo-')
  const binDir = path.join(repo, 'node_modules/@antithesishq/bombadil/binaries')
  mkdirSync(binDir, { recursive: true })
  mkdirSync(path.join(repo, 'node_modules/.bin'), { recursive: true })
  writeFileSync(path.join(repo, 'node_modules/.bin/bombadil'), '')
  expect(resolveBombadilBinary(repo, 'linux', 'x64')).toBe(
    path.join(repo, 'node_modules/.bin/bombadil')
  )
  writeFileSync(path.join(binDir, 'bombadil-linux-x64'), '')
  expect(resolveBombadilBinary(repo, 'linux', 'x64')).toBe(path.join(binDir, 'bombadil-linux-x64'))
  expect(resolveBombadilBinary(repo, 'win32', 'x64')).toBe(
    path.join(repo, 'node_modules/.bin/bombadil')
  )
})
