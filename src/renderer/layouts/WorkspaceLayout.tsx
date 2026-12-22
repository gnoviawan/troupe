import type { ShellInfo } from '@shared/types/ipc.types'
import { useCallback, useEffect, useMemo, useState, useSyncExternalStore } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'
import { CanvasMountLayer } from '@/components/canvas/CanvasMountLayer'
import { DevicePendingScreen } from '@/components/DevicePendingScreen'
import { OfflineHostScreen } from '@/components/OfflineHostScreen'
import { Onboarding } from '@/components/onboarding/Onboarding'
import { useOnboardingGate } from '@/components/onboarding/onboarding-gate'
import { RemotePolicyOffScreen } from '@/components/RemotePolicyOffScreen'
import { PrivacyNoticeCard } from '@/components/settings/privacy/PrivacyNoticeCard'
import { HostedFleetLobby } from '@/components/settings/troupe-connect/HostedFleetLobby'
import { HostedLinkConfirm } from '@/components/settings/troupe-connect/HostedLinkConfirm'
import { ShellFrame } from '@/components/shell/ShellFrame'
import { WebTokenGateScreen } from '@/components/WebTokenGateScreen'
import { type NewTabActions, NewTabActionsProvider } from '@/components/workspace/new-tab-actions'
import { useEditorPersistence } from '@/hooks/use-editor-persistence'
import { useFileWatcher } from '@/hooks/use-file-watcher'
import { useMobileWebShell } from '@/hooks/use-mobile-web-shell'
import { useProjectSwitch } from '@/hooks/use-project-switch'
import { useQuickChatRouteSync } from '@/hooks/use-quick-chat-route-sync'
import { useShellUnreadTracker } from '@/hooks/use-shell-unread-tracker'
import { useWorktreeShortcuts } from '@/hooks/use-worktree-shortcuts'
import { useWorkspaceOverlayBackStack } from '@/layouts/use-workspace-overlay-back-stack'
import { MobileWorkspaceShell } from '@/layouts/workspace-layout/MobileWorkspaceShell'
import {
  BackToComputersBar,
  isOpeningFromHome,
  OpeningScreen
} from '@/layouts/workspace-layout/OpeningScreen'
import { useAppClose } from '@/layouts/workspace-layout/use-app-close'
import { useBulkTabClose } from '@/layouts/workspace-layout/use-bulk-tab-close'
import { useCloseActiveTab } from '@/layouts/workspace-layout/use-close-active-tab'
import { useCommandPaletteData } from '@/layouts/workspace-layout/use-command-palette-data'
import { useEditorTabClose } from '@/layouts/workspace-layout/use-editor-tab-close'
import { useOverlayActions } from '@/layouts/workspace-layout/use-overlay-actions'
import { useProjectRootWatch } from '@/layouts/workspace-layout/use-project-root-watch'
import { useShortcutLabels } from '@/layouts/workspace-layout/use-shortcut-labels'
import { useSSHWorkspace } from '@/layouts/workspace-layout/use-ssh-workspace'
import { useTabOpeners } from '@/layouts/workspace-layout/use-tab-openers'
import { useTerminalClose } from '@/layouts/workspace-layout/use-terminal-close'
import { useTerminalTabSync } from '@/layouts/workspace-layout/use-terminal-tab-sync'
import { useWorkspaceBoot } from '@/layouts/workspace-layout/use-workspace-boot'
import { useWorkspaceKeyboard } from '@/layouts/workspace-layout/use-workspace-keyboard'
import { WorkspaceLoadingScreen } from '@/layouts/workspace-layout/WorkspaceLoadingScreen'
import { WorkspaceMain } from '@/layouts/workspace-layout/WorkspaceMain'
import { WorkspaceModals } from '@/layouts/workspace-layout/WorkspaceModals'
import { startCanvasGateway } from '@/lib/canvas-gateway'
import { getActiveHostId } from '@/lib/host-context'
import { LOCAL_HOST_ID } from '@/lib/host-management'
import {
  getPendingOfflineCachedChat,
  subscribePendingOfflineCachedChat
} from '@/lib/push-deep-link'
import { isTauriContext } from '@/lib/tauri-runtime'
import {
  clearPendingHostLinkCode,
  readPendingHostLinkCode
} from '@/lib/troupe-connect/host-link-code'
import { isHostedFleetLobbyActive, isHostedWebClient } from '@/lib/troupe-connect/hosted-mode'
import { useWebAuthGate } from '@/lib/web-auth-gate'
import { isWorkspaceRoutePath } from '@/lib/workspace-route'
import { useShownConnectionStore } from '@/stores/connection-status-store'
import { useGitSheetStore } from '@/stores/git-sheet-store'
import {
  useActiveProject,
  useActiveProjectId,
  useProjectActions,
  useProjects,
  useProjectsLoaded
} from '@/stores/project-store'
import { leaveSshWorkspaceIfOpen } from '@/stores/ssh-store'
import { useTerminals } from '@/stores/terminal-store'
import { useActiveTab, useWorkspaceStore } from '@/stores/workspace-store'

