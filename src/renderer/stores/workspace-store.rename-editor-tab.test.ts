import { beforeEach, describe, expect, it } from 'vitest'
import type { LeafNode, SplitNode } from '@/types/workspace.types'
import { useWorkspaceStore } from './workspace-store'
import { getAllLeafPanes } from './workspace-store/tree'

function editorTab(filePath: string): { type: 'editor'; id: string; filePath: string } {
  return { type: 'editor', id: `edit-${filePath}`, filePath }
}

function leaf(id: string, paths: string[], active: string | null): LeafNode {
  return {
    type: 'leaf',
    id,
    tabs: paths.map(editorTab),
    activeTabId: active ? `edit-${active}` : null
  }
}

function leaves(): LeafNode[] {
  return getAllLeafPanes(useWorkspaceStore.getState().root)
}

describe('workspace-store renameEditorTab', () => {
  beforeEach(() => {
    const split: SplitNode = {
      type: 'split',
      id: 'split-1',
      direction: 'horizontal',
      sizes: [50, 50],
      children: [
        leaf('pane-a', ['/p/a.ts', '/p/b.ts'], '/p/a.ts'),
        leaf('pane-b', ['/p/c.ts'], '/p/c.ts')
      ]
    }
    useWorkspaceStore.setState({ root: split, activePaneId: 'pane-a', fullscreenPaneId: null })
  })

  it('re-keys the tab in place, keeping its pane, position and active state', () => {
    useWorkspaceStore.getState().renameEditorTab('/p/a.ts', '/p/renamed.ts')

    const [paneA, paneB] = leaves()
    expect(paneA.tabs).toEqual([editorTab('/p/renamed.ts'), editorTab('/p/b.ts')])
    expect(paneA.activeTabId).toBe('edit-/p/renamed.ts')
    expect(paneB.tabs).toEqual([editorTab('/p/c.ts')])
  })

  it('leaves the active tab alone when a background tab is renamed', () => {
    useWorkspaceStore.getState().renameEditorTab('/p/b.ts', '/p/z.ts')

    const [paneA] = leaves()
    expect(paneA.tabs).toEqual([editorTab('/p/a.ts'), editorTab('/p/z.ts')])
    expect(paneA.activeTabId).toBe('edit-/p/a.ts')
  })

  it('replaces a tab already open at the destination, in any pane', () => {
    useWorkspaceStore.getState().renameEditorTab('/p/a.ts', '/p/c.ts')

    const [paneA, paneB] = leaves()
    expect(paneA.tabs).toEqual([editorTab('/p/c.ts'), editorTab('/p/b.ts')])
    expect(paneB?.tabs ?? []).toEqual([])
  })

  it('renames the tab in every pane holding the file, keeping each pane active tab', () => {
    useWorkspaceStore.setState({
      root: {
        type: 'split',
        id: 'split-1',
        direction: 'horizontal',
        sizes: [50, 50],
        children: [
          leaf('pane-a', ['/p/a.ts', '/p/b.ts'], '/p/b.ts'),
          leaf('pane-b', ['/p/a.ts', '/p/c.ts'], '/p/a.ts')
        ]
      }
    })

    useWorkspaceStore.getState().renameEditorTab('/p/a.ts', '/p/renamed.ts')

    const [paneA, paneB] = leaves()
    expect(paneA.tabs).toEqual([editorTab('/p/renamed.ts'), editorTab('/p/b.ts')])
    expect(paneA.activeTabId).toBe('edit-/p/b.ts')
    expect(paneB.tabs).toEqual([editorTab('/p/renamed.ts'), editorTab('/p/c.ts')])
    expect(paneB.activeTabId).toBe('edit-/p/renamed.ts')
  })

  it('replaces a destination tab and renames every pane holding the source', () => {
    useWorkspaceStore.setState({
      root: {
        type: 'split',
        id: 'split-1',
        direction: 'horizontal',
        sizes: [50, 50],
        children: [
          leaf('pane-a', ['/p/a.ts'], '/p/a.ts'),
          leaf('pane-b', ['/p/a.ts', '/p/c.ts'], '/p/c.ts')
        ]
      }
    })

    useWorkspaceStore.getState().renameEditorTab('/p/a.ts', '/p/c.ts')

    const [paneA, paneB] = leaves()
    expect(paneA.tabs).toEqual([editorTab('/p/c.ts')])
    expect(paneA.activeTabId).toBe('edit-/p/c.ts')
    // The destination tab was removed, so pane-b keeps only the renamed tab.
    expect(paneB?.tabs ?? []).toEqual([editorTab('/p/c.ts')])
    expect(paneB?.activeTabId ?? null).toBe('edit-/p/c.ts')
  })

  it('drops the destination in every pane holding it, keeping focus', () => {
    useWorkspaceStore.setState({
      root: {
        type: 'split',
        id: 'split-1',
        direction: 'horizontal',
        sizes: [50, 50],
        children: [
          leaf('pane-a', ['/p/a.ts', '/p/c.ts'], '/p/a.ts'),
          leaf('pane-b', ['/p/a.ts', '/p/c.ts'], '/p/c.ts')
        ]
      },
      activePaneId: 'pane-b',
      fullscreenPaneId: null
    })

    useWorkspaceStore.getState().renameEditorTab('/p/a.ts', '/p/c.ts')

    const [paneA, paneB] = leaves()
    // Both panes held a.ts and c.ts: each must end with one c.ts, not two.
    expect(paneA.tabs).toEqual([editorTab('/p/c.ts')])
    expect(paneA.activeTabId).toBe('edit-/p/c.ts')
    expect(paneB.tabs).toEqual([editorTab('/p/c.ts')])
    expect(paneB.activeTabId).toBe('edit-/p/c.ts')
    expect(useWorkspaceStore.getState().activePaneId).toBe('pane-b')
  })

  it('ignores a path with no open tab', () => {
    const before = useWorkspaceStore.getState().root

    useWorkspaceStore.getState().renameEditorTab('/p/missing.ts', '/p/other.ts')

    expect(useWorkspaceStore.getState().root).toBe(before)
  })
})
