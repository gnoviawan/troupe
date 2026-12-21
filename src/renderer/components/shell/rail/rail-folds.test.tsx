import type { SidebarOp } from '@shared/types/sidebar-layout.types'
import { act, renderHook } from '@testing-library/react'
import { beforeEach, describe, expect, it } from 'vitest'
import { applySidebarOp, emptySidebarLayout } from '@/lib/sidebar-layout'
import { useProjectStore } from '@/stores/project-store'
import { useShellLayoutStore } from '@/stores/shell-layout-store'
import { useSidebarLayoutStore } from '@/stores/sidebar-layout-store'
import {
  foldAllProjects,
  setFocusMode,
  setProjectChatsExpanded,
  useProjectChatsExpanded,
  useShowAllChats
} from './rail-folds'

/** A shared layout whose dispatch applies ops at once, as a confirmed write would. */
function sharedLayout(ids: string[]): SidebarOp[] {
  const sent: SidebarOp[] = []
  useSidebarLayoutStore.setState({
    layout: applySidebarOp(emptySidebarLayout(), { op: 'placeProjects', ids }),
    dispatch: (op) => {
      sent.push(op)
      const layout = useSidebarLayoutStore.getState().layout
      if (!layout) return false
      useSidebarLayoutStore.setState({ layout: applySidebarOp(layout, op) })
      return true
    }
  })
  return sent
}

describe('rail folds', () => {
  beforeEach(() => {
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
    useProjectStore.setState({ activeProjectId: 'a' })
    useShellLayoutStore.setState({ chatsHiddenByProject: {}, status: 'unavailable' })
  })

  it('keeps the device fold while there is no shared layout', () => {
    const { result } = renderHook(() => useProjectChatsExpanded('b'))
    expect(result.current).toBe(true)
    act(() => setProjectChatsExpanded('b', false))
    expect(result.current).toBe(false)
    expect(useShellLayoutStore.getState().chatsHiddenByProject).toEqual({ b: true })
  })

  it('shows only the open project in focus mode, and a hand fold wins', () => {
    const sent = sharedLayout(['a', 'b'])
    const open = renderHook(() => useProjectChatsExpanded('a'))
    const other = renderHook(() => useProjectChatsExpanded('b'))
    expect([open.result.current, other.result.current]).toEqual([true, false])
    // Opening the other project moves the expanded list with it.
    act(() => useProjectStore.setState({ activeProjectId: 'b' }))
    expect([open.result.current, other.result.current]).toEqual([false, true])
    act(() => useProjectStore.setState({ activeProjectId: 'a' }))
    act(() => setProjectChatsExpanded('b', true))
    expect(other.result.current).toBe(true)
    act(() => setFocusMode(true))
    expect(other.result.current).toBe(false)
    act(() => foldAllProjects(['a', 'b', 'c'], true))
    expect(open.result.current).toBe(false)
    // A fold of an unplaced project needs no placeProjects write: it holds with no place.
    expect(sent.map((op) => op.op)).toEqual(['foldProjects', 'setFocusMode', 'foldProjects'])
  })

  it('keeps Show more in the shared layout, and on the mount without a section', () => {
    sharedLayout(['a'])
    const shared = renderHook(() => useShowAllChats('project:a'))
    act(() => shared.result.current[1](true))
    expect(shared.result.current[0]).toBe(true)
    expect(useSidebarLayoutStore.getState().layout?.sections['project:a']).toEqual({
      showAll: true
    })
    const peek = renderHook(() => useShowAllChats(undefined))
    act(() => peek.result.current[1](true))
    expect(peek.result.current[0]).toBe(true)
  })

  it('keeps a Show more pressed before the first read when the record never set it', () => {
    const { result } = renderHook(() => useShowAllChats('project:a'))
    act(() => result.current[1](true))
    expect(result.current[0]).toBe(true)
    act(() => {
      sharedLayout(['a'])
    })
    expect(result.current[0]).toBe(true)
    // A record that says otherwise wins.
    act(() => {
      const layout = useSidebarLayoutStore.getState().layout!
      useSidebarLayoutStore.setState({
        layout: applySidebarOp(layout, { op: 'setShowAll', section: 'project:a', showAll: false })
      })
    })
    expect(result.current[0]).toBe(false)
  })
})
