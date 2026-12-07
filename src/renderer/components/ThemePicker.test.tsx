import { act, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { resetShellLayoutStoreForTests, useShellLayoutStore } from '@/stores/shell-layout-store'
import { useThemePickerStore } from '@/stores/theme-picker-store'
import { ThemePicker } from './ThemePicker'

function openPicker(): HTMLElement {
  act(() => useThemePickerStore.getState().open('termul'))
  return screen.getByRole('dialog', { name: 'Color theme picker' })
}

describe('ThemePicker anchor', () => {
  beforeEach(() => {
    // The picker scrolls its highlighted row into view; jsdom has no layout.
    Element.prototype.scrollIntoView = vi.fn()
    resetShellLayoutStoreForTests()
    useShellLayoutStore.setState({ status: 'unavailable' })
    useThemePickerStore.getState().close()
  })

  afterEach(() => {
    act(() => useThemePickerStore.getState().close())
  })

  it('opens beside the expanded Rail: rail width + 8px gutter', () => {
    useShellLayoutStore.setState({ railExpanded: true, railWidth: 240 })
    render(<ThemePicker />)
    const dialog = openPicker()
    expect(dialog).not.toHaveClass('left-14')
    expect(dialog.style.left).toBe('248px')
  })

  it('opens beside the collapsed Rail: 48px + 8px gutter', () => {
    useShellLayoutStore.setState({ railExpanded: false, railWidth: 240 })
    render(<ThemePicker />)
    expect(openPicker().style.left).toBe('56px')
  })

  it('follows a Rail resize while open', () => {
    render(<ThemePicker />)
    const dialog = openPicker()
    expect(dialog.style.left).toBe('256px')

    act(() => useShellLayoutStore.getState().setRailWidth(300))
    expect(dialog.style.left).toBe('308px')
  })

  it('does not auto-focus the search field on mobile shell so the keyboard stays down', async () => {
    const originalMatchMedia = window.matchMedia
    window.matchMedia = vi.fn((query: string) => ({
      matches: query.includes('max-width: 767px'),
      media: query,
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn()
    })) as unknown as typeof window.matchMedia
    const raf = vi.spyOn(window, 'requestAnimationFrame').mockImplementation((cb) => {
      cb(0)
      return 1
    })
    try {
      render(<ThemePicker />)
      const dialog = openPicker()
      const input = screen.getByRole('searchbox', { name: 'Search themes' })
      expect(input).toHaveAttribute('enterkeyhint', 'search')
      expect(dialog).toHaveFocus()
      expect(input).not.toHaveFocus()

      // Tapping Search themes and typing must keep focus in the search input.
      input.focus()
      expect(input).toHaveFocus()
      act(() => {
        fireEvent.change(input, { target: { value: 'drac' } })
      })
      expect(input).toHaveFocus()
    } finally {
      raf.mockRestore()
      window.matchMedia = originalMatchMedia
    }
  })
})
