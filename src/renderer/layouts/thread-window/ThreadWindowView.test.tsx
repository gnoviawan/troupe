import { act, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mockAcpSession, mockSessionIndexEntry } from '@/lib/test-utils/acp'
import { useAcpStore } from '@/stores/acp-store'
import { useProjectStore } from '@/stores/project-store'
import type { Project } from '@/types/project'

const mocks = vi.hoisted(() => ({
  logFrontendError: vi.fn(),
  gate: {
    status: 'ok' as
      | 'ok'
      | 'unauthorized'
      | 'checking'
      | 'network-error'
      | 'waiting'
      | 'rejected'
      | 'policy-off'
  }
}))

vi.mock('@/lib/log-api', () => ({ logFrontendError: mocks.logFrontendError }))
vi.mock('@/lib/web-auth-gate', () => ({ useWebAuthGate: () => mocks.gate }))
vi.mock('@/components/DevicePendingScreen', () => ({
  DevicePendingScreen: () => <div data-testid="device-pending" />
}))
vi.mock('@/components/RemotePolicyOffScreen', () => ({
  RemotePolicyOffScreen: () => <div data-testid="policy-off" />
}))
vi.mock('@/components/WebTokenGateScreen', () => ({
  WebTokenGateScreen: () => <div data-testid="token-gate" />
}))
vi.mock('@/components/chat/AgentChatPanel', () => ({
  AgentChatPanel: ({ sessionId }: { sessionId: string }) => (
    <div data-testid="agent-chat-panel">{sessionId}</div>
  )
}))

import { THREAD_WINDOW_REVEAL_TIMEOUT_MS, ThreadWindowView } from './ThreadWindowView'

const project = { id: 'p1', name: 'Alpha', color: 'blue', path: '/repo' } as Project

function seed({ listed = true, live = false, projectId = 'p1' } = {}): void {
  useAcpStore.setState({
    sessionIndex: listed
      ? [mockSessionIndexEntry({ id: 's1', title: 'Fix login', projectId })]
      : [],
    sessions: live ? { s1: mockAcpSession({ id: 's1', projectId } as never) } : {},
    openingHistoryIds: {},
    restoringChatIds: {},
    launchingSessionIds: {}
  })
}

beforeEach(() => {
  vi.clearAllMocks()
  mocks.gate.status = 'ok'
  useProjectStore.setState({ projects: [project], activeProjectId: 'p1', isLoaded: true })
  document.title = ''
})

afterEach(() => {
  vi.useRealTimers()
})

