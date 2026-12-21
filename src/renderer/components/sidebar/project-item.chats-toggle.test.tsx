import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import type { Project } from '@/types/project'
import { ProjectItem, type ProjectItemProps } from './project-item'

const project = { id: 'p1', name: 'Alpha', path: '/repo', color: 'blue' } as Project

function renderItem(props: Partial<ProjectItemProps> = {}) {
  const onClick = vi.fn()
  const onToggleChats = vi.fn()
  const onNewChat = vi.fn()
  render(
    <TooltipProvider>
      <ProjectItem
        project={project}
        isActive
        isEditing={false}
        editName=""
        status={{} as ProjectItemProps['status']}
        onOpenNeedsYou={vi.fn()}
        onClick={onClick}
        onNewChat={onNewChat}
        onContextMenu={vi.fn()}
        onEditNameChange={vi.fn()}
        onSaveRename={vi.fn()}
        onCancelRename={vi.fn()}
        onSettingsClick={vi.fn()}
        onToggleChats={onToggleChats}
        chatsListId="rail-chats-p1"
        {...props}
      />
    </TooltipProvider>
  )
  return { onClick, onToggleChats, onNewChat }
}

describe('ProjectItem icon fold toggle', () => {
  it('makes the project icon the toggle, named for what it does', () => {
    renderItem()
    const toggle = screen.getByRole('button', { name: 'Hide chats in Alpha' })
    expect(toggle).toHaveAttribute('aria-expanded', 'true')
    expect(toggle).toHaveAttribute('aria-controls', 'rail-chats-p1')
    // It is the icon column itself: no chevron at the row's end any more.
    expect(toggle).toHaveAttribute('data-rail-icon-column')
    const row = toggle.closest('[data-project-row]')
    expect(row?.querySelectorAll('[data-rail-icon-column]')).toHaveLength(1)
    expect(row?.lastElementChild?.contains(toggle)).toBe(false)
    expect(screen.queryByTestId('project-chats-count')).not.toBeInTheDocument()
  })

  it('crossfades the icon for the chevron on hover or keyboard focus, in the same 16px box', () => {
    renderItem()
    const toggle = screen.getByTestId('project-chats-toggle')
    // 16px box, 24 x 24 hit area, a neutral focus ring.
    expect(toggle).toHaveClass(
      'size-4',
      'group/icon',
      'relative',
      'after:absolute',
      'after:-inset-1'
    )
    expect(toggle.className).toContain('focus-visible:')
    const icon = toggle.querySelector('[data-project-icon-face]')
    const chevron = toggle.querySelector('[data-project-chevron-face]')
    for (const face of [icon, chevron]) {
      expect(face).toHaveClass(
        'absolute',
        'inset-0',
        'size-4',
        'transition-opacity',
        'duration-150',
        'ease-out',
        'motion-reduce:transition-none'
      )
    }
    expect(icon).toHaveClass('group-hover/icon:opacity-0', 'group-focus-visible/icon:opacity-0')
    expect(icon).not.toHaveClass('opacity-0')
    expect(chevron).toHaveClass(
      'opacity-0',
      'group-hover/icon:opacity-100',
      'group-focus-visible/icon:opacity-100'
    )
    // Down when open (the right chevron turned), right when folded.
    expect(chevron?.querySelector('svg')).toHaveClass('rotate-90')
  })

  it('shows how many chats a folded list hides at the row end, as information', () => {
    renderItem({ chatsExpanded: false, chatCount: 7 })
    const count = screen.getByTestId('project-chats-count')
    expect(count).toHaveTextContent('7')
    expect(count).toHaveClass('pointer-events-none')
    expect(count.closest('button')).toBeNull()
  })

  it('toggles without opening the project; the rest of the row opens it', () => {
    const { onClick, onToggleChats } = renderItem()
    fireEvent.click(screen.getByTestId('project-chats-toggle'))
    expect(onToggleChats).toHaveBeenCalledTimes(1)
    expect(onClick).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: /^Project: Alpha/ }))
    expect(onClick).toHaveBeenCalledTimes(1)
    expect(onToggleChats).toHaveBeenCalledTimes(1)
  })

  it('reads "Show chats" while the list is collapsed', () => {
    renderItem({ chatsExpanded: false })
    const toggle = screen.getByRole('button', { name: 'Show chats in Alpha' })
    expect(toggle).toHaveAttribute('aria-expanded', 'false')
    expect(toggle.querySelector('[data-project-chevron-face] svg')).not.toHaveClass('rotate-90')
    expect(toggle).not.toHaveAttribute('aria-controls')
  })

  it('keeps Left and Right on the row folding and unfolding', () => {
    const { onToggleChats } = renderItem()
    const row = screen.getByRole('button', { name: /^Project: Alpha/ })
    fireEvent.keyDown(row, { key: 'ArrowLeft' })
    expect(onToggleChats).toHaveBeenCalledTimes(1)
    fireEvent.keyDown(row, { key: 'ArrowRight' })
    expect(onToggleChats).toHaveBeenCalledTimes(1)
  })

  it('leaves a plain icon without a chat list', () => {
    renderItem({ onToggleChats: undefined })
    expect(screen.queryByTestId('project-chats-toggle')).not.toBeInTheDocument()
    const column = screen
      .getByTestId('project-item-p1')
      .querySelector('[data-rail-icon-column]') as HTMLElement
    expect(column.tagName).toBe('SPAN')
    expect(column.querySelector('[data-project-chevron-face]')).toBeNull()
  })
})

describe('ProjectItem new chat button', () => {
  it('shows "+" on the row, and it starts a chat without opening the row', () => {
    const { onClick, onNewChat } = renderItem()
    fireEvent.click(screen.getByRole('button', { name: 'New chat in Alpha' }))
    expect(onNewChat).toHaveBeenCalledTimes(1)
    expect(onClick).not.toHaveBeenCalled()
  })

  it('keeps "+" at rest on the active project, and shows it on hover or focus elsewhere', () => {
    renderItem({ isActive: false })
    const plus = screen.getByTestId('project-row-new-chat').parentElement
    expect(plus).toHaveClass(
      'flex',
      'opacity-0',
      'group-hover:opacity-100',
      'group-focus-within:opacity-100'
    )
    expect(plus).not.toHaveClass('hidden')
    // The "+" keeps its room at rest, so the row's padding and its marks do
    // not move when it shows (no layout shift on hover).
    const row = screen.getByTestId('project-item-p1').querySelector('[data-project-row]')
    expect(row).toHaveClass('px-3')
    expect(row).not.toHaveClass('pr-4')
  })

  it('gives each 20px row action a 24 x 28 hit area without changing its size', () => {
    renderItem({ isActive: false })
    for (const name of ['More actions for Alpha', 'Settings for Alpha', 'New chat in Alpha']) {
      expect(screen.getByRole('button', { name })).toHaveClass(
        'size-5',
        'relative',
        'after:absolute',
        'after:-inset-x-0.5',
        'after:-inset-y-1',
        'transition-colors',
        'duration-150',
        'ease-out'
      )
    }
  })

  it('shows "+" at rest on the active project', () => {
    renderItem({ isActive: true })
    expect(screen.getByTestId('project-row-new-chat').parentElement).toHaveClass('flex')
    expect(screen.getByTestId('project-row-new-chat').parentElement).not.toHaveClass('hidden')
  })

  it('has no "+" while renaming', () => {
    renderItem({ isEditing: true })
    expect(screen.queryByTestId('project-row-new-chat')).not.toBeInTheDocument()
  })
})
