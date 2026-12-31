/**
 * Workspace store — composition root. Composes the pane/tabs/sync action slices
 * from ./slices over the initial single-leaf layout and re-exports the full
 * public surface of the former single-file store.
 */

import { create } from 'zustand'
import { createPaneSlice } from './slices/pane'
import { createProjectsSlice } from './slices/projects'
import { createSyncSlice } from './slices/sync'
import { createTabsSlice } from './slices/tabs'
import { createLeaf, editorTabId, findPaneById, makeBrowserTabId, terminalTabId } from './tree'
import type { WorkspaceState } from './types'

type SliceChange =
  | Partial<WorkspaceState>
  | ((state: WorkspaceState) => WorkspaceState | Partial<WorkspaceState>)

export const useWorkspaceStore = create<WorkspaceState>((set, get, api) => {
  const initialLeaf = createLeaf()
  // The launcher goes with the pane it covers, however that pane went.
  const setTree = (change: SliceChange): void =>
    set((state) => {
      const next = typeof change === 'function' ? change(state) : change
      const { root, agentLauncherPaneId: launcher } = { ...state, ...next }
      if (launcher === null || findPaneById(root, launcher)?.type === 'leaf') return next
      return { ...next, agentLauncherPaneId: null }
    })
  const a = [setTree, get, api] as const

  return {
    root: initialLeaf,
    activePaneId: initialLeaf.id,
    fullscreenPaneId: null,
    agentLauncherPaneId: null,
    agentBrowserPaneId: null,

    ...createProjectsSlice(...a),
    ...createPaneSlice(...a),
    ...createTabsSlice(...a),
    ...createSyncSlice(...a)
  }
})

export * from './selectors'
export {
  agentChatTabId,
  automationsTabId,
  buildProjectWorkspace,
  canvasTabId,
  commitDiffTabId,
  createProjectWorkspace,
  diffTabId,
  findPaneById,
  findPaneContainingTab,
  findParentSplit,
  flattenSameDirection,
  getAllLeafPanes,
  gitHistoryTabId,
  githubItemTabId,
  gitTabId,
  normalizePaneTree
} from './tree'
export type {
  AddTabOptions,
  GithubItemTabTarget,
  ProjectWorkspace,
  SplitPaneOptions,
  WorkspaceState,
  WorkspaceTab
} from './types'
export { editorTabId, makeBrowserTabId as browserTabId, terminalTabId }