describe('ThreadWindowView', () => {
  it('shows only the breadcrumb and the chat: no actions, no Rail, no toolbars', () => {
    seed({ live: true })
    render(<ThreadWindowView sessionId="s1" historyIndex="ok" />)
    const bar = screen.getByTestId('thread-window-title-bar')
    const crumbs = screen.getByRole('navigation', { name: 'Breadcrumb' })
    expect(crumbs).toHaveTextContent('Alpha/Fix login')
    expect(screen.getByText('Fix login')).toHaveAttribute('aria-current', 'page')
    // Q4: breadcrumb only; closing the window is the way back.
    expect(bar.querySelectorAll('button')).toHaveLength(0)
    expect(screen.getByTestId('agent-chat-panel')).toHaveTextContent('s1')
    expect(screen.queryAllByRole('button')).toHaveLength(0)
    expect(document.title).toBe('Fix login')
  })

  it('lets the project name give way before the chat title on a narrow window', () => {
    seed({ live: true })
    render(<ThreadWindowView sessionId="s1" historyIndex="ok" />)
    const project = screen.getByTestId('thread-window-project-crumb')
    // Shrinks and truncates, and never takes more than 40% of the bar.
    expect(project).toHaveClass('min-w-0', 'shrink', 'max-w-[40%]')
    expect(screen.getByText('Alpha')).toHaveClass('truncate')
    // The title takes the rest, and truncates last.
    expect(screen.getByText('Fix login')).toHaveClass('min-w-0', 'flex-1', 'truncate')
  })

  it('reads "No project" for a quick chat', () => {
    seed({ live: true, projectId: '__unassigned__' })
    render(<ThreadWindowView sessionId="s1" historyIndex="ok" />)
    expect(screen.getByRole('navigation', { name: 'Breadcrumb' })).toHaveTextContent(
      'No project/Fix login'
    )
  })

  it('says the chat is gone once the index loaded without it, and closes the window', () => {
    seed({ listed: false })
    const close = vi.spyOn(window, 'close').mockImplementation(() => {})
    render(<ThreadWindowView sessionId="s1" historyIndex="ok" />)
    expect(screen.getByTestId('thread-window-missing')).toHaveTextContent(
      'This chat no longer exists.'
    )
    expect(screen.queryByTestId('agent-chat-panel')).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Close window' }))
    expect(close).toHaveBeenCalled()
    expect(document.title).toBe('Chat not found')
    expect(mocks.logFrontendError).toHaveBeenCalledWith(
      expect.objectContaining({
        message: expect.stringContaining('session s1 is not in the history')
      })
    )
  })

  it('keeps loading, not missing, while the index has not loaded or the chat is opening', () => {
    seed({ listed: false })
    const { rerender } = render(<ThreadWindowView sessionId="s1" historyIndex="pending" />)
    expect(screen.queryByTestId('thread-window-missing')).not.toBeInTheDocument()
    // Nothing knows the chat yet: a loading line, not the panel's "unavailable" fallback.
    expect(screen.getByTestId('thread-window-pending')).toBeInTheDocument()
    expect(screen.queryByTestId('agent-chat-panel')).not.toBeInTheDocument()
    act(() => useAcpStore.setState({ openingHistoryIds: { s1: true } as never }))
    rerender(<ThreadWindowView sessionId="s1" historyIndex="ok" />)
    expect(screen.queryByTestId('thread-window-missing')).not.toBeInTheDocument()
    expect(screen.getByTestId('agent-chat-panel')).toBeInTheDocument()
  })

  it('mounts the panel hidden and reveals it two frames after the session is ready', () => {
    vi.useFakeTimers()
    seed({ listed: true, live: false })
    render(<ThreadWindowView sessionId="s1" historyIndex="ok" />)
    const content = () => screen.getByTestId('thread-window').firstElementChild as HTMLElement
    // The panel loads and lays out while hidden.
    expect(screen.getByTestId('agent-chat-panel')).toBeInTheDocument()
    expect(content()).not.toHaveAttribute('data-revealed')
    act(() => seed({ listed: true, live: true }))
    expect(content()).not.toHaveAttribute('data-revealed')
    act(() => {
      vi.advanceTimersByTime(40)
    })
    expect(content()).toHaveAttribute('data-revealed')
    expect(mocks.logFrontendError).toHaveBeenCalledWith(
      expect.objectContaining({ message: expect.stringMatching(/revealed session s1 .*\(ready\)/) })
    )
  })

  it('reveals a slow chat after the timeout so the window never stays blank', () => {
    vi.useFakeTimers()
    seed({ listed: true, live: false })
    render(<ThreadWindowView sessionId="s1" historyIndex="pending" />)
    const content = () => screen.getByTestId('thread-window').firstElementChild as HTMLElement
    act(() => {
      vi.advanceTimersByTime(THREAD_WINDOW_REVEAL_TIMEOUT_MS - 1)
    })
    expect(content()).not.toHaveAttribute('data-revealed')
    act(() => {
      vi.advanceTimersByTime(1)
    })
    expect(content()).toHaveAttribute('data-revealed')
    expect(mocks.logFrontendError).toHaveBeenCalledWith(
      expect.objectContaining({ level: 'warn', message: expect.stringContaining('(timeout)') })
    )
  })

  it('offers a retry when the index read fails, and does not say the chat is gone', () => {
    seed({ listed: false })
    const retry = vi.fn()
    render(<ThreadWindowView sessionId="s1" historyIndex="error" onRetryHistory={retry} />)
    expect(screen.queryByTestId('thread-window-missing')).not.toBeInTheDocument()
    expect(screen.getByTestId('thread-window-load-error')).toHaveTextContent(
      'The chat list did not load.'
    )
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(retry).toHaveBeenCalledOnce()
    expect(document.title).not.toBe('Chat not found')
  })

  it('shows the token screen when the server refuses the token', () => {
    mocks.gate.status = 'unauthorized'
    seed({ live: true })
    render(<ThreadWindowView sessionId="s1" historyIndex="ok" />)
    expect(screen.getByTestId('token-gate')).toBeInTheDocument()
    expect(screen.queryByTestId('agent-chat-panel')).not.toBeInTheDocument()
  })

  it.each([
    'waiting',
    'rejected'
  ] as const)('offers device pairing recovery when the device is %s, as the workspace does', (status) => {
    mocks.gate.status = status
    seed({ live: true })
    render(<ThreadWindowView sessionId="s1" historyIndex="ok" />)
    expect(screen.getByTestId('device-pending')).toBeInTheDocument()
    expect(screen.queryByTestId('agent-chat-panel')).not.toBeInTheDocument()
  })

  it('shows the administrator policy-off screen when remote access is disabled', () => {
    mocks.gate.status = 'policy-off'
    seed({ live: true })
    render(<ThreadWindowView sessionId="s1" historyIndex="ok" />)
    expect(screen.getByTestId('policy-off')).toBeInTheDocument()
    expect(screen.queryByTestId('agent-chat-panel')).not.toBeInTheDocument()
  })

  it('announces the missing and load-error states politely', () => {
    seed({ listed: false })
    const { unmount } = render(<ThreadWindowView sessionId="s1" historyIndex="error" />)
    expect(screen.getByRole('status')).toHaveTextContent('The chat list did not load.')
    unmount()
    render(<ThreadWindowView sessionId="s1" historyIndex="ok" />)
    expect(screen.getByRole('status')).toHaveTextContent('This chat no longer exists.')
  })
})
