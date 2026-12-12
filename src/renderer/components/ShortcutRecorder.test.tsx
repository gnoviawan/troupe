import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import type { KeyboardShortcut, KeyboardShortcutsConfig } from '@/types/settings'
import { ShortcutRecorder } from './ShortcutRecorder'

const unbound: KeyboardShortcut = {
  id: 'commandHistory',
  label: 'Command history',
  description: 'Search command history',
  defaultKey: ''
}

const bound: KeyboardShortcut = {
  id: 'commandPalette',
  label: 'Command palette',
  description: 'Open the command palette for quick actions',
  defaultKey: 'ctrl+k'
}

function renderRecorder(shortcut: KeyboardShortcut): HTMLElement {
  const all = { [shortcut.id]: shortcut } as KeyboardShortcutsConfig
  render(
    <ShortcutRecorder
      shortcut={shortcut}
      allShortcuts={all}
      onUpdate={() => undefined}
      onReset={() => undefined}
      variant="compact"
    />
  )
  return screen.getByRole('button', { name: `Record ${shortcut.label} shortcut` })
}

describe('ShortcutRecorder compact keycap (#2525 item 19)', () => {
  it('shows Not set as plain text instead of an empty keycap when the shortcut has no binding', () => {
    const cell = renderRecorder(unbound)
    expect(cell).toHaveTextContent('Not set')
    expect(cell.className).not.toContain('border-border')
    expect(cell.className).not.toContain('min-w-[88px]')
  })

  it('keeps the keycap for a bound shortcut', () => {
    const cell = renderRecorder(bound)
    expect(cell).toHaveTextContent('Ctrl+K')
    expect(cell.className).toContain('border-border')
  })
})
