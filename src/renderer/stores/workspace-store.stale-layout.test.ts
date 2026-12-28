import { beforeEach, describe, expect, it } from 'vitest'
import type { LeafNode, PaneNode, SplitNode } from '@/types/workspace.types'
import type { WorkspaceTab } from './workspace-store'
import { normalizePaneTree, useWorkspaceStore } from './workspace-store'

const editor = (path: string): WorkspaceTab => ({
  type: 'editor',
  id: `edit-${path}`,
  filePath: path
})
const terminal = (id: string): WorkspaceTab => ({
  type: 'terminal',
  id: `term-${id}`,
  terminalId: id
})
const leaf = (id: string, tabs: WorkspaceTab[] = [editor(`/${id}`)]): LeafNode => ({
  type: 'leaf',
  id,
  tabs,
  activeTabId: tabs[0]?.id ?? null
})
const split = (
  id: string,
  direction: SplitNode['direction'],
  children: PaneNode[],
  sizes = children.map(() => 100 / children.length)
): SplitNode => ({ type: 'split', id, direction, children, sizes })

const store = () => useWorkspaceStore.getState()
const show = (root: PaneNode, activePaneId = 'a') =>
  useWorkspaceStore.setState({ root, activePaneId, fullscreenPaneId: null })

// Each case is one of the seven of #2004.
describe('workspace-store layout edge cases', () => {
  beforeEach(() => show(split('s', 'horizontal', [leaf('a'), leaf('b')])))

  it.each([
    'left',
    'right',
    'top',
    'bottom'
  ] as const)("keeps every pane when a pane's only tab drops on its own %s edge", (edge) => {
    const before = store().root
    store().moveTabToNewSplit('edit-/a', 'a', 'a', edge)
    expect(store().root).toBe(before)
    expect(store().activePaneId).toBe('a')
  })

  it('still splits a pane by one of its several tabs', () => {
    show(leaf('a', [editor('/a'), editor('/a2')]))
    store().moveTabToNewSplit('edit-/a2', 'a', 'a', 'right')
    const root = store().root as SplitNode
    expect(root.children.map((c) => (c as LeafNode).tabs.map((t) => t.id))).toEqual([
      ['edit-/a'],
      ['edit-/a2']
    ])
  })

  it.each([
    'center',
    'left'
  ] as const)('leaves the tab where it is when the %s target is gone', (at) => {
    const before = store().root
    store().moveTabToNewSplit('edit-/a', 'a', 'gone', at)
    expect(store().root).toBe(before)
    expect(store().activePaneId).toBe('a')
  })

  it('puts synced editors in a pane that exists when the focused one is gone', () => {
    show(store().root, 'gone')
    store().syncEditorTabs(['/new'])
    const panes = (store().root as SplitNode).children as LeafNode[]
    expect(panes[0].tabs).toEqual([editor('/new')])
    expect(store().activePaneId).toBe('a')
  })

  it.each([
    ['a chain', { A: 'B', B: 'C' }, ['B', 'C']],
    ['a swap', { A: 'B', B: 'A' }, ['B', 'A']],
    ['two onto one', { A: 'C', B: 'C' }, ['C']],
    ['one onto a tab that stays', { A: 'B' }, ['B']],
    ['an id onto itself', { A: 'A' }, ['A', 'B']]
  ])('remaps terminals by %s', (_name, map, expected) => {
    show(leaf('a', [terminal('A'), terminal('B')]))
    store().remapTerminalTabs(map)
    const pane = store().root as LeafNode
    expect(pane.tabs).toEqual(expected.map(terminal))
    expect(pane.activeTabId).toBe(terminal(expected[0]).id)
  })

  it('flattens a split that unwrapping a single-child split exposes', () => {
    const inner = split('inner', 'horizontal', [leaf('b'), leaf('c')], [25, 75])
    const root = split('s', 'horizontal', [leaf('a'), split('v', 'vertical', [inner])], [40, 60])
    const once = normalizePaneTree(root) as SplitNode
    expect(once.children.map((child) => child.id)).toEqual(['a', 'b', 'c'])
    for (const [i, size] of [40, 15, 45].entries()) expect(once.sizes[i]).toBeCloseTo(size)
    expect((normalizePaneTree(once) as SplitNode).children).toEqual(once.children)
  })
})
