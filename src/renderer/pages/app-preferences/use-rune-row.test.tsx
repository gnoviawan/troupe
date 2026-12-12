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

import { confirmRuneSwitch, hasRunningWork } from '@/lib/confirm-rune-switch'
import { ExperimentalSection } from './experimental-section'
import { installingLabel, runeSwitchPrompt } from './use-rune-row'

function status(available: boolean, client: 'react' | 'rune' = 'react') {
  return { available, client, installedVersion: null }
}

describe('Settings → Experimental on desktop', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    state.terminals = false
    state.sessions = {}
  })

  it('shows the empty state where Rune is not offered (builds without rune-web)', async () => {
    invoke.mockResolvedValueOnce(status(false))
    render(<ExperimentalSection />)
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_status'))
    expect(screen.getByText('Nothing to try yet')).toBeTruthy()
    expect(screen.queryByText('Use Rune on this computer')).toBeNull()
  })

  it('lists "Use Rune on this computer" where Rune is offered', async () => {
    invoke.mockResolvedValueOnce(status(true))
    render(<ExperimentalSection />)
    expect(await screen.findByText('Use Rune on this computer')).toBeTruthy()
    expect(screen.queryByText('Nothing to try yet')).toBeNull()
  })

  it('says Rune updates with this app, not from nightly builds', async () => {
    invoke.mockResolvedValueOnce(status(true))
    render(<ExperimentalSection />)
    expect(await screen.findByText(/Rune updates with this app/)).toBeTruthy()
    expect(screen.queryByText(/nightly builds/)).toBeNull()
    // The preview wording stays.
    expect(screen.getByText(/native client in preview/)).toBeTruthy()
  })

  it('confirms, installs, then switches', async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === 'rune_handoff_status') return status(true)
      if (command === 'rune_handoff_install') return '0.6.117'
      return undefined
    })
    confirm.mockResolvedValue(true)
    state.terminals = true
    render(<ExperimentalSection />)
    fireEvent.click(await screen.findByRole('button', { name: 'Use Rune' }))
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_switch'))
    expect(confirm.mock.calls[0][0]).toContain('terminal sessions close')
    const order = invoke.mock.calls
      .map(([command]) => command)
      .filter((command) => command !== 'rune_handoff_progress')
    expect(order).toEqual(['rune_handoff_status', 'rune_handoff_install', 'rune_handoff_switch'])
  })

  it('shows the download percent while it installs', async () => {
    let finish: (version: string) => void = () => {}
    invoke.mockImplementation(async (command: string) => {
      if (command === 'rune_handoff_status') return status(true)
      if (command === 'rune_handoff_progress') return { received: 58_043_013, total: 116_086_026 }
      if (command === 'rune_handoff_install') return new Promise<string>((done) => (finish = done))
      return undefined
    })
    confirm.mockResolvedValue(true)
    render(<ExperimentalSection />)
    fireEvent.click(await screen.findByRole('button', { name: 'Use Rune' }))
    expect(
      await screen.findByRole('button', { name: 'Installing Rune… 50%' }, { timeout: 2000 })
    ).toBeTruthy()
    finish('0.7.117')
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('rune_handoff_switch'))
  })

  it('does nothing when the confirm is declined', async () => {
    invoke.mockResolvedValueOnce(status(true))
    confirm.mockResolvedValue(false)
    render(<ExperimentalSection />)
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
    render(<ExperimentalSection />)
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

describe('confirmRuneSwitch', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    state.terminals = false
    state.sessions = {}
  })

  it('warns about running terminals and chats with the caller’s labels', async () => {
    state.terminals = true
    state.sessions = { 'session-1': { busy: true } }
    confirm.mockResolvedValue(true)

    await expect(
      confirmRuneSwitch({ title: 'Restart into Rune', okLabel: 'Restart into Rune' })
    ).resolves.toBe(true)

    expect(confirm).toHaveBeenCalledWith(
      expect.stringContaining('terminal sessions close and the chats that are working stop'),
      {
        title: 'Restart into Rune',
        kind: 'warning',
        okLabel: 'Restart into Rune',
        cancelLabel: 'Not now'
      }
    )
  })

  it('reports running work only while a terminal or streaming chat is live', () => {
    expect(hasRunningWork()).toBe(false)
    state.terminals = true
    expect(hasRunningWork()).toBe(true)
    state.terminals = false
    state.sessions = { 'session-1': { busy: true } }
    expect(hasRunningWork()).toBe(true)
    state.sessions = { 'session-1': { busy: false } }
    expect(hasRunningWork()).toBe(false)
  })
})

describe('installingLabel', () => {
  it('shows the percent once the size is known', () => {
    expect(installingLabel(null)).toBe('Installing Rune…')
    expect(installingLabel({ received: 10, total: 0 })).toBe('Installing Rune…')
    expect(installingLabel({ received: 48_756_131, total: 116_086_026 })).toBe(
      'Installing Rune… 42%'
    )
    expect(installingLabel({ received: 200, total: 100 })).toBe('Installing Rune… 100%')
  })
})
