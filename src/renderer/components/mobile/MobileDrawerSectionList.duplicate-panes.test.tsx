import { fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useEditorTabClose } from '@/layouts/workspace-layout/use-editor-tab-close'
import { useEditorStore } from '@/stores/editor-store'
import { editorTabId, getAllLeafPanes, useWorkspaceStore } from '@/stores/workspace-store'
import { MobileDrawerSectionList } from './MobileDrawerSectionList'

vi.mock('@/components/file-explorer/MaterialFileIcon', () => ({
  MaterialFileIcon: ({ name }: { name: string }) => (
    <span data-testid="file-icon" data-name={name} />
  )
}))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn().mockResolvedValue(undefined) }))

function DrawerEditorsHarness(): React.JSX.Element {
  const { handleCloseEditorTab } = useEditorTabClose()
  return (
    <MemoryRouter>
      <h2 id="editors-heading">Editors</h2>
      <MobileDrawerSectionList
        section="editors"
        headingId="editors-heading"
        activeTabId="edit-/w/a.ts"
        onNavigate={() => {}}
        onCloseEditorTab={handleCloseEditorTab}
      />
    </MemoryRouter>
  )
}

describe('MobileDrawerSectionList duplicate file across two panes (#2535)', () => {
  beforeEach(() => {
    useWorkspaceStore.getState().resetLayout()
    useEditorStore.setState({ openFiles: new Map() })
  })

  it('closes the second pane row while leaving the first pane tab and open file intact', () => {
    const ws = useWorkspaceStore.getState()
    const firstPaneId = getAllLeafPanes(ws.root)[0].id
    ws.addTabToPane(firstPaneId, {
      type: 'editor',
      id: editorTabId('/w/a.ts'),
      filePath: '/w/a.ts'
    })
    ws.splitPane(firstPaneId, 'horizontal', {
      type: 'editor',
      id: editorTabId('/w/a.ts'),
      filePath: '/w/a.ts'
    })
    const [pane1, pane2] = getAllLeafPanes(useWorkspaceStore.getState().root)
    useWorkspaceStore.getState().addTabToPane(pane2.id, {
      type: 'editor',
      id: editorTabId('/w/b.ts'),
      filePath: '/w/b.ts'
    })

    render(<DrawerEditorsHarness />)

    const closeButtons = screen.getAllByRole('button', { name: 'Close a.ts' })
    expect(closeButtons).toHaveLength(2)

    fireEvent.click(closeButtons[1])

    const [afterPane1, afterPane2] = getAllLeafPanes(useWorkspaceStore.getState().root)
    expect(afterPane1.id).toBe(pane1.id)
    expect(afterPane1.tabs.map((t) => t.id)).toEqual([editorTabId('/w/a.ts')])
    expect(afterPane2.id).toBe(pane2.id)
    expect(afterPane2.tabs.map((t) => t.id)).toEqual([editorTabId('/w/b.ts')])
  })
})
