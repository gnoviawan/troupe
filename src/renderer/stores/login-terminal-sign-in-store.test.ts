import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useAcpStore } from '@/stores/acp-store'
import {
  beginLoginTerminalSignIn,
  useLoginTerminalSignInStore
} from './login-terminal-sign-in-store'

const mocks = vi.hoisted(() => ({
  onExit: vi.fn(),
  getExitCode: vi.fn(),
  toastError: vi.fn(),
  log: vi.fn((_entry: { level: string; source: string; message: string }) => Promise.resolve()),
  renew: vi.fn((_configId: string, _projectId: string) => {})
}))

vi.mock('@/stores/acp-store', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/stores/acp-store')>()),
  renewAgentCredentials: mocks.renew
}))

vi.mock('@/lib/terminal-api', () => ({
  terminalApi: { onExit: mocks.onExit, getExitCode: mocks.getExitCode }
}))
vi.mock('sonner', () => ({ toast: { error: mocks.toastError } }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: mocks.log }))

const initialAcp = useAcpStore.getState()
const authenticateAgent = vi.fn((_agentId: string, _methodId: string) => Promise.resolve())
const detachAgentForNewCredentials = vi.fn((_configId: string, _cwd: string) => {})
let exitListeners: Array<(id: string, code: number) => void> = []
const emitExit = (id: string, code: number): void => {
  for (const listener of [...exitListeners]) listener(id, code)
}
const begin = (onSignedIn = vi.fn()) =>
  beginLoginTerminalSignIn({
    agentId: 'agent-live',
    methodId: 'terminal-login',
    agentName: 'Devin',
    configId: 'devin-config',
    cwd: '/w/alpha',
    projectId: 'p-alpha',
    onSignedIn
  })

