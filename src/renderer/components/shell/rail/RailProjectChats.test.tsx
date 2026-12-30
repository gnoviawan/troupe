import {
  act,
  cleanup,
  fireEvent,
  render as rtlRender,
  screen,
  waitFor,
  within
} from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { applySidebarOp, emptySidebarLayout } from '@/lib/sidebar-layout'
import { mockSessionIndexEntry } from '@/lib/test-utils/acp'
import { resetChatActivity, seedChatActivity } from '@/lib/test-utils/chat-activity'
import { _resetThreadWindowsForTesting } from '@/lib/thread-window'
import { useAcpStore } from '@/stores/acp-store'
import { useProjectStore } from '@/stores/project-store'
import { resetShellLayoutStoreForTests, useShellLayoutStore } from '@/stores/shell-layout-store'
import { useSidebarLayoutStore } from '@/stores/sidebar-layout-store'
import { useWorkspaceStore } from '@/stores/workspace-store'
import type { Project } from '@/types/project'
import { ProjectIconItem } from '../../sidebar/project-icon-item'
import { RAIL_HOVER_OPEN_DELAY } from '../rail-layout'
import { RailProjectChats } from './RailProjectChats'
import { createChatFolder, useRailFolderRename } from './rail-chat-folders'
import { RailDensityProvider } from './rail-density'
import { RailFilterHitsProvider } from './rail-filter'
import { useRailOrderHold } from './rail-view'

const mocks = vi.hoisted(() => ({
  addAgentChatTab: vi.fn(),
  openHistorySession: vi.fn(),
  deleteHistorySession: vi.fn(),
  logFrontendError: vi.fn(),
  renameChat: vi.fn(),
  toastError: vi.fn(),
  paneDnd: {
    startChatDrag: vi.fn(),
    endChatDrag: vi.fn(),
    dragPayload: null as { type: 'chat'; sessionId: string } | null
  }
}))

/** Chat rows carry a Rail tooltip, which needs the app's tooltip provider. */
const render = (ui: React.ReactElement) => rtlRender(ui, { wrapper: TooltipProvider })

vi.mock('@/lib/log-api', () => ({ logFrontendError: mocks.logFrontendError }))
vi.mock('@/hooks/use-pane-dnd', () => ({ usePaneDnd: () => mocks.paneDnd }))
vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: mocks.toastError } }))
vi.mock('@/lib/acp-api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/acp-api')>()),
  acpRenameChat: mocks.renameChat
}))

const project = {
  id: 'p1',
  name: 'Alpha',
  path: '/repo',
  color: 'blue',
  gitBranch: 'main',
  isGitRepo: true
} as Project

const entry = (id: string, lastActivityAt: number) =>
  mockSessionIndexEntry({
    id,
    title: `Chat ${id}`,
    cwd: '/repo',
    projectId: 'p1',
    status: 'active',
    lastActivityAt
  })

const realSelectProject = useProjectStore.getState().selectProject

beforeEach(() => {
  vi.clearAllMocks()
  // The rows belong to p1, the open project, unless a test switches it.
  useProjectStore.setState({ activeProjectId: 'p1', selectProject: realSelectProject })
  mocks.paneDnd.dragPayload = null
  useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  mocks.openHistorySession.mockResolvedValue(undefined)
  mocks.deleteHistorySession.mockResolvedValue(undefined)
  mocks.renameChat.mockResolvedValue(undefined)
  resetShellLayoutStoreForTests()
  useShellLayoutStore.setState({ status: 'ready' })
  resetChatActivity()
  useAcpStore.setState({
    sessionIndex: [],
    sessions: {},
    agentConfigs: [],
    openHistorySession: mocks.openHistorySession,
    deleteHistorySession: mocks.deleteHistorySession
  })
  useWorkspaceStore.setState({
    activePaneId: 'pane-1',
    addAgentChatTab: mocks.addAgentChatTab,
    root: { type: 'leaf', id: 'pane-1', tabs: [], activeTabId: null }
  } as never)
})

const list = () => screen.getByRole('list', { name: 'Chats in Alpha' })
/** A row's hover action ("…" or open in new window), not the row itself. */
const isRowAction = (button: HTMLElement) => {
  const label = button.getAttribute('aria-label') ?? ''
  return label.startsWith('More actions') || label.endsWith('in new window')
}
const rows = () =>
  within(list())
    .getAllByRole('button')
    .filter((button) => !isRowAction(button))

/** A shared layout that applies each dispatched op, as the store does once it is read. */
const liveLayout = () =>
  useSidebarLayoutStore.setState({
    layout: emptySidebarLayout(),
    dispatch: (op) => {
      const layout = useSidebarLayoutStore.getState().layout
      if (!layout) return false
      useSidebarLayoutStore.setState({ layout: applySidebarOp(layout, op) })
      return true
    }
  })

/** Adds folder `id` after the project's others, filing `chats` into it. */
const addFolder = (id: string, name: string, after: string | null, chats: string[] = []) => {
  const { dispatch } = useSidebarLayoutStore.getState()
  dispatch({ op: 'addFolder', id, projectId: 'p1', name, before: null, after })
  for (const chat of chats) dispatch({ op: 'fileChat', id: chat, folderId: id })
}

