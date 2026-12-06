import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

const { invoke, confirm, toastError, state } = vi.hoisted(() => ({
  invoke: vi.fn(),
  confirm: vi.fn(),
  toastError: vi.fn(),
  state: { terminals: false, sessions: {} as Record<string, { busy: boolean }> }
}))

vi.mock('@/lib/tauri-core', () => ({ invoke }))
vi.mock('@/lib/tauri-dialog', () => ({ confirm }))
vi.mock('@/lib/tauri-runtime', () => ({ isTauriContext: () => true }))
vi.mock('@/lib/tauri-safe-update', () => ({ hasActiveTerminalSessions: () => state.terminals }))
vi.mock('@/stores/chat-activity-store', () => ({
  useChatActivityStore: {
    getState: () => ({ sessions: state.sessions, viewing: [] }),
    subscribe: () => () => {}
  }
}))
vi.mock('sonner', () => ({ toast: { error: toastError } }))

import { ExperimentalGroup, runeSwitchPrompt } from './experimental-group'

function status(available: boolean, client: 'react' | 'rune' = 'react') {
  return { available, client, installedVersion: null }
}

describe('ExperimentalGroup', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    state.terminals = false
    state.sessions = {}
  })

  it('renders nothing where Rune is not offered (stable builds)', async () => {
    invoke.mockResolvedValueOnce(status(false))
    const { container } = render(<ExperimentalGroup />)
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_status'))
    expect(container).toBeEmptyDOMElement()
  })

  it('confirms, installs, then switches', async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === 'rune_handoff_status') return status(true)
      if (command === 'rune_handoff_install') return '0.6.117'
      return undefined
    })
    confirm.mockResolvedValue(true)
    state.terminals = true
    render(<ExperimentalGroup />)
    fireEvent.click(await screen.findByRole('button', { name: 'Use Rune' }))
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_switch'))
    expect(confirm.mock.calls[0][0]).toContain('terminal sessions close')
    const order = invoke.mock.calls.map(([command]) => command)
    expect(order).toEqual(['rune_handoff_status', 'rune_handoff_install', 'rune_handoff_switch'])
  })

  it('does nothing when the confirm is declined', async () => {
    invoke.mockResolvedValueOnce(status(true))
    confirm.mockResolvedValue(false)
    render(<ExperimentalGroup />)
    fireEvent.click(await screen.findByRole('button', { name: 'Use Rune' }))
    await waitFor(() => expect(confirm).toHaveBeenCalled())
    expect(invoke).toHaveBeenCalledTimes(1)
  })

  it('reports a refused install and does not switch', async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === 'rune_handoff_status') return status(true)
      if (command === 'rune_handoff_install') throw 'signature verification failed'
      return undefined
    })
    confirm.mockResolvedValue(true)
    render(<ExperimentalGroup />)
    fireEvent.click(await screen.findByRole('button', { name: 'Use Rune' }))
    await waitFor(() => expect(toastError).toHaveBeenCalled())
    expect(toastError.mock.calls[0][1].description).toContain('signature')
    expect(invoke).not.toHaveBeenCalledWith('rune_handoff_switch')
    expect(screen.getByRole('button', { name: 'Use Rune' })).toBeEnabled()
  })
})

describe('runeSwitchPrompt', () => {
  it('names what quitting closes', () => {
    expect(runeSwitchPrompt(false, false)).not.toMatch(/close\.|stop\./)
    expect(runeSwitchPrompt(true, false)).toContain('terminal sessions close')
    expect(runeSwitchPrompt(false, true)).toContain('chats that are working stop')
    expect(runeSwitchPrompt(true, true)).toContain('terminal sessions close and the chats')
  })
})
