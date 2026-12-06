import { renderHook, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

// Records of continuity events so the resume boundaries (R6) are asserted as
// regression gates.
const events: { name: string; terminalId?: string; details?: Record<string, unknown> }[] = []

const transportMocks = {
  fetchSessionCursor: vi.fn(),
  seedSessionCursor: vi.fn()
}

const state: {
  sessionIndex: Array<{
    id: string
    agentId: string
    agentConfigId?: string
    cwd: string
    projectId: string
    status: 'initializing' | 'active' | 'error' | 'closed'
  }>
  openHistorySession: ReturnType<typeof vi.fn>
  flushLiveSessionSaves: ReturnType<typeof vi.fn>
  sessions: Record<string, { status: string; projectId?: string }>
  launchingSessionIds: Record<string, true>
} = {
  sessionIndex: [],
  openHistorySession: vi.fn(),
  flushLiveSessionSaves: vi.fn(),
  sessions: {},
  launchingSessionIds: {}
}

vi.mock('@/stores/acp-store', () => ({
  // zustand `useStore(selector)` shape + `.getState()` accessor.
  useAcpStore: Object.assign((selector: (s: typeof state) => unknown) => selector(state), {
    getState: () => state
  })
}))

vi.mock('@/stores/project-store', () => ({
  useProjectStore: Object.assign(
    (selector: (s: { activeProjectId: string }) => unknown) => selector({ activeProjectId: 'p1' }),
    { getState: () => ({ activeProjectId: 'p1' }) }
  )
}))

vi.mock('@/lib/acp-transport', () => ({
  getAcpTransport: () => transportMocks
}))

vi.mock('@/lib/log-api', () => ({
  logFrontendError: vi.fn().mockResolvedValue(undefined)
}))

vi.mock('@/lib/terminal-continuity-instrumentation', () => ({
  getOrCreateProjectContinuityCorrelation: vi.fn().mockReturnValue('corr-1'),
  recordTerminalContinuityEvent: vi.fn(
    (event: { name: string; terminalId?: string; details?: Record<string, unknown> }) => {
      events.push(event)
      return { ...event, timestamp: new Date().toISOString() }
    }
  )
}))

import { useChatActivityStore } from '@/stores/chat-activity-store'
import { useAcpSessionResume } from './use-acp-session-resume'

function eligibleSession(overrides: Partial<(typeof state.sessionIndex)[number]> = {}) {
  return {
    id: 's1',
    agentId: 'agent-1',
    agentConfigId: 'config:claude',
    cwd: '/repo',
    projectId: 'p1',
    status: 'active' as const,
    ...overrides
  }
}

describe('useAcpSessionResume — refresh reattachment (R1/R2/R6)', () => {
  beforeEach(() => {
    events.length = 0
    transportMocks.fetchSessionCursor.mockReset()
    transportMocks.seedSessionCursor.mockReset()
    state.openHistorySession.mockReset()
    state.flushLiveSessionSaves.mockReset()
    state.sessionIndex = []
    state.sessions = {}
    state.launchingSessionIds = {}
    useChatActivityStore.setState({ viewing: [] })
  })

  it('resumes the chat on screen before chats in hidden tabs', async () => {
    state.sessionIndex = [
      eligibleSession({ id: 's1' }),
      eligibleSession({ id: 's2' }),
      eligibleSession({ id: 's3' })
    ]
    useChatActivityStore.setState({ viewing: ['s3'] })
    state.openHistorySession.mockImplementation(async (id: string) => {
      state.sessions = { ...state.sessions, [id]: { status: 'active' } }
    })

    renderHook(() => useAcpSessionResume())

    await waitFor(() => expect(state.openHistorySession).toHaveBeenCalledTimes(3))
    expect(state.openHistorySession.mock.calls.map(([id]) => id)).toEqual(['s3', 's1', 's2'])
  })

  it('does not restart the loop when the index changes but the chats to resume do not', async () => {
    state.sessionIndex = [eligibleSession({ id: 's1' })]
    let release: () => void = () => {}
    state.openHistorySession.mockImplementation(
      (id: string) =>
        new Promise<void>((resolve) => {
          release = () => {
            state.sessions = { ...state.sessions, [id]: { status: 'active' } }
            resolve()
          }
        })
    )
    const view = renderHook(() => useAcpSessionResume())
    await waitFor(() => expect(state.openHistorySession).toHaveBeenCalledTimes(1))
    // A persist replaces the index (here: another project's chat changed).
    state.sessionIndex = [...state.sessionIndex, eligibleSession({ id: 'other', projectId: 'p2' })]
    view.rerender()
    release()
    await waitFor(() =>
      expect(events.some((e) => e.name === 'acp-resume-succeeded' && e.terminalId === 's1')).toBe(
        true
      )
    )
  })

  it('resumes a still-running turn with the server cursor + records succeeded', async () => {
    state.sessionIndex = [eligibleSession()]
    transportMocks.fetchSessionCursor.mockResolvedValue({ lastSeq: 7, logEpoch: 'epoch-1' })
    state.openHistorySession.mockImplementation(async () => {
      state.sessions = { s1: { status: 'active' } }
    })

    renderHook(() => useAcpSessionResume())

    await waitFor(() => {
      expect(state.openHistorySession).toHaveBeenCalledWith('s1')
    })
    // R2: server-authoritative cursor seeded before resume (web parity).
    expect(transportMocks.fetchSessionCursor).toHaveBeenCalledWith('s1')
    expect(transportMocks.seedSessionCursor).toHaveBeenCalledWith('s1', {
      lastSeq: 7,
      logEpoch: 'epoch-1'
    })
    expect(events.find((e) => e.name === 'acp-resume-attempted')?.terminalId).toBe('s1')
    expect(events.find((e) => e.name === 'acp-resume-succeeded')?.terminalId).toBe('s1')
    expect(events.some((e) => e.name === 'acp-resume-skipped')).toBe(false)
  })

  it('records skipped (no throw) when the agent has exited / capability is absent', async () => {
    // `openHistorySession` rejects (agent exited, no resume capability, or
    // spawn failed) → read-only local, no spawn.
    state.sessionIndex = [eligibleSession()]
    transportMocks.fetchSessionCursor.mockResolvedValue({ lastSeq: 3, logEpoch: null })
    state.openHistorySession.mockRejectedValue(new Error('resume not supported'))

    renderHook(() => useAcpSessionResume())

    await waitFor(() => {
      expect(events.some((e) => e.name === 'acp-resume-skipped')).toBe(true)
    })
    expect(events.some((e) => e.name === 'acp-resume-succeeded')).toBe(false)
    expect(state.openHistorySession).toHaveBeenCalledTimes(1)
    // Hook never throws on the bootstrap path (best-effort).
    expect(events.find((e) => e.name === 'acp-resume-skipped')?.terminalId).toBe('s1')
  })

  it('records skipped (not succeeded) when openHistorySession resolves but session stays closed (local strategy)', async () => {
    state.sessionIndex = [eligibleSession()]
    transportMocks.fetchSessionCursor.mockResolvedValue({ lastSeq: 0, logEpoch: null })
    state.openHistorySession.mockResolvedValue(undefined)
    state.sessions = { s1: { status: 'closed' } }

    renderHook(() => useAcpSessionResume())

    await waitFor(() => {
      expect(events.some((e) => e.name === 'acp-resume-skipped')).toBe(true)
    })
    expect(events.some((e) => e.name === 'acp-resume-succeeded')).toBe(false)
    expect(state.openHistorySession).toHaveBeenCalledTimes(1)
  })

  it('does not auto-resume a persisted error session — a dead turn has no agent worth spawning for', async () => {
    // A crash mid-turn persists `status: 'error'`; bootstrap-resuming it
    // would cold-spawn an agent for every dead chat in history on each
    // reload. An open restored tab self-loads via AgentChatPanel's mount
    // effect, so the bootstrap path must leave it alone.
    state.sessionIndex = [
      eligibleSession({ id: 's-dead', status: 'error' }),
      eligibleSession({ id: 's-live' })
    ]
    transportMocks.fetchSessionCursor.mockResolvedValue({ lastSeq: 1, logEpoch: null })
    state.openHistorySession.mockImplementation(async (id: string) => {
      state.sessions = { ...state.sessions, [id]: { status: 'active' } }
    })

    renderHook(() => useAcpSessionResume())

    await waitFor(() => {
      expect(state.openHistorySession).toHaveBeenCalledWith('s-live')
    })
    expect(state.openHistorySession).not.toHaveBeenCalledWith('s-dead')
    expect(events.some((e) => e.name === 'acp-resume-attempted' && e.terminalId === 's-dead')).toBe(
      false
    )
  })

  it('honors the project scope + skips closed chats', async () => {
    state.sessionIndex = [
      eligibleSession({ id: 'in-project', status: 'active' }),
      eligibleSession({ id: 'other-project', projectId: 'p2' }),
      eligibleSession({ id: 'closed', status: 'closed' })
    ]
    transportMocks.fetchSessionCursor.mockResolvedValue({ lastSeq: 0, logEpoch: null })
    state.openHistorySession.mockResolvedValue(undefined)

    renderHook(() => useAcpSessionResume())

    await waitFor(() => {
      expect(state.openHistorySession).toHaveBeenCalledWith('in-project')
    })
    expect(state.openHistorySession).toHaveBeenCalledTimes(1)
    expect(state.openHistorySession).not.toHaveBeenCalledWith('other-project')
  })

  it('desktop transport (no cursor accessor) skips the seed but still resumes', async () => {
    // Desktop has no WS cursor — `fetchSessionCursor` is absent on the
    // transport, so the optional chaining no-ops; resume proceeds (desktop
    // `session/load` replay covers the gap).
    const desktopTransport: Record<string, unknown> = {}
    vi.doMock('@/lib/acp-transport', () => ({ getAcpTransport: () => desktopTransport }))
    // Re-import with the desktop transport in place.
    vi.resetModules()
    state.sessionIndex = [eligibleSession()]
    state.openHistorySession.mockImplementation(async () => {
      state.sessions = { s1: { status: 'active' } }
    })

    const { useAcpSessionResume: desktopHook } = await import('./use-acp-session-resume')
    renderHook(() => desktopHook())

    await waitFor(() => {
      expect(state.openHistorySession).toHaveBeenCalledWith('s1')
    })
    expect(events.find((e) => e.name === 'acp-resume-succeeded')?.terminalId).toBe('s1')
  })

  it('does not reopen a chat this page is starting: its session can reach the index before its live record (#1941)', async () => {
    // A New chat of p1 runs on a launch placeholder. The host already lists
    // its new session `s-new`, but `createSession` has not put the record in
    // the store yet.
    state.sessions = { 'launch-1': { status: 'initializing', projectId: 'p1' } }
    state.launchingSessionIds = { 'launch-1': true }
    state.sessionIndex = [eligibleSession({ id: 's-new' })]
    transportMocks.fetchSessionCursor.mockResolvedValue({ lastSeq: 0, logEpoch: null })
    state.openHistorySession.mockResolvedValue(undefined)

    const { rerender } = renderHook(() => useAcpSessionResume())
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(state.openHistorySession).not.toHaveBeenCalled()
    expect(events).toHaveLength(0)

    // The launch adopted the placeholder: `s-new` is live, so it is skipped.
    state.sessions = { 's-new': { status: 'active', projectId: 'p1' } }
    state.launchingSessionIds = {}
    rerender()
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(state.openHistorySession).not.toHaveBeenCalled()
  })

  it('resumes the persisted chats once a launch in the project settles', async () => {
    state.sessions = { 'launch-1': { status: 'initializing', projectId: 'p1' } }
    state.launchingSessionIds = { 'launch-1': true }
    state.sessionIndex = [eligibleSession({ id: 's-old' })]
    transportMocks.fetchSessionCursor.mockResolvedValue({ lastSeq: 0, logEpoch: null })
    state.openHistorySession.mockResolvedValue(undefined)

    const { rerender } = renderHook(() => useAcpSessionResume())
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(state.openHistorySession).not.toHaveBeenCalled()

    state.sessions = {}
    state.launchingSessionIds = {}
    rerender()
    await waitFor(() => {
      expect(state.openHistorySession).toHaveBeenCalledWith('s-old')
    })
  })

  it('still resumes a chat whose cursor fetch a launch start interrupted', async () => {
    state.sessionIndex = [eligibleSession({ id: 's-old' })]
    let resolveCursor: (cursor: { lastSeq: number; logEpoch: null }) => void = () => {}
    transportMocks.fetchSessionCursor.mockReturnValueOnce(
      new Promise((resolve) => {
        resolveCursor = resolve
      })
    )
    transportMocks.fetchSessionCursor.mockResolvedValue({ lastSeq: 2, logEpoch: null })
    state.openHistorySession.mockResolvedValue(undefined)

    const { rerender } = renderHook(() => useAcpSessionResume())
    await waitFor(() => expect(transportMocks.fetchSessionCursor).toHaveBeenCalledWith('s-old'))

    // A New chat starts while the cursor fetch is pending: the run is cancelled.
    state.sessions = { 'launch-1': { status: 'initializing', projectId: 'p1' } }
    state.launchingSessionIds = { 'launch-1': true }
    rerender()
    resolveCursor({ lastSeq: 1, logEpoch: null })
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(state.openHistorySession).not.toHaveBeenCalled()

    // The launch ends: the interrupted chat is still resumed, once.
    state.sessions = {}
    state.launchingSessionIds = {}
    rerender()
    await waitFor(() => expect(state.openHistorySession).toHaveBeenCalledWith('s-old'))
    expect(state.openHistorySession).toHaveBeenCalledTimes(1)
    expect(transportMocks.seedSessionCursor).toHaveBeenCalledTimes(1)
    expect(transportMocks.seedSessionCursor).toHaveBeenCalledWith('s-old', {
      lastSeq: 2,
      logEpoch: null
    })
  })

  it('does not wait for a launch in another project', async () => {
    state.sessions = { 'launch-2': { status: 'initializing', projectId: 'p2' } }
    state.launchingSessionIds = { 'launch-2': true }
    state.sessionIndex = [eligibleSession({ id: 's-old' })]
    transportMocks.fetchSessionCursor.mockResolvedValue({ lastSeq: 0, logEpoch: null })
    state.openHistorySession.mockResolvedValue(undefined)

    renderHook(() => useAcpSessionResume())
    await waitFor(() => {
      expect(state.openHistorySession).toHaveBeenCalledWith('s-old')
    })
  })

  it('does nothing without an active project or an empty index', async () => {
    state.sessionIndex = []
    renderHook(() => useAcpSessionResume())
    await Promise.resolve()
    expect(state.openHistorySession).not.toHaveBeenCalled()
    expect(events).toHaveLength(0)
  })
})
