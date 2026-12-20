import type { SidebarOp } from '@shared/types/sidebar-layout.types'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { RailDensityProvider } from '@/components/shell/rail/rail-density'
import { useRailFilterStore } from '@/components/shell/rail/rail-filter'
import { useLocalSectionFolds } from '@/components/shell/rail/rail-folds'
import { TooltipProvider } from '@/components/ui/tooltip'
import { applySidebarOp, emptySidebarLayout } from '@/lib/sidebar-layout'
import { useSidebarLayoutStore } from '@/stores/sidebar-layout-store'
import type { ProjectRowStatus } from './indicators'
import {
  projectsSectionMarks,
  RailSectionHeader,
  useProjectsSectionFold
} from './rail-section-header'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(), logFrontendInfo: vi.fn() }))

const quiet: ProjectRowStatus = { live: null, attentionCount: 0, crashed: false }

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

function Section({
  status = () => quiet,
  onOpenNeedsYou = () => {}
}: {
  status?: (id: string) => ProjectRowStatus
  onOpenNeedsYou?: (id: string) => void
}): React.JSX.Element {
  const ids = ['a', 'b']
  const fold = useProjectsSectionFold('projects', ids, ids.length, status, onOpenNeedsYou)
  return (
    <>
      <RailSectionHeader label="Projects" fold={fold}>
        <button type="button">Add</button>
      </RailSectionHeader>
      <div id={fold.controls}>{fold.open && <ul aria-label="Project rows" />}</div>
    </>
  )
}

function renderSection(
  props: Parameters<typeof Section>[0] = {},
  density: 'expanded' | 'collapsed' = 'expanded'
): void {
  render(
    <TooltipProvider>
      <RailDensityProvider density={density}>
        <Section {...props} />
      </RailDensityProvider>
    </TooltipProvider>
  )
}

const toggle = (): HTMLElement => screen.getByRole('button', { name: 'Projects' })

