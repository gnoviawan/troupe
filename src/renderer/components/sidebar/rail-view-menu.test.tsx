import type { SidebarOp } from '@shared/types/sidebar-layout.types'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { applySidebarOp, emptySidebarLayout } from '@/lib/sidebar-layout'
import { resetChatActivity, seedChatActivity } from '@/lib/test-utils/chat-activity'
import { useSidebarLayoutStore } from '@/stores/sidebar-layout-store'
import { RailViewMenu } from './rail-view-menu'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(), logFrontendInfo: vi.fn() }))
const { markChatRead } = vi.hoisted(() => ({ markChatRead: vi.fn() }))
vi.mock('@/lib/chat-read-sync', () => ({ markChatRead }))

/** A shared layout whose dispatch applies ops at once, as a confirmed write would. */
function sharedLayout(): SidebarOp[] {
  const sent: SidebarOp[] = []
  useSidebarLayoutStore.setState({
    layout: emptySidebarLayout(),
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

function renderMenu(): void {
  render(
    <TooltipProvider>
      <RailViewMenu buttonClassName="size-5" />
    </TooltipProvider>
  )
}

const trigger = (): HTMLElement => screen.getByTestId('header-view-menu')

async function openMenu(): Promise<void> {
  fireEvent.keyDown(trigger(), { key: 'Enter' })
  await screen.findByRole('menu')
}

async function openSub(testId: string): Promise<void> {
  fireEvent.keyDown(screen.getByTestId(testId), { key: 'ArrowRight' })
  await screen.findAllByRole('menuitemradio')
}

describe('RailViewMenu', () => {
  beforeEach(() => {
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
    resetChatActivity()
    markChatRead.mockReset()
  })

  it('shows nothing until the shared layout is read', () => {
    renderMenu()
    expect(screen.queryByTestId('header-view-menu')).not.toBeInTheDocument()
  })

  it('lists the sorts, Show only, the folds and Reset, with the current values', async () => {
    sharedLayout()
    renderMenu()
    expect(trigger()).toHaveAccessibleName('View options')
    await openMenu()
    expect(screen.getByTestId('rail-view-project-sort')).toHaveTextContent('Sort projectsManual')
    expect(screen.getByTestId('rail-view-chat-sort')).toHaveTextContent('Sort chatsRecent activity')
    expect(screen.getByTestId('rail-view-show')).toHaveTextContent('Show onlyAll')
    for (const name of ['Collapse all', 'Expand all', 'Mark all as read', 'Reset to defaults']) {
      expect(screen.getByRole('menuitem', { name })).toBeInTheDocument()
    }
    expect(screen.getByRole('menuitemcheckbox', { name: 'Focus mode' })).toBeChecked()
    // At the defaults Reset has nothing to do; with no unread chat neither has Mark all as read.
    expect(screen.getByTestId('rail-view-reset')).toHaveAttribute('data-disabled')
    expect(screen.getByTestId('header-mark-all-read')).toHaveAttribute('data-disabled')
  })

  it('sizes the menu to its widest row (at least w-52), so a row never wraps', async () => {
    sharedLayout()
    renderMenu()
    await openMenu()
    // A fixed `w-52` wrapped "Sort chats · Recent activity" onto two lines; Rune sizes its
    // menu the same way (`min_width(208.0)` in `rail_view_options.rs`).
    const menu = screen.getByTestId('rail-view-menu')
    expect(menu).toHaveClass('min-w-52')
    expect(menu).not.toHaveClass('w-52')
  })

  it('picks a sort in its submenu (the picked row is checked) and saves it in the layout', async () => {
    const sent = sharedLayout()
    renderMenu()
    await openMenu()
    await openSub('rail-view-project-sort')
    expect(screen.getByTestId('rail-view-project-sort-manual')).toHaveAttribute(
      'aria-checked',
      'true'
    )
    fireEvent.click(screen.getByTestId('rail-view-project-sort-name'))
    expect(sent).toEqual([{ op: 'setView', projectSort: 'name' }])
    expect(useSidebarLayoutStore.getState().layout?.view).toEqual({ projectSort: 'name' })
  })

  it('wears the dot and says filtered off the defaults, and Reset puts them back', async () => {
    const sent = sharedLayout()
    act(() => {
      useSidebarLayoutStore.getState().dispatch({ op: 'setView', chatSort: 'name' })
    })
    renderMenu()
    expect(trigger()).toHaveAccessibleName('View options (sorted)')
    expect(screen.getByTestId('header-view-dot')).toHaveClass('opacity-100')
    act(() => {
      useSidebarLayoutStore.getState().dispatch({ op: 'setView', show: 'running' })
    })
    expect(trigger()).toHaveAccessibleName('View options (filtered)')
    await openMenu()
    await openSub('rail-view-project-sort')
    expect(screen.queryByTestId('rail-view-project-sort-hint')).not.toBeInTheDocument()
    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' })
    await openMenu()
    fireEvent.click(screen.getByTestId('rail-view-reset'))
    expect(sent.at(-1)).toEqual({
      op: 'setView',
      projectSort: 'manual',
      chatSort: 'activity',
      show: 'all'
    })
    expect(useSidebarLayoutStore.getState().layout?.view).toBeUndefined()
    expect(trigger()).toHaveAccessibleName('View options')
    expect(screen.getByTestId('header-view-dot')).toHaveClass('opacity-0')
  })

  it('says to switch to Manual to reorder under another project sort', async () => {
    sharedLayout()
    act(() => {
      useSidebarLayoutStore.getState().dispatch({ op: 'setView', projectSort: 'activity' })
    })
    renderMenu()
    await openMenu()
    await openSub('rail-view-project-sort')
    expect(screen.getByTestId('rail-view-project-sort-hint')).toHaveTextContent(
      'Switch to Manual to reorder'
    )
  })

  it('marks every unread chat read', async () => {
    sharedLayout()
    const turnEnd = { seq: 4, logEpoch: 'e' }
    seedChatActivity({ a: { unread: true, turnEnd }, b: { busy: true } })
    renderMenu()
    await openMenu()
    fireEvent.click(screen.getByTestId('header-mark-all-read'))
    expect(markChatRead).toHaveBeenCalledTimes(1)
    expect(markChatRead).toHaveBeenCalledWith('a', turnEnd)
  })
})
