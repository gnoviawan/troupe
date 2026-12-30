import { useCallback, useState } from 'react'
import { toast } from 'sonner'
import { fileNeedsAttention } from '@/lib/editor-file-attention'
import { useEditorStore } from '@/stores/editor-store'
import { editorTabId, getAllLeafPanes, useWorkspaceStore } from '@/stores/workspace-store'
import { blockSaveOnDraftConflict } from './draft-conflict-save-guard'

interface DirtyCloseTarget {
  filePath: string
  paneId?: string
}

function closeEditorTabInWorkspace(filePath: string, paneId?: string): void {
  const tabId = editorTabId(filePath)
  const workspace = useWorkspaceStore.getState()
  if (paneId && typeof workspace.closeTab === 'function') {
    workspace.closeTab(paneId, tabId)
    const root = useWorkspaceStore.getState().root
    const stillOpen =
      root && typeof getAllLeafPanes === 'function'
        ? getAllLeafPanes(root).some((leaf) => (leaf.tabs ?? []).some((tab) => tab.id === tabId))
        : false
    if (!stillOpen) {
      useEditorStore.getState().closeFileIfIdle(filePath)
    }
    return
  }
  useEditorStore.getState().closeFileIfIdle(filePath)
  workspace.removeTab(tabId)
}

/** Single editor-tab close flow with the dirty-file confirm. */
export function useEditorTabClose() {
  const [dirtyCloseTarget, setDirtyCloseTarget] = useState<DirtyCloseTarget | null>(null)
  const dirtyCloseFilePath = dirtyCloseTarget?.filePath ?? null

  // Dirty file close handlers. Returns true only when it opened the dirty-file
  // confirm (see `handleCloseTerminal`).
  const handleCloseEditorTab = useCallback((filePath: string, paneId?: string): boolean => {
    const fileState = useEditorStore.getState().openFiles.get(filePath)
    if (fileState?.operationStatus === 'saving' || fileState?.operationStatus === 'reloading') {
      return false
    }
    if (fileNeedsAttention(fileState)) {
      setDirtyCloseTarget({ filePath, paneId })
      return true
    }
    closeEditorTabInWorkspace(filePath, paneId)
    return false
  }, [])

  const handleSaveThenClose = useCallback(async () => {
    if (dirtyCloseTarget) {
      const { filePath, paneId } = dirtyCloseTarget
      // A draft conflict cannot be saved from here: reveal it, keep the tab.
      if (blockSaveOnDraftConflict([filePath])) {
        setDirtyCloseTarget(null)
        return
      }
      const saved = await useEditorStore.getState().saveFile(filePath)
      if (!saved) {
        toast.error('Failed to save file. Changes were not discarded.')
        setDirtyCloseTarget(null)
        return
      }
      closeEditorTabInWorkspace(filePath, paneId)
      setDirtyCloseTarget(null)
    }
  }, [dirtyCloseTarget])

  const handleDiscardAndClose = useCallback(() => {
    if (dirtyCloseTarget) {
      closeEditorTabInWorkspace(dirtyCloseTarget.filePath, dirtyCloseTarget.paneId)
      setDirtyCloseTarget(null)
    }
  }, [dirtyCloseTarget])

  const handleCancelDirtyClose = useCallback(() => {
    setDirtyCloseTarget(null)
  }, [])

  return {
    dirtyCloseFilePath,
    handleCloseEditorTab,
    handleSaveThenClose,
    handleDiscardAndClose,
    handleCancelDirtyClose
  }
}
