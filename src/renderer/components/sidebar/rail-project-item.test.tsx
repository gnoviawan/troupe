import type { SidebarOp } from '@shared/types/sidebar-layout.types'
import { act, cleanup, fireEvent, render as rtlRender, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { applySidebarOp, emptySidebarLayout } from '@/lib/sidebar-layout'
import { mockSessionIndexEntry } from '@/lib/test-utils/acp'
import { resetChatActivity, seedChatActivity } from '@/lib/test-utils/chat-activity'
import { useAcpStore } from '@/stores/acp-store'
import { useAgentChatLifetimeStore } from '@/stores/agent-chat-lifetime-store'
import { resetShellLayoutStoreForTests, useShellLayoutStore } from '@/stores/shell-layout-store'
import { useSidebarLayoutStore } from '@/stores/sidebar-layout-store'
import { useWorkspaceStore } from '@/stores/workspace-store'
import type { Project } from '@/types/project'
import type { RailChatListRow } from '../shell/rail/rail-chat-arrange'
import { RailFilterHitsProvider } from '../shell/rail/rail-filter'
import { useRailOrderHold } from '../shell/rail/rail-view'
import type { ProjectItemProps } from './project-item'
import { attentionOutsideRows, RailProjectItem } from './rail-project-item'

const WT = '/repo/.termul/worktrees/feat'

const project = {
  id: 'p1',
  name: 'Alpha',
  path: '/repo',
  color: 'blue',
  isGitRepo: false,
  worktrees: [
    {
      id: 'wt',
      name: 'feat',
      branch: 'feat',
      path: WT,
      createdAt: '2026-01-01T00:00:00.000Z'
    }
  ]
} as Project

const mocks = vi.hoisted(() => ({
  addAgentChatTab: vi.fn(),
  retainProjectChats: vi.fn(),
  requestFocus: vi.fn(),
  logFrontendError: vi.fn()
}))

vi.mock('@/lib/log-api', () => ({ logFrontendError: mocks.logFrontendError }))

const render = (ui: React.ReactElement) => rtlRender(ui, { wrapper: TooltipProvider })

function chat(id: string, cwd: string) {
  return mockSessionIndexEntry({
    id,
    title: `Chat ${id}`,
    cwd,
    projectId: 'p1',
    status: 'active',
    lastActivityAt: 1
  })
}

function renderRow(props: Partial<ProjectItemProps> = {}) {
  const onClick = vi.fn()
  const onOpenNeedsYou = vi.fn()
  render(
    <RailProjectItem
      project={project}
      isActive
      isEditing={false}
      editName=""
      status={{ live: null, attentionCount: 99, crashed: false }}
      onOpenNeedsYou={onOpenNeedsYou}
      onClick={onClick}
      onNewChat={vi.fn()}
      onContextMenu={vi.fn()}
      onEditNameChange={vi.fn()}
      onSaveRename={vi.fn()}
      onCancelRename={vi.fn()}
      onSettingsClick={vi.fn()}
      {...props}
    />
  )
  return { onClick, onOpenNeedsYou }
}

beforeEach(() => {
  vi.clearAllMocks()
  resetShellLayoutStoreForTests()
  useShellLayoutStore.setState({ status: 'ready' })
  resetChatActivity()
  useAcpStore.setState({
    sessionIndex: [chat('here', WT), chat('there', '/repo')],
    sessions: {},
    agentStatus: {}
  })
  useWorkspaceStore.setState({
    activePaneId: 'pane-1',
    addAgentChatTab: mocks.addAgentChatTab,
    root: { type: 'leaf', id: 'pane-1', tabs: [], activeTabId: null }
  } as never)
  useAgentChatLifetimeStore.setState({
    retainProjectChats: mocks.retainProjectChats,
    requestFocus: mocks.requestFocus
  })
  seedChatActivity({
    here: { needsYou: true, projectId: 'p1' },
    there: { needsYou: true, projectId: 'p1' }
  })
})

const chatRow = (id: string, chainIds?: string[]) =>
  ({ kind: 'chat', card: { entry: { id, chainIds } } }) as unknown as RailChatListRow
const folderRow = (id: string, collapsed = false): RailChatListRow => ({
  kind: 'folder',
  id,
  name: id,
  count: 0,
  collapsed
})

describe('attentionOutsideRows', () => {
  it('keeps a folded chain member whose row does not render that session', () => {
    const needsYou = new Map([
      ['here', 'p1'],
      ['old', 'p1'],
      ['there', 'p1'],
      ['other', 'p2']
    ])
    expect(attentionOutsideRows('p1', needsYou, [chatRow('here', ['here', 'old'])])).toEqual({
      count: 2,
      sessionId: 'old'
    })
  })

  it('keeps a needs-you chat that sits behind Show more, and keeps the open chat covered', () => {
    const rows = Array.from({ length: 6 }, (_, index) => chatRow(`c${index}`))
    const needsYou = new Map([
      ['c5', 'p1'],
      ['c0', 'p1']
    ])
    expect(attentionOutsideRows('p1', needsYou, rows, null)).toEqual({
      count: 1,
      sessionId: 'c5'
    })
    expect(attentionOutsideRows('p1', needsYou, rows, 'c5')).toEqual({
      count: 0,
      sessionId: undefined
    })
    expect(attentionOutsideRows('p1', needsYou, rows, null, true)).toEqual({
      count: 0,
      sessionId: undefined
    })
  })

  it('counts folder rows toward the limit, as the list draws them', () => {
    // An open folder's row pushes its fifth chat to row six, behind Show more.
    const rows = [folderRow('f'), ...Array.from({ length: 5 }, (_, i) => chatRow(`c${i}`))]
    const needsYou = new Map([['c4', 'p1']])
    expect(attentionOutsideRows('p1', needsYou, rows)).toEqual({ count: 1, sessionId: 'c4' })
    expect(attentionOutsideRows('p1', needsYou, rows, null, true)).toEqual({
      count: 0,
      sessionId: undefined
    })
  })
})

describe('RailProjectItem with chat folders', () => {
  const layoutWith = (...ops: SidebarOp[]) =>
    useSidebarLayoutStore.setState({
      layout: ops.reduce(applySidebarOp, emptySidebarLayout()),
      dispatch: () => false
    })
  const addFolder: SidebarOp = {
    op: 'addFolder',
    id: 'f',
    projectId: 'p1',
    name: 'Docs',
    before: null,
    after: null
  }
  afterEach(() => useSidebarLayoutStore.setState({ layout: null, dispatch: () => false }))

  it('counts a needs-you chat in a folded folder: the folder draws no row for it', () => {
    layoutWith(
      { op: 'foldProjects', ids: ['p1'], collapsed: false },
      addFolder,
      { op: 'fileChat', id: 'here', folderId: 'f' },
      { op: 'setCollapsed', target: 'folder', id: 'f', collapsed: true }
    )
    const { onClick } = renderRow()
    fireEvent.click(screen.getByRole('button', { name: '1 needs you' }))
    expect(mocks.addAgentChatTab).toHaveBeenCalledWith('here')
    expect(onClick).not.toHaveBeenCalled()
  })

  it('offers the fold chevron for a project whose only row is an empty folder', () => {
    useAcpStore.setState({ sessionIndex: [] })
    layoutWith(addFolder)
    renderRow()
    expect(screen.getByRole('button', { name: /chats in Alpha$/ })).toBeInTheDocument()
  })
})

describe('RailProjectItem needs-you outside the picked worktree', () => {
  it('keeps a count for a needs-you chat the picked worktree does not list', () => {
    useShellLayoutStore.getState().setWorktreePick('p1', WT)
    const { onClick } = renderRow()
    fireEvent.click(screen.getByRole('button', { name: '1 needs you' }))
    expect(mocks.addAgentChatTab).toHaveBeenCalledWith('there')
    expect(onClick).not.toHaveBeenCalled()
    expect(mocks.requestFocus).not.toHaveBeenCalled()
  })

  it('asks another project to focus that chat, then opens the project', () => {
    useShellLayoutStore.getState().setWorktreePick('p1', WT)
    const { onClick, onOpenNeedsYou } = renderRow({ isActive: false })
    fireEvent.click(screen.getByRole('button', { name: '1 needs you' }))
    expect(mocks.retainProjectChats).toHaveBeenCalledWith('p1', ['there'])
    expect(mocks.requestFocus).toHaveBeenCalledWith('p1', 'there')
    expect(mocks.retainProjectChats.mock.invocationCallOrder[0]).toBeLessThan(
      mocks.requestFocus.mock.invocationCallOrder[0]
    )
    expect(onClick).toHaveBeenCalledTimes(1)
    expect(mocks.addAgentChatTab).not.toHaveBeenCalled()
    expect(onOpenNeedsYou).not.toHaveBeenCalled()
  })

  it('drops the count when every needs-you chat has a row', () => {
    renderRow()
    expect(screen.queryByRole('button', { name: /needs you/ })).not.toBeInTheDocument()
  })

  it('keeps the full project count while the chat list is hidden', () => {
    useShellLayoutStore.getState().setWorktreePick('p1', WT)
    useShellLayoutStore.getState().setProjectChatsHidden('p1', true)
    renderRow({ status: { live: null, attentionCount: 2, crashed: false } })
    expect(screen.getByRole('button', { name: '2 need you' })).toBeInTheDocument()
  })
})

describe('RailProjectItem while the Rail filter holds its chats open', () => {
  it('shows the chevron open and saves no fold from it or from the row', () => {
    useShellLayoutStore.getState().setProjectChatsHidden('p1', true)
    const onClick = vi.fn()
    render(
      <RailFilterHitsProvider
        value={new Map([['p1', { all: false, chatIds: ['here'], folderIds: [] }]])}
      >
        <RailProjectItem
          project={project}
          isActive
          isEditing={false}
          editName=""
          status={{ live: null, attentionCount: 0, crashed: false }}
          onClick={onClick}
          onNewChat={vi.fn()}
          onContextMenu={vi.fn()}
          onEditNameChange={vi.fn()}
          onSaveRename={vi.fn()}
          onCancelRename={vi.fn()}
          onSettingsClick={vi.fn()}
        />
      </RailFilterHitsProvider>
    )
    const chevron = screen.getByTestId('project-chats-toggle')
    expect(chevron).toHaveAttribute('aria-expanded', 'true')
    expect(chevron).toBeDisabled()
    fireEvent.click(chevron)
    fireEvent.click(screen.getByRole('button', { name: /^Project: Alpha/ }))
    expect(onClick).toHaveBeenCalledTimes(1)
    expect(useShellLayoutStore.getState().chatsHiddenByProject.p1).toBe(true)
  })
})

describe('RailProjectItem counts from the rows the Rail draws', () => {
  const ids = ['c0', 'c1', 'c2', 'c3', 'c4', 'c5']
  const needsYouLabel = () =>
    screen.queryByRole('button', { name: /needs? you$/ })?.getAttribute('aria-label') ?? null
  const withLayout = (...ops: SidebarOp[]) =>
    useSidebarLayoutStore.setState({
      layout: ops.reduce(applySidebarOp, emptySidebarLayout()),
      dispatch: () => false
    })
  const open: SidebarOp = { op: 'foldProjects', ids: ['p1'], collapsed: false }

  /** Six chats, the first the newest, whose `needsYou` need the user. */
  function seed(...needsYou: string[]): void {
    useAcpStore.setState({
      sessionIndex: ids.map((id, index) => ({
        ...chat(id, '/repo'),
        title: `Chat ${9 - index}`,
        lastActivityAt: 100 - index
      }))
    })
    resetChatActivity()
    seedChatActivity(
      Object.fromEntries(needsYou.map((id) => [id, { needsYou: true, projectId: 'p1' }]))
    )
  }

  function renderFiltered(chatIds: string[]): void {
    render(
      <RailFilterHitsProvider value={new Map([['p1', { all: false, chatIds, folderIds: [] }]])}>
        <RailProjectItem
          project={project}
          isActive
          isEditing={false}
          editName=""
          status={{ live: null, attentionCount: 1, crashed: false }}
          onClick={vi.fn()}
          onNewChat={vi.fn()}
          onContextMenu={vi.fn()}
          onEditNameChange={vi.fn()}
          onSaveRename={vi.fn()}
          onCancelRename={vi.fn()}
          onSettingsClick={vi.fn()}
        />
      </RailFilterHitsProvider>
    )
  }

  afterEach(() => useSidebarLayoutStore.setState({ layout: null, dispatch: () => false }))

  it('leaves out a match the filter shows past the row limit', () => {
    seed('c5')
    withLayout(open)
    renderFiltered(ids)
    expect(needsYouLabel()).toBeNull()
  })

  it('counts a chat the filter hides', () => {
    seed('c0')
    withLayout(open)
    renderFiltered(['c1'])
    expect(needsYouLabel()).toBe('1 needs you')
  })

  it('leaves out a chat in the open Archived shelf, and counts it while the shelf is shut', () => {
    seed('c0')
    const archive: SidebarOp = { op: 'setArchived', id: 'c0', archived: true, at: 1 }
    withLayout(open, archive)
    renderRow()
    expect(needsYouLabel()).toBe('1 needs you')
    cleanup()
    withLayout(open, archive, {
      op: 'setCollapsed',
      target: 'section',
      id: 'archived:p1',
      collapsed: false
    })
    renderRow()
    expect(needsYouLabel()).toBeNull()
  })

  it('follows the chat sort for the rows past the limit', () => {
    // By name the oldest chat is first and the newest is sixth.
    seed('c0')
    withLayout(open, { op: 'setView', chatSort: 'name' })
    renderRow()
    expect(needsYouLabel()).toBe('1 needs you')
  })
  it('keeps to the order on screen while the pointer is on the Rail', () => {
    seed('c5')
    withLayout(open)
    renderRow()
    expect(needsYouLabel()).toBe('1 needs you')
    act(() => useRailOrderHold.setState({ pointerIn: true }))
    // The sixth chat becomes the newest, but the list doesn't move under the pointer.
    act(() =>
      useAcpStore.setState((state) => ({
        sessionIndex: state.sessionIndex.map((entry) =>
          entry.id === 'c5' ? { ...entry, lastActivityAt: 500 } : entry
        )
      }))
    )
    expect(needsYouLabel()).toBe('1 needs you')
    act(() => useRailOrderHold.setState({ pointerIn: false, pressed: false, lingering: false }))
    expect(needsYouLabel()).toBeNull()
  })
})
