import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { runCommand } from './command-engine'
import { listUnresolvedCommands } from './command-journal'
import {
  __resetHostAuthenticationForTesting,
  activateAuthenticatedHost,
  setActiveHostId,
  switchHost
} from './host-context'

vi.mock('./tauri-runtime', () => ({ isTauriContext: () => false }))
vi.mock('./log-api', () => ({ logFrontendError: vi.fn() }))

beforeEach(() => {
  __resetHostAuthenticationForTesting()
  sessionStorage.clear()
})

afterEach(() => {
  __resetHostAuthenticationForTesting()
  sessionStorage.clear()
})

it('resolves the barrier immediately without a saved remote host and does not drive transport connect', async () => {
  const send = vi.fn(async () => 'ok')
  const run = await runCommand({ kind: 'close_session', entityKey: 'c1', delaysMs: [0], send })
  expect(run.result).toBe('ok')
  expect(send).toHaveBeenCalledOnce()
})

it('holds a pre-auth command for restored A until A authenticates, then journals under A', async () => {
  setActiveHostId('A')
  let commandIdSeen = ''
  const send = vi.fn(async (call: { commandId?: string }) => {
    commandIdSeen = call.commandId ?? ''
    expect(JSON.parse(sessionStorage.getItem('troupe-host:A:termul.commandJournal')!)).toHaveLength(
      1
    )
  })
  const pending = runCommand({ kind: 'close_session', entityKey: 'c1', delaysMs: [0], send })
  await Promise.resolve()
  expect(send).not.toHaveBeenCalled()
  expect(listUnresolvedCommands()).toEqual([])
  expect(activateAuthenticatedHost('A')).toBe(true)
  await pending
  expect(send).toHaveBeenCalledOnce()
  expect(commandIdSeen).not.toBe('')
})

it('never journals a pre-auth command for restored A when auth reports B; a fresh B page journals under B', async () => {
  setActiveHostId('A')
  const staleSend = vi.fn(async () => {})
  void runCommand({ kind: 'close_session', entityKey: 'c1', send: staleSend })
  await Promise.resolve()
  expect(activateAuthenticatedHost('B')).toBe(false)
  expect(listUnresolvedCommands()).toEqual([])
  expect(sessionStorage.getItem('troupe-host:A:termul.commandJournal')).toBeNull()
  expect(staleSend).not.toHaveBeenCalled()

  // A reload starts with a new authentication barrier; the old page never resumes.
  __resetHostAuthenticationForTesting()
  setActiveHostId('B')
  expect(activateAuthenticatedHost('B')).toBe(true)
  const send = vi.fn(async () => {
    expect(sessionStorage.getItem('troupe-host:A:termul.commandJournal')).toBeNull()
    expect(JSON.parse(sessionStorage.getItem('troupe-host:B:termul.commandJournal')!)).toHaveLength(
      1
    )
  })
  await runCommand({ kind: 'close_session', entityKey: 'c1', send })
  expect(send).toHaveBeenCalledOnce()
  expect(staleSend).not.toHaveBeenCalled()
})

it('never mints a command once a host-switch reload is pending', async () => {
  const originalLocation = window.location
  const reload = vi.fn()
  Object.defineProperty(window, 'location', {
    configurable: true,
    value: { ...originalLocation, reload }
  })
  try {
    switchHost('B')
    const send = vi.fn(async () => {})
    void runCommand({ kind: 'close_session', entityKey: 'c1', send })
    await Promise.resolve()
    await Promise.resolve()
    expect(send).not.toHaveBeenCalled()
    expect(listUnresolvedCommands()).toEqual([])
    expect(reload).toHaveBeenCalledOnce()
  } finally {
    Object.defineProperty(window, 'location', { configurable: true, value: originalLocation })
  }
})
