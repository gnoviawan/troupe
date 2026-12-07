import { expect, it, vi } from 'vitest'
import { runCommand } from './command-engine'
import { listUnresolvedCommands } from './command-journal'
import {
  __resetHostAuthenticationForTesting,
  activateAuthenticatedHost,
  setActiveHostId
} from './host-context'

const connect = vi.fn(async () => {})
vi.mock('./tauri-runtime', () => ({ isTauriContext: () => false }))
vi.mock('./acp-transport', async (original) => ({
  ...(await original<typeof import('./acp-transport')>()),
  getAcpTransport: () => ({ connect })
}))
vi.mock('./log-api', () => ({ logFrontendError: vi.fn() }))

it('never journals a pre-auth command for restored A when auth reports B; a fresh B page journals under B', async () => {
  sessionStorage.clear()
  __resetHostAuthenticationForTesting()
  setActiveHostId('A')
  const staleSend = vi.fn(async () => {})
  void runCommand({ kind: 'close_session', entityKey: 'c1', send: staleSend })
  await vi.waitFor(() => expect(connect).toHaveBeenCalledOnce())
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
