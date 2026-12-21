import { act, render, screen } from '@testing-library/react'
import { createRef } from 'react'
import { describe, expect, it } from 'vitest'
import { SlashCommandMenu, type SlashMenuHandle } from './SlashCommandMenu'
import { buildSlashSections } from './slash-menu-model'

function renderMenu(commands: Parameters<typeof buildSlashSections>[0]['commands']): void {
  const sections = buildSlashSections({ commands, configOptions: [], modes: null, filter: '' })
  render(<SlashCommandMenu sections={sections} onSelect={() => {}} />)
}

describe('SlashCommandMenu', () => {
  it("shows a command's input hint after its name", () => {
    renderMenu([
      { name: 'review', description: 'Review a pull request', input: { hint: 'pr-number' } }
    ])

    expect(screen.getByRole('option')).toHaveTextContent('/reviewpr-numberReview a pull request')
  })

  it('shows no hint for a command without input', () => {
    renderMenu([{ name: 'compact', description: 'Compact the conversation', input: null }])

    expect(screen.getByRole('option')).toHaveTextContent(/^\/compactCompact the conversation$/)
  })

  it('moves the highlight back to the best match when the filter changes', () => {
    const commands = [
      { name: 'clear', description: 'Clear the conversation', input: null },
      { name: 'compact', description: 'Compact the conversation', input: null },
      { name: 'cost', description: 'Show usage cost', input: null }
    ]
    const sectionsFor = (filter: string) =>
      buildSlashSections({ commands, configOptions: [], modes: null, filter })
    const ref = createRef<SlashMenuHandle>()
    const picked: string[] = []
    const onSelect = (item: { kind: string; name?: string }) => picked.push(item.name ?? '')
    const { rerender } = render(
      <SlashCommandMenu ref={ref} sections={sectionsFor('')} onSelect={onSelect} />
    )
    act(() => ref.current?.move(1))
    act(() => ref.current?.move(1))

    rerender(<SlashCommandMenu ref={ref} sections={sectionsFor('co')} onSelect={onSelect} />)
    act(() => {
      ref.current?.selectHighlighted()
    })

    expect(picked).toEqual(['compact'])
  })
})
