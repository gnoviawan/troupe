import { closeAgentChat } from '@/lib/agent-chat-close'
import {
  isWorkspaceTabKind,
  reportUnknownTabKind,
  type WorkspaceTabKind
} from '@/lib/workspace-tab-kinds'
import { useBrowserSessionStore } from '@/stores/browser-session-store'
import { useWorkspaceStore, type WorkspaceTab } from '@/stores/workspace-store'

type TabOfKind<K extends WorkspaceTabKind> = Extract<WorkspaceTab, { type: K }>

type OpenedConfirm = boolean

export interface GuardedTabClose {
  terminal: (tab: TabOfKind<'terminal'>) => OpenedConfirm
  editor: (tab: TabOfKind<'editor'>) => OpenedConfirm
}

type TabCloser<K extends WorkspaceTabKind> = (
  tab: TabOfKind<K>,
  guarded: GuardedTabClose,
  paneId?: string
) => OpenedConfirm

function removeTab(tab: WorkspaceTab, _guarded?: GuardedTabClose, paneId?: string): OpenedConfirm {
  const workspace = useWorkspaceStore.getState()
  if (paneId && typeof workspace.closeTab === 'function') {
    workspace.closeTab(paneId, tab.id)
  } else {
    workspace.removeTab(tab.id)
  }
  return false
}

const TAB_CLOSE: { [K in WorkspaceTabKind]: TabCloser<K> } = {
  terminal: (tab, guarded) => guarded.terminal(tab),
  editor: (tab, guarded) => guarded.editor(tab),
  browser: (tab, guarded, paneId) => {
    useBrowserSessionStore.getState().removeTab(tab.browserTabId)
    return removeTab(tab, guarded, paneId)
  },
  git: removeTab,
  'git-history': removeTab,
  'github-item': removeTab,
  diff: removeTab,
  'commit-diff': removeTab,
  automations: removeTab,
  'agent-chat': (tab, guarded, paneId) => {
    closeAgentChat(tab.sessionId, () => {
      removeTab(tab, guarded, paneId)
    })
    return false
  },
  // Closing the tab hides the canvas; the mount stays until the project
  // closes (AD-19), so agents keep working in it and reopening is instant.
  canvas: removeTab
}

export function closeWorkspaceTab(
  tab: WorkspaceTab,
  guarded: GuardedTabClose,
  logSource: string,
  paneId?: string
): OpenedConfirm {
  if (!isWorkspaceTabKind(tab.type)) {
    reportUnknownTabKind(tab as never, logSource, 'closed without teardown')
    return removeTab(tab, guarded, paneId)
  }
  const close = TAB_CLOSE[tab.type] as TabCloser<WorkspaceTabKind>
  return close(tab, guarded, paneId)
}
