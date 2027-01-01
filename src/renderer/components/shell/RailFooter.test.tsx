import { act, fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { useProjectStore } from '@/stores/project-store'
import { useShellLayoutStore } from '@/stores/shell-layout-store'
import { useSidebarLayoutStore } from '@/stores/sidebar-layout-store'
import { SSHSectionChevron } from '../ssh/SSHSectionChevron'
import { RailFooter } from './RailFooter'
import { type RailDensity, RailDensityProvider } from './rail/rail-density'
import { useRailFilterStore } from './rail/rail-filter'
import { setRailSectionFolded, useLocalSectionFolds } from './rail/rail-folds'

const tauri = vi.hoisted(() => ({ on: false }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(), logFrontendInfo: vi.fn() }))
vi.mock('@/hooks/use-app-settings', () => ({
  useUpdatePanelVisibility: () => async (_panel: string, visible: boolean) =>
    useShellLayoutStore.getState().setSshSectionVisible(visible)
}))
vi.mock('@/lib/tauri-runtime', async (original) => ({
  ...(await original<typeof import('@/lib/tauri-runtime')>()),
  isTauriContext: () => tauri.on
}))

function footer(density: RailDensity): React.JSX.Element {
  return (
    <TooltipProvider>
      <RailDensityProvider density={density}>
        <RailFooter
          isShortcutsOpen={false}
          onShortcutsOpenChange={() => undefined}
          isThemePickerOpen={false}
          onToggleThemePicker={() => undefined}
        />
      </RailDensityProvider>
    </TooltipProvider>
  )
}

describe('RailFooter', () => {
  it('keeps focus on the same button when the density changes', () => {
    const { rerender } = render(footer('expanded'))
    act(() => screen.getByRole('button', { name: 'Settings' }).focus())

    rerender(footer('collapsed'))
    expect(document.activeElement).toHaveAttribute('aria-label', 'Settings')

    rerender(footer('expanded'))
    expect(document.activeElement).toHaveAttribute('aria-label', 'Settings')
  })

  it('does not take focus back after focus left the footer', async () => {
    const { rerender } = render(
      <>
        {footer('expanded')}
        <button type="button">Elsewhere</button>
      </>
    )
    act(() => screen.getByRole('button', { name: 'Settings' }).focus())
    act(() => screen.getByRole('button', { name: 'Elsewhere' }).focus())
    // The blur clears the remembered button on the next frame.
    await act(() => new Promise((resolve) => requestAnimationFrame(() => resolve(undefined))))
    act(() => screen.getByRole('button', { name: 'Elsewhere' }).blur())

    rerender(
      <>
        {footer('collapsed')}
        <button type="button">Elsewhere</button>
      </>
    )
    expect(document.activeElement).not.toHaveAttribute('aria-label', 'Settings')
  })
})

describe('RailFooter Collapse all', () => {
  const folded = (): Record<string, boolean | undefined> => useLocalSectionFolds.getState().folded
  const button = (name: string): HTMLElement => screen.getByRole('button', { name })

  beforeEach(() => {
    tauri.on = false
    useSidebarLayoutStore.setState({ layout: null, dispatch: () => false })
    useLocalSectionFolds.setState({ folded: {}, reopen: [] })
    useRailFilterStore.setState({ open: false, query: '' })
    useProjectStore.setState({ projects: [], groups: [] })
  })

  it('folds every open section, then opens the ones it folded', () => {
    act(() => setRailSectionFolded('quick-chats', true))
    render(footer('expanded'))

    fireEvent.click(button('Collapse all sections'))
    expect(folded()).toEqual({ projects: true, 'quick-chats': true })

    fireEvent.click(button('Show sections again'))
    expect(folded()).toEqual({ projects: false, 'quick-chats': true })
    expect(button('Collapse all sections')).toBeInTheDocument()
  })

  it('opens every section once a header was pressed by hand', () => {
    act(() => setRailSectionFolded('quick-chats', true))
    render(footer('expanded'))
    fireEvent.click(button('Collapse all sections'))
    act(() => setRailSectionFolded('projects', false))
    act(() => setRailSectionFolded('projects', true))

    fireEvent.click(button('Show sections again'))
    expect(folded()).toEqual({ projects: false, 'quick-chats': false })
  })

  it('folds the desktop SSH section too, and leaves it alone on the web', () => {
    const setSshSectionVisible = vi.fn((visible: boolean) =>
      useShellLayoutStore.setState({ sshSectionVisible: visible })
    )
    useShellLayoutStore.setState({ sshSectionVisible: true, setSshSectionVisible })
    const web = render(footer('expanded'))
    fireEvent.click(button('Collapse all sections'))
    expect(setSshSectionVisible).not.toHaveBeenCalled()
    fireEvent.click(button('Show sections again'))
    web.unmount()

    tauri.on = true
    render(footer('expanded'))
    fireEvent.click(button('Collapse all sections'))
    expect(setSshSectionVisible).toHaveBeenLastCalledWith(false)
    fireEvent.click(button('Show sections again'))
    expect(setSshSectionVisible).toHaveBeenLastCalledWith(true)
  })

  it('opens every section once the SSH header was pressed by hand', () => {
    tauri.on = true
    useShellLayoutStore.setState({
      sshSectionVisible: true,
      setSshSectionVisible: (visible) =>
        useShellLayoutStore.setState({ sshSectionVisible: visible })
    })
    act(() => setRailSectionFolded('quick-chats', true))
    const withSsh = (expanded: boolean): React.JSX.Element => (
      <>
        {footer('expanded')}
        <SSHSectionChevron expanded={expanded} />
      </>
    )
    const { rerender } = render(withSsh(true))
    fireEvent.click(button('Collapse all sections'))
    rerender(withSsh(false))
    fireEvent.click(button('Expand SSH section'))
    rerender(withSsh(true))
    fireEvent.click(button('Collapse SSH section'))

    fireEvent.click(button('Show sections again'))
    expect(folded()).toEqual({ projects: false, 'quick-chats': false })
  })

  it('keeps the sections the first press folded when one opened without its header', () => {
    render(footer('expanded'))
    fireEvent.click(button('Collapse all sections'))
    // A fold whose save failed, or another device.
    act(() => useLocalSectionFolds.setState({ folded: { projects: false, 'quick-chats': true } }))

    fireEvent.click(button('Collapse all sections'))
    fireEvent.click(button('Show sections again'))
    expect(folded()).toEqual({ projects: false, 'quick-chats': false })
  })

  it('is disabled while the filter holds the sections open, and absent on the collapsed Rail', () => {
    useRailFilterStore.setState({ open: true })
    const { rerender } = render(footer('expanded'))
    expect(button('Collapse all sections')).toBeDisabled()
    rerender(footer('collapsed'))
    expect(screen.queryByRole('button', { name: 'Collapse all sections' })).not.toBeInTheDocument()
  })
})
