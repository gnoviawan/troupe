import { fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { EditorViewMode } from '@/lib/editor-file-kind'
import { useAppSettingsStore } from '@/stores/app-settings-store'
import { EditorToolbar } from './EditorToolbar'

const { mobileRef, writeDebounced } = vi.hoisted(() => ({
  mobileRef: { current: false },
  writeDebounced: vi.fn(async () => ({ success: true, data: undefined }))
}))

vi.mock('@/hooks/use-mobile-web-shell', () => ({
  useMobileWebShell: () => mobileRef.current,
  MOBILE_WEB_SHELL_MAX_PX: 767
}))

vi.mock('@/lib/api', async (load) => ({
  ...(await load<typeof import('@/lib/api')>()),
  persistenceApi: { writeDebounced }
}))

function show(filePath: string, viewMode: EditorViewMode = 'preview'): void {
  render(<EditorToolbar viewMode={viewMode} onViewModeChange={vi.fn()} filePath={filePath} />)
}

describe('EditorToolbar full width', () => {
  beforeEach(() => {
    mobileRef.current = false
    writeDebounced.mockClear()
    useAppSettingsStore.getState().updateSetting('markdownFullWidth', false)
  })

  it('switches the document width and saves the choice', () => {
    show('/repo/README.md')
    const toggle = screen.getByRole('button', { name: 'Full width' })
    expect(toggle).toHaveAttribute('aria-pressed', 'false')
    expect(toggle).toHaveAttribute('title', 'Use the full width')

    fireEvent.click(toggle)
    expect(toggle).toHaveAttribute('aria-pressed', 'true')
    expect(toggle).toHaveAttribute('title', 'Use a boxed column')
    expect(writeDebounced).toHaveBeenCalledWith(
      expect.any(String),
      expect.objectContaining({ markdownFullWidth: true })
    )
  })

  it('stays in the bar but off in source view', () => {
    show('/repo/README.md', 'code')
    expect(screen.getByRole('button', { name: 'Full width' })).toBeDisabled()
  })

  it('is only for Markdown on a wide shell', () => {
    show('/repo/page.html')
    expect(screen.queryByRole('button', { name: 'Full width' })).toBeNull()
    mobileRef.current = true
    show('/repo/README.md')
    expect(screen.queryByRole('button', { name: 'Full width' })).toBeNull()
  })
})
