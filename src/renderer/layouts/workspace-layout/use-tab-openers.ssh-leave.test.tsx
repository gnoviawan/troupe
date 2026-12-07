import { fireEvent, render, renderHook, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const { openProjectCanvas, tauriRef } = vi.hoisted(() => ({
  openProjectCanvas: vi.fn(),
  tauriRef: { current: true }
}))

vi.mock('@/lib/api', () => ({
  sshApi: {},
  persistenceApi: {
    read: vi.fn(async () => ({ success: false, error: 'missing', code: 'KEY_NOT_FOUND' })),
    write: vi.fn(async () => ({ success: true, data: undefined }))
  }
}))
vi.mock('@/lib/tauri-runtime', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  isTauriContext: () => tauriRef.current
}))
vi.mock('@/lib/open-project-canvas', () => ({ openProjectCanvas }))
vi.mock('@/components/shell/use-new-chat', () => ({ openNewChatOnWorkspace: vi.fn() }))
vi.mock('@/hooks/use-worktree-shortcuts', () => ({ WORKTREE_EVENTS: { OPEN_TERMINAL: 'x' } }))
vi.mock('@/lib/active-working-copy', () => ({
  getActiveWorkingCopy: vi.fn(() => null),
  reportUnresolvedWorkingCopy: vi.fn()
}))
vi.mock('@/lib/agent-launch', () => ({ launchAgentInPane: vi.fn() }))
vi.mock('@/lib/agents/agent-registry', () => ({ BUILT_IN_AGENTS: [] }))
vi.mock('@/lib/browser-api', () => ({ newUserBrowserTabId: vi.fn(() => 'browser-1') }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(async () => {}) }))
vi.mock('@/lib/terminal-spawn', () => ({
  openTerminalFromProfile: vi.fn(),
  spawnTerminalInPane: vi.fn()
}))
vi.mock('@/stores/browser-session-store', () => ({
  useBrowserSessionStore: { getState: () => ({ createTab: vi.fn() }) }
}))
vi.mock('@/components/ProjectSidebar', () => ({ ProjectSidebar: () => null }))
vi.mock('@/components/shell/RailFooter', () => ({ RailFooter: () => null }))
vi.mock('@/components/shell/RailHeader', () => ({ RailHeader: () => null }))
vi.mock('@/components/shell/rail/RailProjectChats', () => ({
  RailProjectChats: () => null
}))
vi.mock('@/components/shell/rail/worktree-switcher', () => ({
  RailWorktreeSwitcherProvider: ({ children }: { children: React.ReactNode }) => children
}))
vi.mock('@/components/shell/use-new-chat', () => ({ useNewChat: () => vi.fn() }))
vi.mock('@/components/shell/use-shortcut-label', () => ({
  useShortcutLabel: () => '⌘K'
}))
vi.mock('@/components/shell/shell-log', () => ({ logRailEvent: vi.fn() }))

import { RailBody } from '@/components/shell/RailBody'
import { TooltipProvider } from '@/components/ui/tooltip'
import { useTabOpeners } from '@/layouts/workspace-layout/use-tab-openers'
import { useProjectStore } from '@/stores/project-store'
import { useSSHStore } from '@/stores/ssh-store'
import { useWorkspaceStore } from '@/stores/workspace-store'

const project = { id: 'p1', name: 'termul', path: '/work', isGitRepo: true }

function leafPane(tabs: Array<{ type: string; id: string; projectId?: string }> = []): unknown {
  return { type: 'leaf', id: 'pane-1', tabs, activeTabId: null }
}

function rootTabs(): Array<{ type: string; id: string; projectId?: string }> {
  const root = useWorkspaceStore.getState().root
  return root.type === 'leaf' ? root.tabs : []
}

beforeEach(() => {
  vi.clearAllMocks()
  useProjectStore.setState({
    activeProjectId: 'p1',
    projects: [project]
  } as never)
  useWorkspaceStore.setState({
    root: leafPane(),
    activePaneId: 'pane-1',
    activeProjectId: 'p1',
    agentLauncherPaneId: null
  } as never)
  useSSHStore.setState({ workspaceOpen: false })
})

describe('handleOpenCanvas (useTabOpeners)', () => {
  it('leaves an open SSH workspace and opens the canvas tab', () => {
    useSSHStore.setState({ workspaceOpen: true, selectedProfileId: 'host-1' })
    const { result } = renderHook(() =>
      useTabOpeners({
        activeProject: project as never,
        activeProjectId: 'p1',
        pathname: '/workspace',
        navigate: vi.fn() as never,
        setIsCommandPaletteOpen: vi.fn(),
        gitSheetOpen: false,
        gitSheetProjectId: null,
        closeGitSheet: vi.fn()
      })
    )
    result.current.handleOpenCanvas()

    expect(useSSHStore.getState().workspaceOpen).toBe(false)
    expect(openProjectCanvas).toHaveBeenCalledWith('p1', '/work')
  })

  it('keeps the SSH workspace closed when none is open, and still opens the canvas', () => {
    const { result } = renderHook(() =>
      useTabOpeners({
        activeProject: project as never,
        activeProjectId: 'p1',
        pathname: '/workspace',
        navigate: vi.fn() as never,
        setIsCommandPaletteOpen: vi.fn(),
        gitSheetOpen: false,
        gitSheetProjectId: null,
        closeGitSheet: vi.fn()
      })
    )
    result.current.handleOpenCanvas()

    expect(useSSHStore.getState().workspaceOpen).toBe(false)
    expect(openProjectCanvas).toHaveBeenCalledWith('p1', '/work')
  })
})

describe('RailBody Automations row', () => {
  const baseProps = {
    projects: [project as never],
    activeProjectId: 'p1',
    onSelectProject: vi.fn(),
    onNewProject: vi.fn(),
    onSSHConnect: vi.fn(),
    onSelectSSHProfile: vi.fn(),
    activeSSHProfileId: null,
    onOpenCommandPalette: vi.fn(),
    onOpenCanvas: vi.fn(),
    canOpenCanvas: true,
    isShortcutsOpen: false,
    onShortcutsOpenChange: vi.fn(),
    isThemePickerOpen: false
  }

  it('leaves an open SSH workspace and adds the Automations tab', () => {
    useSSHStore.setState({ workspaceOpen: true, selectedProfileId: 'host-1' })
    render(
      <TooltipProvider>
        <RailBody {...baseProps} />
      </TooltipProvider>
    )

    fireEvent.click(screen.getByRole('button', { name: 'Open automations' }))

    expect(useSSHStore.getState().workspaceOpen).toBe(false)
    expect(rootTabs()).toEqual([expect.objectContaining({ type: 'automations', projectId: 'p1' })])
  })

  it('keeps the SSH workspace closed when none is open, and still adds the tab', () => {
    render(
      <TooltipProvider>
        <RailBody {...baseProps} />
      </TooltipProvider>
    )

    fireEvent.click(screen.getByRole('button', { name: 'Open automations' }))

    expect(useSSHStore.getState().workspaceOpen).toBe(false)
    expect(rootTabs()).toEqual([expect.objectContaining({ type: 'automations', projectId: 'p1' })])
  })
})
