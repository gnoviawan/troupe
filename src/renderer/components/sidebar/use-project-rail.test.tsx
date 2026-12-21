import { renderHook } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useAgentChatLifetimeStore } from '@/stores/agent-chat-lifetime-store'
import { useSSHStore } from '@/stores/ssh-store'
import { useWorkspaceStore } from '@/stores/workspace-store'
import { useProjectRail } from './use-project-rail'

const mocks = vi.hoisted(() => ({
  navigate: vi.fn(),
  signals: vi.fn(),
  activity: new Set<string>(),
  errors: new Set<string>(),
  switchRequest: vi.fn()
}))

vi.mock('react-router-dom', async () => ({
  ...(await vi.importActual<typeof import('react-router-dom')>('react-router-dom')),
  useNavigate: () => mocks.navigate
}))
vi.mock('@/hooks/use-agent-chat-attention', () => ({
  useAgentChatProjectSignals: () => mocks.signals()
}))
vi.mock('@/lib/project-switch/coordinator', () => ({
  projectSwitch: { request: mocks.switchRequest }
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(), logFrontendInfo: vi.fn() }))
vi.mock('@/stores/terminal-store', () => ({
  useProjectsWithActivity: () => [...mocks.activity],
  useProjectsWithErrors: () => mocks.errors
}))

const addAgentChatTab = vi.fn()
const requestFocus = vi.fn()
const retainProjectChats = vi.fn()
const onSelectProject = vi.fn()

function renderRail(activeProjectId = 'p1') {
  return renderHook(() => useProjectRail({ activeProjectId, onSelectProject }), {
    wrapper: MemoryRouter
  })
}

beforeEach(() => {
  vi.clearAllMocks()
  mocks.activity = new Set()
  mocks.errors = new Set()
  mocks.signals.mockReturnValue({
    attentionCounts: { p2: 2 },
    firstNeedsYouSessionId: { p1: 's1', p2: 's2' },
    needsYouChats: new Map(),
    workingProjectIds: new Set(['p4']),
    runningProjectIds: new Set(['p3'])
  })
  useWorkspaceStore.setState({ addAgentChatTab } as never)
  useAgentChatLifetimeStore.setState({ requestFocus, retainProjectChats } as never)
  useSSHStore.setState({ workspaceOpen: false, selectedProfileId: null })
})

describe('useProjectRail', () => {
  it('subscribes to the agent chat signals once', () => {
    renderRail()
    expect(mocks.signals).toHaveBeenCalledTimes(1)
  })

  it('resolves live work, needs you and a crash per project', () => {
    mocks.activity = new Set(['p1'])
    mocks.errors = new Set(['p2'])
    const { status } = renderRail().result.current
    expect(status('p1')).toEqual({ live: 'activity', attentionCount: 0, crashed: false })
    expect(status('p2')).toEqual({ live: null, attentionCount: 2, crashed: true })
    expect(status('p3')).toEqual({ live: 'idle-agent', attentionCount: 0, crashed: false })
    expect(status('p4')).toEqual({ live: 'activity', attentionCount: 0, crashed: false })
  })

  it('opens a project: selects it and goes to the workspace', () => {
    renderRail().result.current.openProject('p2')
    expect(onSelectProject).toHaveBeenCalledWith('p2')
    expect(mocks.navigate).toHaveBeenCalledWith('/')
  })

  it('opens the chat that needs you as a tab in the active project and leaves SSH', () => {
    useSSHStore.setState({ workspaceOpen: true, selectedProfileId: 'host-1' })
    renderRail('p1').result.current.openNeedsYou('p1')
    expect(useSSHStore.getState().workspaceOpen).toBe(false)
    expect(addAgentChatTab).toHaveBeenCalledWith('s1')
    expect(onSelectProject).not.toHaveBeenCalled()
  })

  // QA 2026-12-20: a press on another project's needs-you pill opened only the
  // project (its launcher); a second press opened the chat. One press now
  // retains and focuses the chat and adds its tab once the project is on screen.
  it('opens the waiting chat of another project in one press', () => {
    renderRail('p1').result.current.openNeedsYou('p2')
    expect(retainProjectChats).toHaveBeenCalledWith('p2', ['s2'])
    expect(requestFocus).toHaveBeenCalledWith('p2', 's2')
    expect(mocks.switchRequest).toHaveBeenCalledTimes(1)
    const [request] = mocks.switchRequest.mock.calls[0] as [
      { kind: string; projectId: string; afterCommit: () => void }
    ]
    expect(request).toMatchObject({ kind: 'open', projectId: 'p2' })
    expect(addAgentChatTab).not.toHaveBeenCalled()
    request.afterCommit()
    expect(addAgentChatTab).toHaveBeenCalledWith('s2')
    expect(onSelectProject).toHaveBeenCalledWith('p2')
    expect(mocks.navigate).toHaveBeenCalledWith('/')
  })

  it('only opens the project when no chat needs you', () => {
    renderRail('p1').result.current.openNeedsYou('p3')
    expect(requestFocus).not.toHaveBeenCalled()
    expect(mocks.switchRequest).not.toHaveBeenCalled()
    expect(onSelectProject).toHaveBeenCalledWith('p3')
  })
})
