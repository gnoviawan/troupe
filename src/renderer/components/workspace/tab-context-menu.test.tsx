import { fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const threadWindow = vi.hoisted(() => ({ supported: true, popOut: vi.fn() }))

vi.mock('@/lib/thread-window', () => ({
  isThreadWindowSupported: () => threadWindow.supported,
  popOutThread: threadWindow.popOut
}))
vi.mock('@/components/chat/ReloadChatMenuItem', () => ({ ReloadChatMenuItem: () => null }))

import { TabContextMenu } from './tab-context-menu'

function openMenu(chatSessionId?: string): void {
  render(
    <TabContextMenu
      kind={chatSessionId ? 'agent-chat' : 'editor'}
      onClose={vi.fn()}
      chatSessionId={chatSessionId}
    >
      <button type="button">tab</button>
    </TabContextMenu>
  )
  fireEvent.contextMenu(screen.getByText('tab'))
}

describe('TabContextMenu Open in new window', () => {
  beforeEach(() => {
    threadWindow.supported = true
    threadWindow.popOut.mockClear()
  })

  it('pops the chat of the tab out', () => {
    openMenu('s1')
    fireEvent.click(screen.getByRole('menuitem', { name: 'Open in new window' }))
    expect(threadWindow.popOut).toHaveBeenCalledWith('s1', 'chat-tab-menu')
  })

  it('is left out where a chat cannot have its own window', () => {
    threadWindow.supported = false
    openMenu('s1')
    expect(screen.getByRole('menuitem', { name: 'Close' })).toBeInTheDocument()
    expect(screen.queryByRole('menuitem', { name: 'Open in new window' })).toBeNull()
  })

  it('is left out of a tab that is not a chat', () => {
    openMenu()
    expect(screen.queryByRole('menuitem', { name: 'Open in new window' })).toBeNull()
  })
})
