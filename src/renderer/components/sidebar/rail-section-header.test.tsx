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
  // "Proj…" while the three header buttons sat spread across the row; later,
  // at the 180px minimum the pill dropped out, hiding an agent waiting on the
  // user. jsdom does no layout, so this pins the rules: the buttons sit
  // together, the pill never shrinks, and the count, then the spinner, drop
  // out whole (wrapping, clipped boxes) before the label truncates.
  it('keeps the pill on a narrow folded header: the count, then the spinner, then the label give way', () => {
    const status = (id: string): ProjectRowStatus =>
      id === 'b' ? { live: 'activity', attentionCount: 1, crashed: false } : quiet
    renderSection({ status })
    fireEvent.click(toggle())
    const header = screen.getByTestId('rail-section-projects')
    const actions = header.querySelector('[data-rail-section-actions]')
    expect(actions).toHaveClass('flex', 'shrink-0', 'gap-0.5')
    expect(actions).toContainElement(screen.getByRole('button', { name: 'Add' }))

    const countBox = header.querySelector('[data-rail-section-count-box]')
    const activityBox = header.querySelector('[data-rail-section-activity-box]')
    for (const box of [countBox, activityBox]) {
      expect(box).toHaveClass('h-5', 'min-w-0', 'flex-wrap', 'overflow-hidden')
      // A 0px spacer leads, so the mark wraps off the line too instead of showing cut.
      expect(box?.firstElementChild).toHaveClass('w-0', 'h-5')
    }
    expect(countBox).toContainElement(screen.getByTestId('rail-section-count-projects'))
    expect(activityBox).toContainElement(screen.getByRole('status', { name: 'Section activity' }))
    // The count's box empties first, then the spinner's, then the label's.
    expect(countBox).toHaveClass('shrink-[10000000000]')
    expect(activityBox).toHaveClass('shrink-[1000000]')
    const title = toggle().closest('h3')
    expect(title).toHaveClass('min-w-0')
    expect(title).not.toHaveClass('shrink-0')
    expect(toggle().querySelector('.truncate')).toHaveTextContent('Projects')

    const pill = screen.getByRole('button', { name: '1 needs you' })
    const pillBox = pill.closest('[data-rail-section-marks]')
    expect(pillBox).toHaveClass('shrink-0')
    expect(pillBox).not.toHaveClass('overflow-hidden', 'flex-wrap')
  })

  // jsdom does no layout: this lays the folded header out by hand from the
  // classes above (CSS flexbox's shrink loop, overflow split by shrink ×
  // width; a mark whose box is narrower than it wraps away) at Rail widths.
  it('keeps the pill at the 180px minimum Rail width', () => {
    const status = (id: string): ProjectRowStatus =>
      id === 'b' ? { live: 'activity', attentionCount: 3, crashed: false } : quiet
    renderSection({ status })
    fireEvent.click(toggle())
    const header = screen.getByTestId('rail-section-projects')
    const shrink = (el: Element | null): number => {
      if (!el || el.classList.contains('shrink-0')) return 0
      const match = el.className.match(/shrink-\[(\d+)\]/)
      return match ? Number(match[1]) : 1
    }
    // Widths with each mark's 6px lead: "Projects" and its chevron, "2", the
    // spinner, the "3" pill.
    const parts = [
      { name: 'label', el: toggle().closest('h3'), width: 66 },
      { name: 'count', el: header.querySelector('[data-rail-section-count-box]'), width: 13 },
      { name: 'activity', el: header.querySelector('[data-rail-section-activity-box]'), width: 18 },
      {
        name: 'pill',
        el: screen.getByRole('button', { name: '3 need you' }).closest('[data-rail-section-marks]'),
        width: 32
      }
    ]
    const layOut = (railWidth: number): Record<string, 'whole' | 'cut' | 'gone'> => {
      // The Rail less the 12+12 padding, the Rail's three 20px header
      // buttons 2px apart (Filter, View, Add), and the 8px gap.
      const room = railWidth - 24 - (3 * 20 + 2 * 2) - 8
      const items = parts.map((p) => ({ ...p, factor: shrink(p.el), size: p.width, frozen: false }))
      for (;;) {
        const over = items.reduce((sum, i) => sum + i.size, 0) - room
        const live = items.filter((i) => !i.frozen && i.factor > 0)
        if (over <= 1e-9 || live.length === 0) break
        const weight = live.reduce((sum, i) => sum + i.factor * i.width, 0)
        for (const i of live) {
          i.size -= (over * i.factor * i.width) / weight
          if (i.size <= 0) {
            i.size = 0
            i.frozen = true
          }
        }
      }
      // Under 1/64px (a browser layout unit) is no cut.
      const look = (i: (typeof items)[number]): 'whole' | 'cut' | 'gone' =>
        i.size >= i.width - 1 / 64 ? 'whole' : i.name === 'label' && i.size > 0 ? 'cut' : 'gone'
      return Object.fromEntries(items.map((i) => [i.name, look(i)]))
    }
    // The default Rail: everything fits.
    expect(layOut(248)).toEqual({
      label: 'whole',
      count: 'whole',
      activity: 'whole',
      pill: 'whole'
    })
    // A little short: the count goes first, the label stays whole.
    expect(layOut(214)).toEqual({ label: 'whole', count: 'gone', activity: 'whole', pill: 'whole' })
    // Shorter: the spinner goes next, the label still whole.
    expect(layOut(195)).toEqual({ label: 'whole', count: 'gone', activity: 'gone', pill: 'whole' })
    // The 180px minimum: the label cut, the pill still whole.
    expect(layOut(180)).toEqual({ label: 'cut', count: 'gone', activity: 'gone', pill: 'whole' })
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
