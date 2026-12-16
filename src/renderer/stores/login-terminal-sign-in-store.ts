import { toast } from 'sonner'
import { create } from 'zustand'
import { logFrontendError } from '@/lib/log-api'
import { terminalApi } from '@/lib/terminal-api'
import { renewAgentCredentials, useAcpStore } from '@/stores/acp-store'

/**
 * A terminal sign-in method's login terminal, from the press until its
 * process exits (spec-acp-terminal-auth). Kept here, not in the component
 * that pressed it: the model selector popover and the phone setup sheet can
 * close while the login still runs, and its exit must still sign the agent in
 * (issue #1648).
 */
export interface LoginTerminalSignIn {
  /** The live agent that advertised the method. */
  agentId: string
  methodId: string
  agentName: string
  /** The login terminal's PTY; null while it is still spawning. */
  ptyId: string | null
}

interface LoginTerminalSignInState {
  /** Running terminal sign-ins by live agent id: one per agent at a time. */
  byAgent: Record<string, LoginTerminalSignIn>
}

export const useLoginTerminalSignInStore = create<LoginTerminalSignInState>(() => ({
  byAgent: {}
}))

/** Controls for one running terminal sign-in, returned by {@link beginLoginTerminalSignIn}. */
export interface LoginTerminalWatch {
  /** The login terminal spawned: watch its PTY and handle an exit that already happened. */
  attach: (ptyId: string) => Promise<void>
  /** The login terminal never opened: forget the sign-in without running it. */
  abandon: () => void
}

const SOURCE = 'agentSignIn.loginTerminal'

/**
 * Start watching a login terminal for one agent. The exit listener is
 * registered before the caller spawns the terminal, so an exit that lands
 * while the spawn is in flight is buffered by PTY id and handled by
 * `attach`; `attach` then polls the recorded exit code once for an exit
 * before the listener attached.
 *
 * Exit 0 reconnects, as ACP's terminal auth requires (#2951): the agent
 * process that advertised the method is detached so the next prepare spawns
 * and initializes a fresh one, which reads the credentials the login just
 * wrote. The client must NOT send a terminal method to `authenticate`: the
 * login ran in a separate process, and a running agent need not reload its
 * credentials (OpenCode 2 keeps answering `auth_required`). `onSignedIn`
 * (re-prepare, read the models again) then runs whether or not the surface
 * that started it is still mounted, so it must only reach stores. Any other
 * exit code shows a toast. Returns null when a sign-in for this agent is already running, so
 * a second press, from any surface, never opens a second login terminal.
 */
export function beginLoginTerminalSignIn(opts: {
  agentId: string
  methodId: string
  agentName: string
  /** The agent's config, folder and project: whose process is replaced on success. */
  configId: string
  cwd: string
  projectId: string
  onSignedIn: () => void
}): LoginTerminalWatch | null {
  const { agentId, methodId, agentName, configId, cwd, projectId, onSignedIn } = opts
  if (useLoginTerminalSignInStore.getState().byAgent[agentId]) {
    void logFrontendError({
      level: 'info',
      source: SOURCE,
      message: `A login terminal for ${agentId} is already open; not opening another`
    })
    return null
  }

  let entry: LoginTerminalSignIn = { agentId, methodId, agentName, ptyId: null }
  let done = false
  // Exits seen while the spawn is in flight, before `attach` names our PTY.
  const earlyExits = new Map<string, number>()
  const unlisten = terminalApi.onExit((id, exitCode) => {
    if (entry.ptyId === null) {
      if (!done) earlyExits.set(id, exitCode)
      return
    }
    if (id !== entry.ptyId) return
    handleExit(exitCode)
  })

  const put = (next: LoginTerminalSignIn): void => {
    entry = next
    useLoginTerminalSignInStore.setState((s) => ({ byAgent: { ...s.byAgent, [agentId]: next } }))
  }
  const stopWatching = (): void => {
    done = true
    unlisten()
    earlyExits.clear()
  }
  const release = (): void => {
    useLoginTerminalSignInStore.setState((s) => {
      // Only drop this sign-in's own record.
      if (s.byAgent[agentId] !== entry) return s
      const { [agentId]: _finished, ...rest } = s.byAgent
      return { byAgent: rest }
    })
  }
  // The listener and the post-spawn exit-code poll can both observe the same
  // exit: handle it once.
  function handleExit(exitCode: number): void {
    if (done) return
    stopWatching()
    void logFrontendError({
      level: exitCode === 0 ? 'info' : 'warn',
      source: SOURCE,
      message: `Login terminal ${entry.ptyId} for ${agentId} ('${methodId}') exited with code ${exitCode}`
    })
    if (exitCode !== 0) {
      release()
      toast.error(`${agentName} sign-in exited with code ${exitCode}.`)
      return
    }
    // Reconnect (ACP terminal auth): keep the old process for its live chats
    // under a detached key, so the next prepare spawns a fresh agent that
    // initializes with the new credentials. No `authenticate` is sent. The
    // credential epoch moves too: a warm spawn that started before the login
    // ended then neither joins the next prepare nor keeps the reuse key.
    try {
      renewAgentCredentials(configId, projectId)
      useAcpStore.getState().detachAgentForNewCredentials(configId, cwd)
      void logFrontendError({
        level: 'info',
        source: SOURCE,
        message: `Signed in to ${agentId} through the login terminal; reconnecting with a fresh agent process`
      })
    } finally {
      release()
      onSignedIn()
    }
  }

  put(entry)
  void logFrontendError({
    level: 'info',
    source: SOURCE,
    message: `Opening a login terminal for ${agentId} with method '${methodId}'`
  })

  return {
    attach: async (ptyId) => {
      if (done) return
      put({ ...entry, ptyId })
      const earlyExit = earlyExits.get(ptyId)
      earlyExits.clear()
      if (earlyExit !== undefined) {
        handleExit(earlyExit)
        return
      }
      const exitResult = await terminalApi.getExitCode(ptyId)
      if (exitResult.success && exitResult.data !== null) handleExit(exitResult.data)
    },
    abandon: () => {
      if (done) return
      stopWatching()
      release()
      void logFrontendError({
        level: 'warn',
        source: SOURCE,
        message: `Login terminal for ${agentId} ('${methodId}') did not open`
      })
    }
  }
}
