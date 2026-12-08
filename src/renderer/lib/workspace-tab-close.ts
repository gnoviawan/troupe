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

function removeTab(tab: WorkspaceTab, paneId?: string): OpenedConfirm {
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
  browser: (tab, _guarded, paneId) => {
    useBrowserSessionStore.getState().removeTab(tab.browserTabId)
    return removeTab(tab, paneId)
  },
  git: (tab, _guarded, paneId) => removeTab(tab, paneId),
  'git-history': (tab, _guarded, paneId) => removeTab(tab, paneId),
  'github-item': (tab, _guarded, paneId) => removeTab(tab, paneId),
  diff: (tab, _guarded, paneId) => removeTab(tab, paneId),
  'commit-diff': (tab, _guarded, paneId) => removeTab(tab, paneId),
  automations: (tab, _guarded, paneId) => removeTab(tab, paneId),
  'agent-chat': (tab, _guarded, paneId) => {
    closeAgentChat(tab.sessionId, () => {
      removeTab(tab, paneId)
    })
    return false
  },
  // Closing the tab hides the canvas; the mount stays until the project
  // closes (AD-19), so agents keep working in it and reopening is instant.
  canvas: (tab, _guarded, paneId) => removeTab(tab, paneId)
}

export function closeWorkspaceTab(
  tab: WorkspaceTab,
  guarded: GuardedTabClose,
  logSource: string,
  paneId?: string
): OpenedConfirm {
  if (!isWorkspaceTabKind(tab.type)) {
    reportUnknownTabKind(tab as never, logSource, 'closed without teardown')
    return removeTab(tab, paneId)
  }
  const close = TAB_CLOSE[tab.type] as TabCloser<WorkspaceTabKind>
  return close(tab, guarded, paneId)
}