describe('RailProjectChats', () => {
  it('renders nothing without chats', () => {
    const { container } = render(<RailProjectChats project={project} isOpenProject />)
    expect(container).toBeEmptyDOMElement()
  })

  it('lists the newest five chats, then Show N more', () => {
    useAcpStore.setState({
      sessionIndex: Array.from({ length: 7 }, (_, i) => entry(`c${i}`, i)).concat(
        mockSessionIndexEntry({ id: 'other', projectId: 'p2', title: 'Other' })
      )
    })
    render(<RailProjectChats project={project} isOpenProject />)
    // The row's styled tooltip replaced the native title; the name carries it.
    expect(rows().map((row) => row.getAttribute('aria-label'))).toEqual([
      'Chat c6',
      'Chat c5',
      'Chat c4',
      'Chat c3',
      'Chat c2'
    ])
    fireEvent.click(screen.getByRole('button', { name: 'Show 2 more' }))
    expect(rows()).toHaveLength(7)
  })

  it('moves a chat with a new turn to the top once the order hold lets go', () => {
    liveLayout()
    useAcpStore.setState({ sessionIndex: [entry('a', 300), entry('b', 200)] })
    render(<RailProjectChats project={project} isOpenProject />)
    const names = () => rows().map((row) => row.getAttribute('aria-label'))
    expect(names()).toEqual(['Chat a', 'Chat b'])
    act(() => useRailOrderHold.setState({ pointerIn: true }))
    // The host's index refetch (a `chat_history` delta per prompt) brings b's new turn.
    act(() => useAcpStore.setState({ sessionIndex: [entry('a', 300), entry('b', 900)] }))
    expect(names()).toEqual(['Chat a', 'Chat b'])
    act(() => useRailOrderHold.setState({ pointerIn: false, pressed: false, lingering: false }))
    expect(names()).toEqual(['Chat b', 'Chat a'])
  })

  it('collapses the list on a 0fr grid row (inert, faded), and opens it again', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    useShellLayoutStore.getState().setProjectChatsHidden('p1', true)
    const { container, rerender } = render(<RailProjectChats project={project} isOpenProject />)
    const collapse = container.querySelector('[data-rail-chats-collapse]')
    expect(collapse).toHaveAttribute('data-rail-chats-collapse', 'closed')
    expect(collapse).toHaveAttribute('inert')
    expect(collapse).toHaveClass('grid-rows-[0fr]', 'duration-150', 'motion-reduce:transition-none')
    useShellLayoutStore.getState().setProjectChatsHidden('p1', false)
    rerender(<RailProjectChats project={project} isOpenProject />)
    expect(collapse).toHaveAttribute('data-rail-chats-collapse', 'open')
    expect(collapse).not.toHaveAttribute('inert')
    expect(collapse).toHaveClass('grid-rows-[1fr]', 'duration-200')
    expect(list()).toBeInTheDocument()
    expect(screen.getByTestId('rail-project-chats')).toHaveAttribute('id', 'rail-chats-p1')
  })

  it('does not draw a hidden list on the collapsed Rail', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    useShellLayoutStore.getState().setProjectChatsHidden('p1', true)
    render(
      <RailDensityProvider density="collapsed">
        <RailProjectChats project={project} isOpenProject />
      </RailDensityProvider>
    )
    expect(screen.queryByRole('list', { name: 'Chats in Alpha' })).not.toBeInTheDocument()
  })

  it('names a multi-agent chat with the deduplicated agent count', () => {
    useAcpStore.setState({
      sessionIndex: [
        mockSessionIndexEntry({
          id: 'stack',
          title: 'Chat stack',
          cwd: '/repo',
          projectId: 'p1',
          status: 'active',
          lastActivityAt: 3,
          agents: ['cfg-a', 'cfg-a', 'cfg-b']
        }),
        entry('a', 2),
        mockSessionIndexEntry({
          id: 'solo',
          title: 'Chat solo',
          cwd: '/repo',
          projectId: 'p1',
          status: 'active',
          lastActivityAt: 1,
          agents: ['cfg-a']
        })
      ]
    })
    render(<RailProjectChats project={project} isOpenProject />)
    expect(screen.getByRole('button', { name: 'Chat stack, 2 agents' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Chat a' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Chat solo' })).toBeInTheDocument()
  })

  it('names each row with its status and shows it as a dot on the trail', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 2), entry('b', 1)] })
    seedChatActivity({ a: { needsYou: true } })
    render(<RailProjectChats project={project} isOpenProject />)
    const needsYou = screen.getByRole('button', { name: 'Chat a, Needs you' })
    // The word lives in the name and the tooltip; the row shows an amber dot.
    expect(needsYou).not.toHaveTextContent('Needs you')
    expect(needsYou.querySelector('[data-rail-status-dot="needs-you"] > span')).toHaveClass(
      'bg-warning'
    )
    const idle = screen.getByRole('button', { name: 'Chat b' })
    expect(idle).not.toHaveTextContent('Closed')
  })

  it('shows a blue dot for a finished chat the user has not opened yet', () => {
    useAcpStore.setState({ sessionIndex: [entry('d', 1)] })
    seedChatActivity({ d: { unread: true } })
    render(<RailProjectChats project={project} isOpenProject />)
    const row = screen.getByRole('button', { name: 'Chat d, Finished · not opened yet' })
    expect(row).not.toHaveTextContent('New')
    expect(row.querySelector('[data-rail-status-dot="done"] > span')).toHaveClass('bg-primary')
  })

  it('marks the open chat with the keycap and aria-current', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 2), entry('b', 1)] })
    useWorkspaceStore.setState({
      root: {
        type: 'leaf',
        id: 'pane-1',
        tabs: [{ id: 'tab-b', type: 'agent-chat', sessionId: 'b' }],
        activeTabId: 'tab-b'
      }
    } as never)
    render(<RailProjectChats project={project} isOpenProject />)
    const open = screen.getByRole('button', { name: 'Chat b' })
    expect(open).toHaveAttribute('aria-current', 'true')
    expect(open).toHaveClass('keycap')
    expect(screen.getByRole('button', { name: 'Chat a' })).not.toHaveAttribute('aria-current')
  })

  it('opens the chat on click and writes one info log from the Rail', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.click(screen.getByRole('button', { name: 'Chat a' }))
    expect(mocks.openHistorySession).toHaveBeenCalledWith('a')
    expect(mocks.addAgentChatTab).toHaveBeenCalledWith('a')
    expect(mocks.logFrontendError).toHaveBeenCalledTimes(1)
    expect(mocks.logFrontendError).toHaveBeenCalledWith({
      level: 'info',
      source: 'Rail',
      message: '[rail] open chat a'
    })
  })

  it("switches to the chat's project first when another project is open", () => {
    const selectProject = vi.fn()
    useProjectStore.setState({ activeProjectId: 'p2', selectProject } as never)
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.click(screen.getByRole('button', { name: 'Chat a' }))
    expect(mocks.openHistorySession).toHaveBeenCalledWith('a')
    expect(selectProject).toHaveBeenCalledWith('p1')
    // The tab goes into p1's own tree after the switch, not into p2's panes.
    expect(mocks.addAgentChatTab).not.toHaveBeenCalled()
  })

  it('drags a row into a pane with the chat payload and logs it from the Rail', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    const row = screen.getByRole('button', { name: 'Chat a' })
    expect(row).toHaveAttribute('draggable', 'true')
    fireEvent.dragStart(row)
    expect(mocks.paneDnd.startChatDrag).toHaveBeenCalledTimes(1)
    expect(mocks.paneDnd.startChatDrag).toHaveBeenCalledWith('a', expect.anything())
    expect(mocks.logFrontendError).toHaveBeenCalledWith({
      level: 'info',
      source: 'Rail',
      message: '[rail] drag chat a'
    })
    expect(mocks.openHistorySession).not.toHaveBeenCalled()
  })

  it('reorders by dropping a dragged chat on another row, with a line where it lands', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 3), entry('b', 2), entry('c', 1)] })
    useSidebarLayoutStore.setState({
      layout: emptySidebarLayout(),
      dispatch: (op) => {
        const layout = useSidebarLayoutStore.getState().layout
        if (!layout) return false
        useSidebarLayoutStore.setState({ layout: applySidebarOp(layout, op) })
        return true
      }
    })
    mocks.paneDnd.dragPayload = { type: 'chat', sessionId: 'c' }
    render(<RailProjectChats project={project} isOpenProject />)
    const target = screen.getByRole('button', { name: 'Chat a' })
    // The test DOM's drag events carry no pointer position: the row reads its lower half
    // (`chatDropEdge` has its own test).
    fireEvent.dragOver(target, { clientY: -1, dataTransfer: { dropEffect: 'none' } })
    expect(target.closest('[data-drop-edge]')).toHaveAttribute('data-drop-edge', 'after')
    mocks.paneDnd.endChatDrag.mockClear()
    fireEvent.drop(target, { clientY: -1, dataTransfer: { dropEffect: 'move' } })
    expect(rows().map((row) => row.getAttribute('aria-label'))).toEqual([
      'Chat a',
      'Chat c',
      'Chat b'
    ])
    // The drop ends the pane drag itself: a moved row may get no dragend.
    expect(mocks.paneDnd.endChatDrag).toHaveBeenCalledTimes(1)
    expect(document.querySelector('[data-drop-edge]')).toBeNull()
    expect(mocks.logFrontendError).toHaveBeenCalledWith({
      level: 'info',
      source: 'Rail',
      message: '[rail] drop chat c after a'
    })
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('archives a chat into the Archived shelf, opens the shelf and unarchives it', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 3), entry('b', 2)] })
    useSidebarLayoutStore.setState({
      layout: emptySidebarLayout(),
      dispatch: (op) => {
        const layout = useSidebarLayoutStore.getState().layout
        if (!layout) return false
        useSidebarLayoutStore.setState({ layout: applySidebarOp(layout, op) })
        return true
      }
    })
    render(<RailProjectChats project={project} isOpenProject />)
    expect(screen.queryByTestId('rail-archived-shelf')).toBeNull()
    act(() => {
      useSidebarLayoutStore
        .getState()
        .dispatch({ op: 'setArchived', id: 'a', archived: true, at: 10 })
    })
    expect(rows().map((row) => row.getAttribute('aria-label'))).toEqual(['Chat b'])
    const shelf = screen.getByRole('button', { name: 'Archived (1)' })
    expect(shelf).toHaveAttribute('aria-expanded', 'false')
    expect(screen.queryByRole('list', { name: 'Archived chats' })).toBeNull()
    fireEvent.click(shelf)
    expect(shelf).toHaveAttribute('aria-expanded', 'true')
    const archivedList = screen.getByRole('list', { name: 'Archived chats' })
    expect(within(archivedList).getByRole('button', { name: 'Chat a' })).toBeInTheDocument()
    expect(useSidebarLayoutStore.getState().layout?.sections['archived:p1']).toEqual({
      collapsed: false
    })
  })

  it('draws a folder row that folds its chats and files a chat dropped on it', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 3), entry('b', 2), entry('c', 1)] })
    useSidebarLayoutStore.setState({
      layout: emptySidebarLayout(),
      dispatch: (op) => {
        const layout = useSidebarLayoutStore.getState().layout
        if (!layout) return false
        useSidebarLayoutStore.setState({ layout: applySidebarOp(layout, op) })
        return true
      }
    })
    render(<RailProjectChats project={project} isOpenProject />)
    act(() => {
      const { dispatch } = useSidebarLayoutStore.getState()
      dispatch({
        op: 'addFolder',
        id: 'f',
        projectId: 'p1',
        name: 'Docs',
        before: null,
        after: null
      })
      dispatch({ op: 'fileChat', id: 'b', folderId: 'f' })
    })
    const folder = screen.getByRole('button', { name: 'Docs, folder, 1 chat' })
    expect(folder).toHaveAttribute('aria-expanded', 'true')
    expect(rows().map((row) => row.getAttribute('aria-label'))).toEqual([
      'Docs, folder, 1 chat',
      'Chat b',
      'Chat a',
      'Chat c'
    ])
    fireEvent.click(folder)
    expect(folder).toHaveAttribute('aria-expanded', 'false')
    expect(rows().map((row) => row.getAttribute('aria-label'))).toEqual([
      'Docs, folder, 1 chat',
      'Chat a',
      'Chat c'
    ])
    expect(useSidebarLayoutStore.getState().layout?.folders.f?.collapsed).toBe(true)
    mocks.paneDnd.dragPayload = { type: 'chat', sessionId: 'c' }
    cleanup()
    render(<RailProjectChats project={project} isOpenProject />)
    const target = screen.getByRole('button', { name: 'Docs, folder, 1 chat' })
    fireEvent.dragOver(target, { dataTransfer: { dropEffect: 'none' } })
    expect(target.closest('[data-drop-into]')).not.toBeNull()
    mocks.paneDnd.endChatDrag.mockClear()
    fireEvent.drop(target, { dataTransfer: { dropEffect: 'move' } })
    expect(useSidebarLayoutStore.getState().layout?.chats.c).toEqual({ folderId: 'f' })
    expect(mocks.paneDnd.endChatDrag).toHaveBeenCalledTimes(1)
    expect(screen.getByRole('button', { name: 'Docs, folder, 2 chats' })).toBeInTheDocument()
    expect(rows().map((row) => row.getAttribute('aria-label'))).toEqual([
      'Docs, folder, 2 chats',
      'Chat a'
    ])
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('lists only the chats the Rail filter keeps, unfolded, with no Archived shelf', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 3), entry('b', 2), entry('c', 1)] })
    useSidebarLayoutStore.setState({
      layout: applySidebarOp(
        applySidebarOp(emptySidebarLayout(), {
          op: 'foldProjects',
          ids: ['p1'],
          collapsed: true
        }),
        { op: 'setArchived', id: 'c', archived: true, at: 1 }
      ),
      dispatch: () => true
    })
    render(
      <RailFilterHitsProvider
        value={new Map([['p1', { all: false, chatIds: ['b'], folderIds: [] }]])}
      >
        <RailProjectChats project={project} isOpenProject />
      </RailFilterHitsProvider>
    )
    expect(rows().map((row) => row.getAttribute('aria-label'))).toEqual(['Chat b'])
    expect(screen.queryByTestId('rail-archived-shelf')).toBeNull()
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('moves between rows on Up and Down, pins on P and archives on E', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 3), entry('b', 2), entry('c', 1)] })
    useSidebarLayoutStore.setState({
      layout: emptySidebarLayout(),
      dispatch: (op) => {
        const layout = useSidebarLayoutStore.getState().layout
        if (!layout) return false
        useSidebarLayoutStore.setState({ layout: applySidebarOp(layout, op) })
        return true
      }
    })
    render(
      <div data-rail-rows>
        <RailProjectChats project={project} isOpenProject />
      </div>
    )
    const chatA = screen.getByRole('button', { name: 'Chat a' })
    chatA.focus()
    fireEvent.keyDown(chatA, { key: 'ArrowDown' })
    expect(screen.getByRole('button', { name: 'Chat b' })).toHaveFocus()
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat b' }), { key: 'ArrowUp' })
    expect(chatA).toHaveFocus()
    fireEvent.keyDown(chatA, { key: 'ArrowUp' })
    expect(chatA).toHaveFocus()
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat c' }), { key: 'p' })
    expect(useSidebarLayoutStore.getState().layout?.chats.c?.pinKey).toBeDefined()
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat b' }), { key: 'e' })
    expect(useSidebarLayoutStore.getState().layout?.chats.b?.archivedAt).toBeDefined()
    expect(rows().map((row) => row.getAttribute('aria-label'))).toEqual([
      'Chat c, pinned',
      'Chat a'
    ])
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('hands focus to the next row before E archives the focused chat', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 3), entry('b', 2), entry('c', 1)] })
    useSidebarLayoutStore.setState({
      layout: emptySidebarLayout(),
      dispatch: (op) => {
        const layout = useSidebarLayoutStore.getState().layout
        if (!layout) return false
        useSidebarLayoutStore.setState({ layout: applySidebarOp(layout, op) })
        return true
      }
    })
    render(
      <div data-rail-rows>
        <RailProjectChats project={project} isOpenProject />
      </div>
    )
    const chatB = screen.getByRole('button', { name: 'Chat b' })
    chatB.focus()
    fireEvent.keyDown(chatB, { key: 'e' })
    expect(useSidebarLayoutStore.getState().layout?.chats.b?.archivedAt).toBeDefined()
    expect(screen.getByRole('button', { name: 'Chat c' })).toHaveFocus()
    // The last row hands focus to the row above it.
    const chatC = screen.getByRole('button', { name: 'Chat c' })
    fireEvent.keyDown(chatC, { key: 'e' })
    expect(screen.getByRole('button', { name: 'Chat a' })).toHaveFocus()
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('moves between rows and goes to the project on Left before the layout is read', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 2), entry('b', 1)] })
    render(
      <div data-rail-rows>
        <button type="button" data-rail-row="project" data-rail-project="p1">
          Alpha
        </button>
        <RailProjectChats project={project} isOpenProject />
      </div>
    )
    const chatB = screen.getByRole('button', { name: 'Chat b' })
    chatB.focus()
    fireEvent.keyDown(chatB, { key: 'ArrowUp' })
    expect(screen.getByRole('button', { name: 'Chat a' })).toHaveFocus()
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat a' }), { key: 'ArrowLeft' })
    expect(screen.getByRole('button', { name: 'Alpha' })).toHaveFocus()
  })

  it('takes no drop on a row while nothing of this list is dragged', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 2), entry('b', 1)] })
    useSidebarLayoutStore.setState({ layout: emptySidebarLayout(), dispatch: () => true })
    mocks.paneDnd.dragPayload = { type: 'chat', sessionId: 'elsewhere' }
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.dragOver(screen.getByRole('button', { name: 'Chat a' }), {
      clientY: -1,
      dataTransfer: { dropEffect: 'none' }
    })
    expect(document.querySelector('[data-drop-edge]')).toBeNull()
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('shows a folder the filter keeps by its name, and the one being named, even empty', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 3), entry('b', 2)] })
    let layout = emptySidebarLayout()
    for (const [id, name] of [
      ['specs', 'Specs'],
      ['new', 'New folder'],
      ['other', 'Other']
    ]) {
      layout = applySidebarOp(layout, {
        op: 'addFolder',
        id,
        projectId: 'p1',
        name,
        before: null,
        after: null
      })
    }
    useSidebarLayoutStore.setState({ layout, dispatch: () => true })
    act(() => useRailFolderRename.getState().start('new'))
    render(
      <RailFilterHitsProvider
        value={new Map([['p1', { all: false, chatIds: ['b'], folderIds: ['specs'] }]])}
      >
        <RailProjectChats project={project} isOpenProject />
      </RailFilterHitsProvider>
    )
    expect(screen.getByRole('button', { name: 'Specs, folder, 0 chats' })).toBeInTheDocument()
    expect(screen.getByRole('textbox', { name: 'Rename folder New folder' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /^Other, folder/ })).toBeNull()
    act(() => useRailFolderRename.getState().stop())
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('expands the collapsed Rail to name a new folder, which it has no row for', () => {
    resetShellLayoutStoreForTests()
    useShellLayoutStore.setState({ status: 'ready' })
    useShellLayoutStore.getState().setRailExpanded(false)
    useSidebarLayoutStore.setState({ layout: emptySidebarLayout(), dispatch: () => true })
    const id = createChatFolder(emptySidebarLayout(), 'p1')
    expect(id).not.toBeNull()
    expect(useRailFolderRename.getState().editingId).toBe(id)
    expect(useShellLayoutStore.getState().railExpanded).toBe(true)
    act(() => useRailFolderRename.getState().stop())
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('saves no fold from a folder the filter holds open', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 3), entry('b', 2)] })
    const dispatch = vi.fn(() => true)
    useSidebarLayoutStore.setState({
      layout: applySidebarOp(
        applySidebarOp(emptySidebarLayout(), {
          op: 'addFolder',
          id: 'f',
          projectId: 'p1',
          name: 'Docs',
          before: null,
          after: null
        }),
        { op: 'fileChat', id: 'b', folderId: 'f' }
      ),
      dispatch
    })
    render(
      <RailFilterHitsProvider
        value={new Map([['p1', { all: false, chatIds: ['b'], folderIds: [] }]])}
      >
        <RailProjectChats project={project} isOpenProject />
      </RailFilterHitsProvider>
    )
    const folder = screen.getByRole('button', { name: 'Docs, folder, 1 chat' })
    expect(folder).toHaveAttribute('aria-expanded', 'true')
    fireEvent.click(folder)
    expect(dispatch).not.toHaveBeenCalled()
    // Left and Right save no fold either.
    fireEvent.keyDown(folder, { key: 'ArrowLeft' })
    fireEvent.keyDown(folder, { key: 'ArrowRight' })
    expect(dispatch).not.toHaveBeenCalled()
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('keeps a new folder past the row limit on screen while it is named', () => {
    useAcpStore.setState({ sessionIndex: Array.from({ length: 5 }, (_, i) => entry(`c${i}`, i)) })
    liveLayout()
    render(<RailProjectChats project={project} isOpenProject />)
    // Folder g and its four chats take the first five rows; the new folder is the sixth.
    act(() => addFolder('g', 'Old', null, ['c1', 'c2', 'c3', 'c4']))
    act(() => {
      createChatFolder(useSidebarLayoutStore.getState().layout, 'p1')
    })
    expect(screen.getByRole('textbox', { name: 'Rename folder New folder' })).toBeInTheDocument()
    act(() => useRailFolderRename.getState().stop())
    expect(screen.queryByRole('button', { name: 'New folder, folder, 0 chats' })).toBeNull()
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('offers no Rename on an archived chat (the shelf has no rename field)', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 3), entry('b', 2)] })
    useSidebarLayoutStore.setState({
      layout: emptySidebarLayout(),
      dispatch: (op) => {
        const layout = useSidebarLayoutStore.getState().layout
        if (!layout) return false
        useSidebarLayoutStore.setState({ layout: applySidebarOp(layout, op) })
        return true
      }
    })
    render(<RailProjectChats project={project} isOpenProject />)
    act(() => {
      useSidebarLayoutStore
        .getState()
        .dispatch({ op: 'setArchived', id: 'a', archived: true, at: 10 })
    })
    fireEvent.click(screen.getByRole('button', { name: 'Archived (1)' }))
    const archivedList = screen.getByRole('list', { name: 'Archived chats' })
    const row = within(archivedList).getByRole('button', { name: 'Chat a' })
    fireEvent.keyDown(row, { key: 'F2' })
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument()
    fireEvent.contextMenu(row)
    const menu = await screen.findByTestId('rail-chat-menu')
    const items = within(menu)
      .getAllByRole('menuitem')
      .map((item) => item.textContent?.trim())
    expect(items).toContain('Unarchive')
    expect(items).not.toContain('Rename')
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('takes no drop on a row while nothing of this list is dragged', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 2), entry('b', 1)] })
    useSidebarLayoutStore.setState({ layout: emptySidebarLayout(), dispatch: () => true })
    mocks.paneDnd.dragPayload = { type: 'chat', sessionId: 'elsewhere' }
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.dragOver(screen.getByRole('button', { name: 'Chat a' }), {
      clientY: -1,
      dataTransfer: { dropEffect: 'none' }
    })
    expect(document.querySelector('[data-drop-edge]')).toBeNull()
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('does not drag a chat of a project that is not open (a pane would refuse it)', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} />)
    const row = screen.getByRole('button', { name: 'Chat a' })
    expect(row).not.toHaveAttribute('draggable', 'true')
    fireEvent.dragStart(row)
    expect(mocks.paneDnd.startChatDrag).not.toHaveBeenCalled()
    expect(list().parentElement?.closest('[data-open-project]')).toBeNull()
  })

  it('does not open on the click right after a drag ends, then opens on the next click', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    const row = screen.getByRole('button', { name: 'Chat a' })
    fireEvent.dragStart(row)
    fireEvent.dragEnd(row)
    fireEvent.click(row)
    expect(mocks.openHistorySession).not.toHaveBeenCalled()
    expect(mocks.addAgentChatTab).not.toHaveBeenCalled()
    fireEvent.click(row)
    expect(mocks.openHistorySession).toHaveBeenCalledWith('a')
  })

  it('dims the dragged row like a dragged tab, scale off with reduced motion', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 2), entry('b', 1)] })
    mocks.paneDnd.dragPayload = { type: 'chat', sessionId: 'b' }
    render(<RailProjectChats project={project} isOpenProject />)
    const dragged = screen.getByRole('button', { name: 'Chat b' })
    expect(dragged).toHaveAttribute('data-dragging')
    expect(dragged).toHaveClass('opacity-50', 'scale-[0.98]', 'motion-reduce:scale-100')
    const other = screen.getByRole('button', { name: 'Chat a' })
    expect(other).not.toHaveAttribute('data-dragging')
    expect(other).not.toHaveClass('opacity-50')
  })
})