describe('beginLoginTerminalSignIn', () => {
  beforeEach(() => {
    useLoginTerminalSignInStore.setState({ byAgent: {} })
    exitListeners = []
    authenticateAgent.mockReset().mockResolvedValue(undefined)
    detachAgentForNewCredentials.mockReset()
    mocks.renew.mockReset()
    mocks.toastError.mockReset()
    mocks.log.mockClear()
    mocks.onExit.mockReset().mockImplementation((cb: (id: string, code: number) => void) => {
      exitListeners.push(cb)
      return () => {
        exitListeners = exitListeners.filter((l) => l !== cb)
      }
    })
    mocks.getExitCode.mockReset().mockResolvedValue({ success: true, data: null })
    useAcpStore.setState({ authenticateAgent, detachAgentForNewCredentials } as never)
  })
  afterEach(() => {
    useAcpStore.setState(initialAcp, true)
  })

  it('records the sign-in by agent, then its pty, and refuses a second one', async () => {
    const watch = begin()
    expect(useLoginTerminalSignInStore.getState().byAgent['agent-live']).toEqual({
      agentId: 'agent-live',
      methodId: 'terminal-login',
      agentName: 'Devin',
      ptyId: null
    })
    expect(begin()).toBeNull()
    expect(mocks.onExit).toHaveBeenCalledTimes(1)

    await watch?.attach('pty-1')
    expect(useLoginTerminalSignInStore.getState().byAgent['agent-live']?.ptyId).toBe('pty-1')
  })

  it('handles an exit seen before attach names its pty, and ignores other ptys', async () => {
    // getExitCode records no marker for a directly spawned login process.
    const onSignedIn = vi.fn()
    const watch = begin(onSignedIn)
    emitExit('pty-other', 0)
    emitExit('pty-1', 0)
    expect(authenticateAgent).not.toHaveBeenCalled()

    await watch?.attach('pty-1')
    await vi.waitFor(() => expect(onSignedIn).toHaveBeenCalledTimes(1))
    expect(detachAgentForNewCredentials).toHaveBeenCalledTimes(1)
    expect(mocks.getExitCode).not.toHaveBeenCalled()
    expect(useLoginTerminalSignInStore.getState().byAgent).toEqual({})
    expect(exitListeners).toHaveLength(0)
  })

  it('clears the sign-in on a non-zero exit before attach', async () => {
    const watch = begin()
    emitExit('pty-1', 1)
    await watch?.attach('pty-1')

    expect(useLoginTerminalSignInStore.getState().byAgent).toEqual({})
    expect(mocks.toastError).toHaveBeenCalledWith('Devin sign-in exited with code 1.')
    expect(begin()).not.toBeNull()
  })

  it('ignores exits of other ptys after attach', async () => {
    const onSignedIn = vi.fn()
    const watch = begin(onSignedIn)
    await watch?.attach('pty-1')
    emitExit('pty-other', 0)
    expect(detachAgentForNewCredentials).not.toHaveBeenCalled()

    emitExit('pty-1', 0)
    await vi.waitFor(() => expect(onSignedIn).toHaveBeenCalledTimes(1))
    expect(useLoginTerminalSignInStore.getState().byAgent).toEqual({})
    expect(exitListeners).toHaveLength(0)
  })

  it('reconnects on exit 0: detaches the old process and re-prepares, never sending authenticate', async () => {
    // ACP terminal auth: the client MUST NOT pass a terminal method to
    // `authenticate`; it reconnects and initializes again (#2951).
    const onSignedIn = vi.fn()
    await begin(onSignedIn)?.attach('pty-1')

    emitExit('pty-1', 0)
    expect(detachAgentForNewCredentials).toHaveBeenCalledWith('devin-config', '/w/alpha')
    // A warm spawn that started before the login ended must not become the next process.
    expect(mocks.renew).toHaveBeenCalledWith('devin-config', 'p-alpha')
    expect(mocks.renew.mock.invocationCallOrder[0]).toBeLessThan(
      onSignedIn.mock.invocationCallOrder[0]
    )
    expect(authenticateAgent).not.toHaveBeenCalled()
    expect(onSignedIn).toHaveBeenCalledTimes(1)
    expect(detachAgentForNewCredentials.mock.invocationCallOrder[0]).toBeLessThan(
      onSignedIn.mock.invocationCallOrder[0]
    )
    expect(exitListeners).toHaveLength(0)
    expect(useLoginTerminalSignInStore.getState().byAgent).toEqual({})
    expect(begin()).not.toBeNull()
    const messages = mocks.log.mock.calls.map(([entry]) => entry.message)
    expect(messages).toContain(
      'Signed in to agent-live through the login terminal; reconnecting with a fresh agent process'
    )
  })

  it('still releases and re-prepares when detaching throws', () => {
    detachAgentForNewCredentials.mockImplementation(() => {
      throw new Error('store unavailable')
    })
    const onSignedIn = vi.fn()
    const watch = begin(onSignedIn)
    emitExit('pty-1', 0)
    return expect(watch?.attach('pty-1'))
      .rejects.toThrow('store unavailable')
      .then(() => {
        expect(onSignedIn).toHaveBeenCalledTimes(1)
        expect(useLoginTerminalSignInStore.getState().byAgent).toEqual({})
      })
  })

  it('handles an exit once when the listener and the poll both see it', async () => {
    mocks.getExitCode.mockResolvedValue({ success: true, data: 0 })
    const onSignedIn = vi.fn()
    const watch = begin(onSignedIn)
    await watch?.attach('pty-1')
    emitExit('pty-1', 0)

    await vi.waitFor(() => expect(onSignedIn).toHaveBeenCalledTimes(1))
    expect(detachAgentForNewCredentials).toHaveBeenCalledTimes(1)
  })

  it('abandon forgets the sign-in without running it, so a new one can start', () => {
    const onSignedIn = vi.fn()
    begin(onSignedIn)?.abandon()

    expect(useLoginTerminalSignInStore.getState().byAgent).toEqual({})
    expect(exitListeners).toHaveLength(0)
    expect(onSignedIn).not.toHaveBeenCalled()
    expect(begin()).not.toBeNull()
  })

  it('logs the boundary without the method env or any credentials', async () => {
    await begin()?.attach('pty-1')
    emitExit('pty-1', 3)

    const messages = mocks.log.mock.calls.map(([entry]) => entry.message)
    expect(messages).toEqual([
      "Opening a login terminal for agent-live with method 'terminal-login'",
      "Login terminal pty-1 for agent-live ('terminal-login') exited with code 3"
    ])
    expect(mocks.toastError).toHaveBeenCalledWith('Devin sign-in exited with code 3.')
  })
})