export default function WorkspaceLayout(): React.JSX.Element {
  const location = useLocation()
  const navigate = useNavigate()
  const [isNewProjectModalOpen, setIsNewProjectModalOpen] = useState(false)
  const [hostLinkCode, setHostLinkCode] = useState(() =>
    isHostedWebClient() ? readPendingHostLinkCode() : null
  )

  // Agent chat entry point (moved from the pane tab bar to the Activity Rail).
  // The dialogs are owned here so the rail button can open them globally; the

  const [isCommandPaletteOpen, setIsCommandPaletteOpen] = useState(false)
  const [isShortcutMenuOpen, setIsShortcutMenuOpen] = useState(false)
  const [isCreateSnapshotModalOpen, setIsCreateSnapshotModalOpen] = useState(false)
  const [isCommandHistoryOpen, setIsCommandHistoryOpen] = useState(false)
  // Mobile-only full-width Sheet rendering GitPanel (single-column mobile
  // branch). Open state + snapshotted cwd live in a store so the chat
  // status pill can open it too.
  const { open: gitSheetOpen, cwd: gitSheetCwd, projectId: gitSheetProjectId } = useGitSheetStore()
  const { openGitSheet, closeGitSheet } = useGitSheetStore.getState()

  const isLoaded = useProjectsLoaded()

  const webAuthGate = useWebAuthGate()
  const controlChannel = useShownConnectionStore((state) => state.controlChannel)
  const [offlineScreenLatched, setOfflineScreenLatched] = useState(false)
  const onboarding = useOnboardingGate()

  const projects = useProjects()
  const activeProject = useActiveProject()
  const activeProjectId = useActiveProjectId()
  const { selectProject, addProject } = useProjectActions()

  useWorkspaceBoot({ navigate, activeProjectId })

  const terminals = useTerminals()

  const isMobileWebShell = useMobileWebShell()
  // The one agent-chat "Done" tracker for this renderer (AD-12).
  useShellUnreadTracker()
  // This renderer's canvases answer agent canvas calls (spine AD-21).
  useEffect(() => startCanvasGateway(), [])
  const { switchTo: switchProjectFromPalette } = useProjectSwitch('CommandPalette')

  const ssh = useSSHWorkspace()

  // The Git sheet's open state lives in `useGitSheetStore` (so the chat
  // status pill can open it); the back stack only ever closes it.
  const setGitSheetOpen = useCallback(
    (open: boolean) => {
      if (!open) closeGitSheet()
    },
    [closeGitSheet]
  )

  // Story 6 + mobile overlay back stack: overlay registrations, the mobile
  // shell flag and the app-root popstate handler live in one hook.
  useWorkspaceOverlayBackStack({
    isMobileWebShell,
    gitSheetOpen,
    setGitSheetOpen,
    isCommandPaletteOpen,
    setIsCommandPaletteOpen,
    isCommandHistoryOpen,
    setIsCommandHistoryOpen,
    locationKey: location.key
  })

  const handleSelectProject = useCallback(
    (id: string) => {
      selectProject(id)
      leaveSshWorkspaceIfOpen() // Leave the SSH workspace when switching to a project
    },
    [selectProject]
  )
  const activeTab = useActiveTab()
  const isAgentLauncherOpen = useWorkspaceStore((s) => s.agentLauncherPaneId !== null)

  const editorTabClose = useEditorTabClose()
  const { closeActiveTab, handleCloseTerminalRef } = useCloseActiveTab({
    activeTab,
    isAgentLauncherOpen,
    closeEditorTab: editorTabClose.handleCloseEditorTab
  })

  // File watcher hook
  useFileWatcher()

  // Worktree shortcut handlers
  useWorktreeShortcuts()

  useProjectRootWatch({ activeProject, activeProjectId })

  // Editor state persistence
  useEditorPersistence(activeProjectId)

  useTerminalTabSync({ terminals, activeProjectId })

  const appClose = useAppClose()

  const paletteData = useCommandPaletteData({ activeProjectId })

  const overlayActions = useOverlayActions({
    setIsCommandPaletteOpen,
    setIsShortcutMenuOpen,
    setIsCreateSnapshotModalOpen,
    setIsCommandHistoryOpen
  })
  const { handleOpenThemePicker, handleToggleThemePicker } = overlayActions

  const shortcutLabels = useShortcutLabels()

  const tabOpeners = useTabOpeners({
    activeProject,
    activeProjectId,
    pathname: location.pathname,
    navigate,
    setIsCommandPaletteOpen,
    gitSheetOpen,
    gitSheetProjectId,
    closeGitSheet
  })
  const { handleNewBrowserTab, handleAddTerminal } = tabOpeners
  // Tool strip: a new terminal tab in the active pane.
  const handleNewTerminal = useCallback(
    (shell?: ShellInfo) => handleAddTerminal(undefined, shell),
    [handleAddTerminal]
  )
  // Tab bar `+` menu: a new terminal or browser tab in that bar's pane.
  const newTabActions = useMemo<NewTabActions>(
    () => ({ addTerminal: handleAddTerminal, addBrowserTab: handleNewBrowserTab }),
    [handleAddTerminal, handleNewBrowserTab]
  )

  // Determine if we should show the terminal area (only on workspace dashboard)
  const isWorkspaceRoute = isWorkspaceRoutePath(location.pathname)
  // Back/Forward, a typed URL or a routed page (Snapshots) while a quick
  // chat is open: the quick view follows the route.
  useQuickChatRouteSync(location.pathname)

  useWorkspaceKeyboard({
    activeTab,
    activeProjectId,
    projects,
    selectProject,
    isWorkspaceRoute,
    isAgentLauncherOpen,
    closeActiveTab,
    getActiveKey: shortcutLabels.getActiveKey,
    handleNewBrowserTab,
    handleOpenThemePicker,
    handleOpenAppPreferences: overlayActions.handleOpenAppPreferences,
    setIsCommandPaletteOpen,
    setIsCommandHistoryOpen,
    setIsNewProjectModalOpen
  })

  const terminalClose = useTerminalClose({ activeProjectId, handleCloseTerminalRef })
  const bulkTabClose = useBulkTabClose({
    activeProjectId,
    closingTerminalIds: terminalClose.closingTerminalIds,
    closeTerminalTabByTabId: terminalClose.closeTerminalTabByTabId
  })

  const activeHostId = getActiveHostId()
  const pendingOfflineChat = useSyncExternalStore(
    subscribePendingOfflineCachedChat,
    getPendingOfflineCachedChat,
    getPendingOfflineCachedChat
  )
  const [latchedOfflineFallbackHostId, setLatchedOfflineFallbackHostId] = useState<string | null>(
    null
  )
  const hostUnreachable =
    !isTauriContext() &&
    activeHostId !== LOCAL_HOST_ID &&
    (webAuthGate.status === 'network-error' ||
      controlChannel === 'host-offline' ||
      controlChannel === 'disconnected')

  // Latch OfflineHostScreen while !isLoaded so background/manual reconnect
  // retries keep showing the offline screen with its Reconnecting state
  // instead of flashing back to WorkspaceLoadingScreen.
  useEffect(() => {
    if (isLoaded) {
      setOfflineScreenLatched(false)
      setLatchedOfflineFallbackHostId(null)
    } else {
      if (hostUnreachable) setOfflineScreenLatched(true)
      if (!isTauriContext() && pendingOfflineChat && pendingOfflineChat.hostId !== LOCAL_HOST_ID) {
        setLatchedOfflineFallbackHostId(pendingOfflineChat.hostId)
      }
    }
  }, [isLoaded, hostUnreachable, pendingOfflineChat])

  // Mid-session the same screen latches until the channel is proven
  // 'connected': 'reconnecting' between attempts must not keep remounting it
  // (the cached-chat reader's selection is local state), and an early
  // 'disconnected' must not drop it before the gate screens take over.
  const [loadedOfflineLatched, setLoadedOfflineLatched] = useState(false)
  useEffect(() => {
    if (hostUnreachable) setLoadedOfflineLatched(true)
    else if (controlChannel === 'connected') setLoadedOfflineLatched(false)
  }, [hostUnreachable, controlChannel])

  if (hostLinkCode) {
    return (
      <HostedLinkConfirm
        code={hostLinkCode}
        onDone={() => {
          clearPendingHostLinkCode()
          setHostLinkCode(null)
        }}
      />
    )
  }

  if (isHostedFleetLobbyActive()) {
    if (webAuthGate.status === 'unauthorized') {
      return <WebTokenGateScreen />
    }
    return <HostedFleetLobby />
  }

  // Show loading state while projects are loading.
  if (!isLoaded) {
    if (webAuthGate.status === 'policy-off') {
      return <RemotePolicyOffScreen />
    }
    // The web home's Opening screen shows the code itself while the opened
    // computer has not allowed this device yet.
    if (webAuthGate.status === 'waiting' && isOpeningFromHome()) {
      return <OpeningScreen hostId={activeHostId} />
    }
    if (webAuthGate.status === 'waiting' || webAuthGate.status === 'rejected') {
      return (
        <>
          <DevicePendingScreen />
          <BackToComputersBar />
        </>
      )
    }
    // #854: a token-gated server refusing our (absent/rotated) token shows
    // the token-entry screen INSTEAD of the Loading state — the missing UX
    // that made the web client hang forever on an installed PWA.
    if (webAuthGate.status === 'unauthorized') {
      return (
        <>
          <WebTokenGateScreen />
          <BackToComputersBar />
        </>
      )
    }
    const offlineFallbackHostId = !isTauriContext()
      ? pendingOfflineChat && pendingOfflineChat.hostId !== LOCAL_HOST_ID
        ? pendingOfflineChat.hostId
        : latchedOfflineFallbackHostId
      : null
    if (
      hostUnreachable ||
      (offlineScreenLatched && !isTauriContext() && activeHostId !== LOCAL_HOST_ID) ||
      offlineFallbackHostId
    ) {
      return (
        <>
          <OfflineHostScreen hostId={offlineFallbackHostId ?? activeHostId} />
          <BackToComputersBar />
        </>
      )
    }
    if (isOpeningFromHome()) return <OpeningScreen hostId={activeHostId} />
    return <WorkspaceLoadingScreen isMobileWebShell={isMobileWebShell} />
  }

  const workspaceMain = (
    <NewTabActionsProvider value={newTabActions}>
      <WorkspaceMain
        isMobileWebShell={isMobileWebShell}
        isWorkspaceRoute={isWorkspaceRoute}
        projects={projects}
        ssh={ssh}
        setIsNewProjectModalOpen={setIsNewProjectModalOpen}
        handleCloseTerminal={terminalClose.handleCloseTerminal}
        handleCloseEditorTab={editorTabClose.handleCloseEditorTab}
        handleCloseTabs={bulkTabClose.handleCloseTabs}
        closingTerminalIds={terminalClose.closingTerminalIds}
      />
    </NewTabActionsProvider>
  )

  const appModals = (
    <WorkspaceModals
      isMobileWebShell={isMobileWebShell}
      projects={projects}
      activeProjectId={activeProjectId}
      addProject={addProject}
      selectProject={selectProject}
      switchProjectFromPalette={switchProjectFromPalette}
      isNewProjectModalOpen={isNewProjectModalOpen}
      setIsNewProjectModalOpen={setIsNewProjectModalOpen}
      isCommandPaletteOpen={isCommandPaletteOpen}
      setIsCommandPaletteOpen={setIsCommandPaletteOpen}
      isCreateSnapshotModalOpen={isCreateSnapshotModalOpen}
      setIsCreateSnapshotModalOpen={setIsCreateSnapshotModalOpen}
      isCommandHistoryOpen={isCommandHistoryOpen}
      setIsCommandHistoryOpen={setIsCommandHistoryOpen}
      ssh={ssh}
      overlayActions={overlayActions}
      paletteData={paletteData}
      shortcutLabels={shortcutLabels}
      handleAddTerminal={tabOpeners.handleAddTerminal}
      handleOpenTerminalProfile={tabOpeners.handleOpenTerminalProfile}
      handleLaunchAgent={tabOpeners.handleLaunchAgent}
      handleNewBrowserTab={handleNewBrowserTab}
      handleOpenCanvas={tabOpeners.handleOpenCanvas}
      terminals={terminals}
      terminalClose={terminalClose}
      editorTabClose={editorTabClose}
      appClose={appClose}
      bulkTabClose={bulkTabClose}
    />
  )

  // #907 (F3): the WS transport flagged the web auth gate `unauthorized`
  // MID-SESSION (token revoked/rotated server-side). The token-entry screen
  // must re-surface even though projects are already loaded — the
  // `!isLoaded` branch above only covers boot. Preserves #854: the gate
  // screen stays the only interactive surface until a valid token is
  // submitted. The swap unmounts the workspace, so state remounts cold
  // after re-entry — the accepted trade for a dead token. The canvas mount
  // layer stays: its iframes hold the editors' documents (AD-19), and a
  // fresh iframe under a session the store still calls ready would show an
  // empty document that autosave could write over the file. Sits BEFORE the
  // mobile branch so web/PWA users get the same re-surface.
  if (
    webAuthGate.status === 'unauthorized' ||
    webAuthGate.status === 'waiting' ||
    webAuthGate.status === 'rejected' ||
    webAuthGate.status === 'policy-off'
  ) {
    return (
      <>
        {webAuthGate.status === 'unauthorized' ? (
          <WebTokenGateScreen />
        ) : webAuthGate.status === 'policy-off' ? (
          <RemotePolicyOffScreen />
        ) : (
          <DevicePendingScreen />
        )}
        <BackToComputersBar />
        <CanvasMountLayer key="canvas-mount-layer" />
      </>
    )
  }

  // The same `hostUnreachable` flag that gates the loading branch fires
  // mid-session (#2380 v1a). While onboarding is up there is no workspace to
  // preserve, so the offline screen simply replaces it.
  const offlineOverlay = hostUnreachable || loadedOfflineLatched
  if (offlineOverlay && (onboarding.state === 'pending' || onboarding.state === 'show')) {
    return (
      <>
        <OfflineHostScreen hostId={activeHostId} />
        <BackToComputersBar />
      </>
    )
  }

  // First run replaces the shell on every surface, after the token screen and
  // before the phone branch. It mounts no canvas layer: with no projects
  // there is no canvas to keep alive.
  if (onboarding.state === 'pending') {
    return isOpeningFromHome() ? (
      <OpeningScreen hostId={activeHostId} />
    ) : (
      <WorkspaceLoadingScreen isMobileWebShell={isMobileWebShell} />
    )
  }
  if (onboarding.state === 'show') {
    return <Onboarding onClose={onboarding.close} />
  }

  const showHostedDisconnectBar =
    isHostedWebClient() &&
    (offlineOverlay || controlChannel === 'host-offline' || controlChannel === 'disconnected')

  const shell = isMobileWebShell ? (
    <MobileWorkspaceShell
      activeProject={activeProject}
      activeProjectId={activeProjectId}
      gitSheetOpen={gitSheetOpen}
      gitSheetCwd={gitSheetCwd}
      openGitSheet={openGitSheet}
      closeGitSheet={closeGitSheet}
      handleOpenAgentChat={tabOpeners.handleOpenAgentChat}
      handleAddGitHistoryTab={tabOpeners.handleAddGitHistoryTab}
      handleAddTerminal={tabOpeners.handleAddTerminal}
      handleCloseTerminal={terminalClose.handleCloseTerminal}
      handleCloseEditorTab={editorTabClose.handleCloseEditorTab}
      handleOpenProjectSettings={overlayActions.handleOpenProjectSettings}
      handleOpenCommandHistory={overlayActions.handleOpenCommandHistory}
      handleCreateTerminalInPane={tabOpeners.handleCreateTerminalInPane}
      setIsCommandPaletteOpen={setIsCommandPaletteOpen}
      setIsNewProjectModalOpen={setIsNewProjectModalOpen}
      workspaceMain={workspaceMain}
      appModals={appModals}
    />
  ) : (
    <ShellFrame
      projects={projects}
      activeProject={activeProject}
      activeProjectId={activeProjectId}
      ssh={ssh}
      isShortcutMenuOpen={isShortcutMenuOpen}
      setIsShortcutMenuOpen={setIsShortcutMenuOpen}
      setIsCommandPaletteOpen={setIsCommandPaletteOpen}
      setIsNewProjectModalOpen={setIsNewProjectModalOpen}
      onSelectProject={handleSelectProject}
      handleAddGitTab={tabOpeners.handleAddGitTab}
      handleAddGitHistoryTab={tabOpeners.handleAddGitHistoryTab}
      handleToggleThemePicker={handleToggleThemePicker}
      handleOpenCanvas={tabOpeners.handleOpenCanvas}
      handleNewTerminal={handleNewTerminal}
      handleNewBrowserTab={handleNewBrowserTab}
      workspaceMain={workspaceMain}
      appModals={appModals}
    />
  )

  // Once the transport's unreachable budget is exhausted the offline screen
  // (cached chats + reconnect + host switch) covers the shell — but the shell
  // stays MOUNTED, only hidden: unmounting it mid-session would flush the
  // composer's debounced draft to a dead host and drop it, and remount every
  // pane + canvas document on recovery. `display:none` keeps React state,
  // scroll positions and iframe documents alive while blocking input, focus
  // and the a11y tree — the same property the canvas mount layer relies on.
  // The layer stays a keyed TOP-LEVEL sibling so it matches the gate screens'
  // copy and the iframes' documents survive every swap.
  return (
    <>
      <div className={offlineOverlay ? 'hidden' : 'contents'}>{shell}</div>
      {offlineOverlay ? <OfflineHostScreen hostId={activeHostId} /> : null}
      {showHostedDisconnectBar && <BackToComputersBar />}
      {offlineOverlay ? null : <PrivacyNoticeCard />}
      <CanvasMountLayer key="canvas-mount-layer" />
    </>
  )
}