describe('RailProjectChats row menu', () => {
  it('opens the Paper chat row menu on right-click', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.contextMenu(screen.getByRole('button', { name: 'Chat a' }))
    const menu = await screen.findByTestId('rail-chat-menu')
    expect(
      within(menu)
        .getAllByRole('menuitem')
        .map((item) => item.textContent?.trim())
    ).toEqual([
      'Reload this chat',
      'Open in split',
      'Open in new window',
      'Open terminal here',
      'Open in file explorer',
      'Copy path',
      'Copy chat reference',
      'Copy chat ID',
      'Rename',
      'Delete chat'
    ])
  })

  it('opens the same menu from the row "…" button, which sits in place of the trail', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    const more = screen.getByRole('button', { name: 'More actions for Chat a' })
    expect(more).toHaveAttribute('aria-haspopup', 'menu')
    expect(more).toHaveClass('opacity-0', 'group-hover/rail-chat:opacity-100')
    fireEvent.click(more)
    const menu = await screen.findByTestId('rail-chat-menu')
    expect(within(menu).getByRole('menuitem', { name: 'Delete chat' })).toBeInTheDocument()
    expect(mocks.openHistorySession).not.toHaveBeenCalled()
  })

  it('opens the menu with Shift+F10 on the row', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat a' }), {
      key: 'F10',
      shiftKey: true
    })
    expect(await screen.findByTestId('rail-chat-menu')).toBeInTheDocument()
  })

  it('disables the folder items for a chat with no cwd', async () => {
    useAcpStore.setState({ sessionIndex: [{ ...entry('a', 1), cwd: undefined } as never] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.contextMenu(screen.getByRole('button', { name: 'Chat a' }))
    const menu = await screen.findByTestId('rail-chat-menu')
    for (const name of ['Open terminal here', 'Open in file explorer', 'Copy path']) {
      expect(within(menu).getByRole('menuitem', { name })).toHaveAttribute('data-disabled')
    }
  })

  it('deletes the chat only after the confirm, and logs it from the Rail', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.contextMenu(screen.getByRole('button', { name: 'Chat a' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete chat' }))
    const dialog = await screen.findByRole('alertdialog')
    expect(dialog).toHaveTextContent('Delete “Chat a”? This action cannot be undone.')
    expect(mocks.deleteHistorySession).not.toHaveBeenCalled()
    fireEvent.click(within(dialog).getByRole('button', { name: 'Delete' }))
    await waitFor(() => expect(mocks.deleteHistorySession).toHaveBeenCalledWith('a'))
    expect(mocks.logFrontendError).toHaveBeenCalledWith(
      expect.objectContaining({ message: expect.stringContaining('delete chat a') })
    )
  })

  it('renames the chat in place from the row menu: Enter stores the new title', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.contextMenu(screen.getByRole('button', { name: 'Chat a' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    const input = screen.getByRole('textbox', { name: 'Rename Chat a' })
    expect(input).toHaveValue('Chat a')
    fireEvent.change(input, { target: { value: '  Login fix  ' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(mocks.renameChat).toHaveBeenCalledWith('a', 'Login fix')
    expect(mocks.renameChat).toHaveBeenCalledTimes(1)
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Login fix' })).toBeInTheDocument()
    expect(useAcpStore.getState().sessionIndex[0]?.title).toBe('Login fix')
  })

  it('opens the rename field with F2 on the row; Escape keeps the title', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat a' }), { key: 'F2' })
    const input = screen.getByRole('textbox', { name: 'Rename Chat a' })
    fireEvent.change(input, { target: { value: 'Nope' } })
    fireEvent.keyDown(input, { key: 'Escape' })
    fireEvent.blur(input)
    expect(mocks.renameChat).not.toHaveBeenCalled()
    expect(screen.getByRole('button', { name: 'Chat a' })).toBeInTheDocument()
  })

  it('saves when the field loses focus, and a blank title changes nothing', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1), entry('b', 2)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat a' }), { key: 'F2' })
    const blank = screen.getByRole('textbox', { name: 'Rename Chat a' })
    fireEvent.change(blank, { target: { value: '   ' } })
    fireEvent.blur(blank)
    expect(mocks.renameChat).not.toHaveBeenCalled()
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat b' }), { key: 'F2' })
    const input = screen.getByRole('textbox', { name: 'Rename Chat b' })
    fireEvent.change(input, { target: { value: 'Notes' } })
    fireEvent.blur(input)
    expect(mocks.renameChat).toHaveBeenCalledWith('b', 'Notes')
  })

  it('puts the old title back and tells the user when the host refuses', async () => {
    mocks.renameChat.mockRejectedValue(new Error('disk full'))
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat a' }), { key: 'F2' })
    const input = screen.getByRole('textbox', { name: 'Rename Chat a' })
    fireEvent.change(input, { target: { value: 'Login fix' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    await waitFor(() => expect(screen.getByRole('button', { name: 'Chat a' })).toBeInTheDocument())
    expect(mocks.toastError).toHaveBeenCalledWith('Could not rename the chat. Try again.')
  })

  it('puts focus back on the row after Enter, so F2 works again', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat a' }), { key: 'F2' })
    const input = screen.getByRole('textbox', { name: 'Rename Chat a' })
    fireEvent.change(input, { target: { value: 'Renamed' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    await waitFor(() =>
      expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Renamed' }))
    )
  })

  it('closes the field when its chat is deleted elsewhere', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1), entry('b', 2)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat a' }), { key: 'F2' })
    expect(screen.getByRole('textbox')).toBeInTheDocument()
    act(() => useAcpStore.setState({ sessionIndex: [entry('b', 2)] }))
    act(() => useAcpStore.setState({ sessionIndex: [entry('a', 1), entry('b', 2)] }))
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument()
    expect(mocks.renameChat).not.toHaveBeenCalled()
  })

  it('keeps a row past "Show more" on screen while it is renamed', () => {
    useAcpStore.setState({
      sessionIndex: Array.from({ length: 7 }, (_, i) => entry(`c${i}`, i))
    })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.click(screen.getByRole('button', { name: 'Show 2 more' }))
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat c0' }), { key: 'F2' })
    fireEvent.click(screen.getByRole('button', { name: 'Show less' }))
    expect(screen.getByRole('textbox', { name: 'Rename Chat c0' })).toBeInTheDocument()
  })

  it('rolls a folded chain back to the title stored on the renamed session', async () => {
    mocks.renameChat.mockRejectedValue(new Error('refused'))
    useAcpStore.setState({
      sessionIndex: [
        { ...entry('root', 1), title: 'Plans' },
        { ...entry('tip', 2), title: '', continuedFrom: 'root' } as never
      ]
    })
    render(<RailProjectChats project={project} isOpenProject />)
    const row = rows()[0] as HTMLElement
    fireEvent.keyDown(row, { key: 'F2' })
    const input = screen.getByRole('textbox')
    fireEvent.change(input, { target: { value: 'New name' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    await waitFor(() => expect(mocks.toastError).toHaveBeenCalled())
    const tip = useAcpStore.getState().sessionIndex.find((e) => e.id === 'tip')
    await waitFor(() => expect(tip?.title ?? '').not.toBe('New name'))
    expect(useAcpStore.getState().sessionIndex.find((e) => e.id === 'tip')?.title).toBe('')
  })

  it('keeps the chat when the confirm is cancelled', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.contextMenu(screen.getByRole('button', { name: 'Chat a' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete chat' }))
    fireEvent.click(
      within(await screen.findByRole('alertdialog')).getByRole('button', { name: 'Cancel' })
    )
    await waitFor(() => expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument())
    expect(mocks.deleteHistorySession).not.toHaveBeenCalled()
  })
})

describe('RailProjectChats open in new window (#2476)', () => {
  const tauriWindow = window as unknown as { __TAURI_INTERNALS__?: Record<string, unknown> }
  let open: ReturnType<typeof vi.spyOn>

  beforeEach(() => {
    _resetThreadWindowsForTesting()
    open = vi.spyOn(window, 'open').mockReturnValue({ focus: vi.fn(), closed: false } as never)
  })

  afterEach(() => {
    open.mockRestore()
    delete tauriWindow.__TAURI_INTERNALS__
  })

  it('shows the pop out button beside "…", over the row, with the hover actions', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    const popout = screen.getByRole('button', { name: 'Open Chat a in new window' })
    // Absolute, so the hover moves nothing in the row; 36px in, 4px left of "…".
    expect(popout).toHaveClass('absolute', 'right-9', 'size-5', 'opacity-0')
    expect(popout).toHaveClass('group-hover/rail-chat:opacity-100', 'focus-visible:opacity-100')
    expect(popout).toHaveClass('motion-reduce:transition-none')
    expect(screen.getByRole('button', { name: 'More actions for Chat a' })).toHaveClass('right-3')
    // The title fades out before both buttons instead of being shortened.
    expect(screen.getByText('Chat a')).toHaveClass(
      'group-hover/rail-chat:fade-before-chat-row-actions'
    )
  })

  it('opens the chat in a named popup window and not in this window', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.click(screen.getByRole('button', { name: 'Open Chat a in new window' }))
    expect(open).toHaveBeenCalledTimes(1)
    const [url, name, features] = open.mock.calls[0] as [string, string, string]
    expect(url).toBe(`${window.location.origin}${window.location.pathname}#/popout/c/a`)
    expect(name).toBe('troupe-chat-a')
    expect(features).toMatch(/^popup=yes,width=\d+,height=\d+,left=-?\d+,top=-?\d+$/)
    expect(mocks.openHistorySession).not.toHaveBeenCalled()
    expect(mocks.addAgentChatTab).not.toHaveBeenCalled()
  })

  it('opens it from the row menu too', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    fireEvent.contextMenu(screen.getByRole('button', { name: 'Chat a' }))
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Open in new window' }))
    expect(open).toHaveBeenCalledWith(
      expect.stringMatching(/#\/popout\/c\/a$/),
      'troupe-chat-a',
      expect.any(String)
    )
  })

  it('offers neither the button nor the menu item in the Tauri app', async () => {
    tauriWindow.__TAURI_INTERNALS__ = {}
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(<RailProjectChats project={project} isOpenProject />)
    expect(screen.queryByRole('button', { name: /in new window$/ })).not.toBeInTheDocument()
    expect(screen.getByText('Chat a')).not.toHaveClass(
      'group-hover/rail-chat:fade-before-chat-row-actions'
    )
    fireEvent.contextMenu(screen.getByRole('button', { name: 'Chat a' }))
    const menu = await screen.findByTestId('rail-chat-menu')
    expect(within(menu).queryByRole('menuitem', { name: 'Open in new window' })).toBeNull()
  })

  it('draws no pop out button on the collapsed Rail', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    render(
      <RailDensityProvider density="collapsed">
        <RailProjectChats project={project} isOpenProject />
      </RailDensityProvider>
    )
    expect(screen.queryByRole('button', { name: /in new window$/ })).not.toBeInTheDocument()
  })
})

describe('RailProjectChats on the collapsed Rail', () => {
  const renderCollapsed = () =>
    render(
      <RailDensityProvider density="collapsed">
        <RailProjectChats project={project} isOpenProject />
      </RailDensityProvider>
    )
  const peek = () => screen.findByTestId('rail-chat-peek')

  it('takes Up, Down and Left between the project icon and its chat icons', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 2), entry('b', 1)] })
    render(
      <RailDensityProvider density="collapsed">
        <div data-rail-rows>
          <ProjectIconItem
            project={project}
            isActive
            onClick={() => undefined}
            onContextMenu={() => undefined}
          />
          <RailProjectChats project={project} isOpenProject />
        </div>
      </RailDensityProvider>
    )
    const icon = screen.getByRole('button', { name: /^Project: Alpha/ })
    const chatA = screen.getByRole('button', { name: 'Chat a' })
    const chatB = screen.getByRole('button', { name: 'Chat b' })
    icon.focus()
    fireEvent.keyDown(icon, { key: 'ArrowDown' })
    expect(chatA).toHaveFocus()
    fireEvent.keyDown(chatA, { key: 'ArrowDown' })
    expect(chatB).toHaveFocus()
    fireEvent.keyDown(chatB, { key: 'ArrowLeft' })
    expect(icon).toHaveFocus()
    fireEvent.keyDown(chatA, { key: 'ArrowUp' })
    expect(icon).toHaveFocus()
  })

  it('draws one agent icon per chat at the same 30px row, no title and no trail', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 2), entry('b', 1)] })
    seedChatActivity({ a: { needsYou: true } })
    renderCollapsed()
    const row = screen.getByRole('button', { name: 'Chat a, Needs you' })
    expect(row).toHaveClass('h-7.5', 'justify-center')
    expect(row).not.toHaveClass('pl-8.75')
    expect(row).toHaveTextContent('')
    expect(row).not.toHaveAttribute('title')
    expect(screen.queryByRole('button', { name: /^More actions/ })).not.toBeInTheDocument()
  })

  it('maps each live state to a mark on the icon: dots, and a mini spinner while running', () => {
    useAcpStore.setState({
      sessionIndex: [entry('n', 4), entry('r', 3), entry('d', 2), entry('i', 1)]
    })
    seedChatActivity({ n: { needsYou: true }, r: { busy: true }, d: { unread: true } })
    renderCollapsed()
    const mark = (name: string) =>
      screen.getByRole('button', { name }).querySelector('[data-rail-chat-status]')
    expect(mark('Chat n, Needs you')).toHaveClass('bg-warning', 'size-1.5', 'rounded-full')
    // A blue dot means "finished, not opened yet", so running is a spinner.
    const running = mark('Chat r, Running')
    expect(running).toHaveClass('size-2.5', 'text-primary')
    expect(running?.querySelector('.tm-comet')).toBeInTheDocument()
    expect(mark('Chat d, Finished · not opened yet')).toHaveClass('bg-primary', 'size-1.5')
    expect(mark('Chat i')).toBeNull()
  })

  it('reads "···" for Show N more, with the words in its name', () => {
    useAcpStore.setState({ sessionIndex: Array.from({ length: 7 }, (_, i) => entry(`c${i}`, i)) })
    renderCollapsed()
    const more = screen.getByRole('button', { name: 'Show 2 more chats' })
    expect(more).toHaveTextContent('···')
    expect(more).toHaveClass('h-7.5', 'justify-center')
    fireEvent.click(more)
    expect(rows().filter((row) => row.getAttribute('aria-label')?.startsWith('Chat'))).toHaveLength(
      7
    )
  })

  it('opens the chat peek on hover: the project row and the chat rows, hovered row filled', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 2), entry('b', 1)] })
    renderCollapsed()
    const railRow = screen.getByRole('button', { name: 'Chat b' })
    fireEvent.pointerEnter(railRow)
    const panel = await peek()
    expect(panel).toHaveClass('w-60', 'rounded-[10px]', 'p-1', 'gap-px', 'outline-popover-edge')
    expect(panel).toHaveTextContent('Alpha')
    const peekRows = within(panel)
      .getAllByRole('button')
      .filter((button) => !isRowAction(button))
    expect(peekRows.map((row) => row.textContent)).toEqual([
      expect.stringContaining('Chat a'),
      expect.stringContaining('Chat b')
    ])
    expect(within(panel).getByRole('button', { name: 'Chat b' })).toHaveAttribute(
      'data-highlighted'
    )
    expect(within(panel).getByRole('button', { name: 'Chat a' })).not.toHaveAttribute(
      'data-highlighted'
    )
  })

  it('opens on keyboard focus and closes on Escape', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    renderCollapsed()
    // The peek opens on a timer. Run it inside act so the peek's effects,
    // its Escape listener among them, have run before the key press.
    vi.useFakeTimers()
    try {
      fireEvent.focus(screen.getByRole('button', { name: 'Chat a' }))
      act(() => {
        vi.advanceTimersByTime(RAIL_HOVER_OPEN_DELAY)
      })
    } finally {
      vi.useRealTimers()
    }
    await peek()
    fireEvent.keyDown(document.body, { key: 'Escape' })
    await waitFor(() => expect(screen.queryByTestId('rail-chat-peek')).toBeNull())
  })

  it('opens the chat from the peek, logs it and closes', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 2), entry('b', 1)] })
    renderCollapsed()
    fireEvent.pointerEnter(screen.getByRole('button', { name: 'Chat a' }))
    const panel = await peek()
    fireEvent.click(within(panel).getByRole('button', { name: 'Chat b' }))
    expect(mocks.openHistorySession).toHaveBeenCalledWith('b')
    expect(mocks.logFrontendError).toHaveBeenCalledWith({
      level: 'info',
      source: 'Rail',
      message: '[rail] peek open chat b'
    })
    await waitFor(() => expect(screen.queryByTestId('rail-chat-peek')).toBeNull())
  })

  it('shows the rename field in the peek for a chat in a folded folder', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 2), entry('b', 1)] })
    liveLayout()
    act(() => {
      addFolder('f', 'Docs', null, ['b'])
      useSidebarLayoutStore
        .getState()
        .dispatch({ op: 'setCollapsed', target: 'folder', id: 'f', collapsed: true })
    })
    renderCollapsed()
    // The collapsed Rail lists every chat as an icon, the folded folder's too.
    fireEvent.keyDown(screen.getByRole('button', { name: 'Chat b' }), { key: 'F2' })
    const panel = await peek()
    expect(within(panel).getByRole('textbox', { name: 'Rename Chat b' })).toBeInTheDocument()
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
  })

  it('drags a collapsed Rail icon into a pane', () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 1)] })
    renderCollapsed()
    const row = screen.getByRole('button', { name: 'Chat a' })
    expect(row).toHaveAttribute('draggable', 'true')
    fireEvent.dragStart(row)
    expect(mocks.paneDnd.startChatDrag).toHaveBeenCalledWith('a', expect.anything())
  })

  it('hides the peek when a drag starts from it and unmounts it when the drag ends', async () => {
    useAcpStore.setState({ sessionIndex: [entry('a', 2), entry('b', 1)] })
    renderCollapsed()
    fireEvent.pointerEnter(screen.getByRole('button', { name: 'Chat a' }))
    const panel = await peek()
    const peekRow = within(panel).getByRole('button', { name: 'Chat b' })
    fireEvent.dragStart(peekRow)
    expect(mocks.paneDnd.startChatDrag).toHaveBeenCalledWith('b', expect.anything())
    expect(mocks.logFrontendError).toHaveBeenCalledWith({
      level: 'info',
      source: 'Rail',
      message: '[rail] peek drag chat b'
    })
    // Still mounted (it is the drag source) but closed and hidden.
    await waitFor(() => expect(panel).toHaveAttribute('data-state', 'closed'))
    expect(panel).toBeInTheDocument()
    expect(panel).toHaveClass('data-[state=closed]:invisible')
    fireEvent.dragEnd(peekRow)
    await waitFor(() => expect(screen.queryByTestId('rail-chat-peek')).toBeNull())
    expect(mocks.openHistorySession).not.toHaveBeenCalled()
  })
})