describe('RailSectionHeader fold', () => {
  beforeEach(() => {
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
    useLocalSectionFolds.setState({ folded: {} })
    useRailFilterStore.setState({ open: false, query: '' })
  })

  it('folds and unfolds the list from the label, saved in the shared layout', () => {
    const sent = sharedLayout()
    renderSection()
    expect(toggle()).toHaveAttribute('aria-expanded', 'true')
    expect(toggle()).toHaveAttribute('aria-controls', 'rail-section-projects-list')
    expect(screen.getByRole('list', { name: 'Project rows' })).toBeInTheDocument()
    // The chevron is drawn turned down while open; it shows on hover or focus.
    expect(toggle().querySelector('[data-rail-section-chevron]')).toHaveClass(
      'rotate-90',
      'opacity-0'
    )

    fireEvent.click(toggle())
    expect(toggle()).toHaveAttribute('aria-expanded', 'false')
    expect(screen.queryByRole('list', { name: 'Project rows' })).not.toBeInTheDocument()
    expect(sent).toEqual([
      { op: 'setCollapsed', target: 'section', id: 'projects', collapsed: true }
    ])
    expect(useSidebarLayoutStore.getState().layout?.sections.projects).toEqual({ collapsed: true })
    // Folded: the chevron stays, pointing right, and the hidden row count shows.
    expect(toggle().querySelector('[data-rail-section-chevron]')).toHaveClass('opacity-100')
    expect(toggle().querySelector('[data-rail-section-chevron]')).not.toHaveClass('rotate-90')
    expect(screen.getByTestId('rail-section-count-projects')).toHaveTextContent('2')

    fireEvent.click(toggle())
    expect(toggle()).toHaveAttribute('aria-expanded', 'true')
    expect(screen.queryByTestId('rail-section-count-projects')).not.toBeInTheDocument()
  })

  it('reads a fold another device saved', () => {
    sharedLayout()
    act(() => {
      useSidebarLayoutStore.getState().dispatch({
        op: 'setCollapsed',
        target: 'section',
        id: 'projects',
        collapsed: true
      })
    })
    renderSection()
    expect(toggle()).toHaveAttribute('aria-expanded', 'false')
  })

  it('keeps the fold on this device while there is no shared layout', () => {
    renderSection()
    fireEvent.click(toggle())
    expect(toggle()).toHaveAttribute('aria-expanded', 'false')
    expect(useLocalSectionFolds.getState().folded).toEqual({ projects: true })
  })

  it('does not take the trailing buttons into the toggle', () => {
    const sent = sharedLayout()
    renderSection()
    fireEvent.click(screen.getByRole('button', { name: 'Add' }))
    expect(sent).toEqual([])
    expect(toggle()).toHaveAttribute('aria-expanded', 'true')
  })

  it('folds with Left and unfolds with Right, as a row does', () => {
    renderSection()
    fireEvent.keyDown(toggle(), { key: 'ArrowLeft' })
    expect(toggle()).toHaveAttribute('aria-expanded', 'false')
    fireEvent.keyDown(toggle(), { key: 'ArrowLeft' })
    expect(toggle()).toHaveAttribute('aria-expanded', 'false')
    fireEvent.keyDown(toggle(), { key: 'ArrowRight' })
    expect(toggle()).toHaveAttribute('aria-expanded', 'true')
  })

  it('keeps an agent waiting on the user in the folded header', () => {
    const opened: string[] = []
    const status = (id: string): ProjectRowStatus =>
      id === 'b' ? { live: 'activity', attentionCount: 2, crashed: false } : quiet
    renderSection({ status, onOpenNeedsYou: (id) => opened.push(id) })
    // Open: the rows show their own marks, the header none.
    expect(screen.queryByRole('button', { name: '2 need you' })).not.toBeInTheDocument()

    fireEvent.click(toggle())
    expect(screen.getByRole('status', { name: 'Section activity' })).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '2 need you' }))
    expect(opened).toEqual(['b'])
    // The pill opens the chat; it does not unfold the section.
    expect(toggle()).toHaveAttribute('aria-expanded', 'false')
  })

  it('shows every section while the filter is open, and saves no fold', () => {
    const sent = sharedLayout()
    act(() => {
      useSidebarLayoutStore.getState().dispatch({
        op: 'setCollapsed',
        target: 'section',
        id: 'projects',
        collapsed: true
      })
    })
    sent.length = 0
    useRailFilterStore.setState({ open: true, query: 'x' })
    renderSection()
    expect(toggle()).toHaveAttribute('aria-expanded', 'true')
    expect(screen.getByRole('list', { name: 'Project rows' })).toBeInTheDocument()
    fireEvent.click(toggle())
    expect(sent).toEqual([])
    expect(toggle()).toHaveAttribute('aria-expanded', 'true')
    // The saved fold is back once the filter closes.
    act(() => useRailFilterStore.setState({ open: false, query: '' }))
    expect(toggle()).toHaveAttribute('aria-expanded', 'false')
  })

  // QA 2026-12-20: folded with count, spinner and pill, "Projects" truncated to
  // "Proj…" while the three header buttons sat spread across the row. jsdom
  // does no layout, so this pins the rules: the buttons sit together, the
  // label never shrinks, and the marks drop out whole (wrapping, clipped
  // boxes), the count and spinner before the pill.
  it('gives the folded label the room: the marks give way, the buttons sit together', () => {
    const status = (id: string): ProjectRowStatus =>
      id === 'b' ? { live: 'activity', attentionCount: 1, crashed: false } : quiet
    renderSection({ status })
    fireEvent.click(toggle())
    const header = screen.getByTestId('rail-section-projects')
    const actions = header.querySelector('[data-rail-section-actions]')
    expect(actions).toHaveClass('flex', 'shrink-0', 'gap-0.5')
    expect(actions).toContainElement(screen.getByRole('button', { name: 'Add' }))

    const soft = header.querySelector('[data-rail-section-soft-marks]')
    expect(soft).toHaveClass('h-5', 'min-w-0', 'shrink-[999]', 'flex-wrap', 'overflow-hidden')
    // A 0px spacer leads, so the count wraps off the line too instead of showing cut.
    expect(soft?.firstElementChild).toHaveClass('w-0', 'h-5')
    expect(soft).toContainElement(screen.getByTestId('rail-section-count-projects'))
    expect(soft).toContainElement(screen.getByRole('status', { name: 'Section activity' }))

    expect(toggle().closest('h3')).toHaveClass('shrink-0')
    const pill = screen.getByRole('button', { name: '1 needs you' })
    expect(soft).not.toContainElement(pill)
    const pillBox = pill.closest('[data-rail-section-marks]')
    expect(pillBox).toHaveClass('min-w-0', 'flex-wrap', 'overflow-hidden')
    expect(pillBox).not.toHaveClass('shrink-0')
    expect(pillBox?.firstElementChild).toHaveClass('w-0', 'h-5')
  })

  it('shows every section on the collapsed Rail, whose header is a divider', () => {
    useLocalSectionFolds.setState({ folded: { projects: true } })
    renderSection({}, 'collapsed')
    expect(screen.queryByRole('button', { name: 'Projects' })).not.toBeInTheDocument()
    expect(screen.getByRole('list', { name: 'Project rows' })).toBeInTheDocument()
  })
})

describe('projectsSectionMarks', () => {
  it('sums the requests and names the first project with one', () => {
    const status = (id: string): ProjectRowStatus =>
      ({
        a: quiet,
        b: { live: 'idle-agent', attentionCount: 1, crashed: false },
        c: { live: 'activity', attentionCount: 3, crashed: true }
      })[id] ?? quiet
    expect(projectsSectionMarks(['a', 'b', 'c'], status)).toEqual({
      activity: true,
      attention: 4,
      first: 'b'
    })
    expect(projectsSectionMarks(['a'], status)).toEqual({
      activity: false,
      attention: 0,
      first: null
    })
  })
})
