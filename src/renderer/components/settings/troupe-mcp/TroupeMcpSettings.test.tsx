import type { TroupeMcpStatus } from '@shared/types/troupe-mcp.types'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { TroupeMcpSettings } from './TroupeMcpSettings'
import {
  clientInitials,
  clientsSummary,
  connectPrompt,
  toolLabel,
  verifiedCall
} from './troupe-mcp-copy'

const { api } = vi.hoisted(() => ({
  api: { getStatus: vi.fn(), updateSettings: vi.fn(), forgetClient: vi.fn() }
}))

vi.mock('@/lib/troupe-mcp-api', () => ({ troupeMcpApi: api }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

const HELPER = '/home/u/.troupe/bin/troupe mcp'

function status(overrides: Partial<TroupeMcpStatus> = {}): TroupeMcpStatus {
  return {
    enabled: true,
    allowApprovals: false,
    port: 47821,
    path: '/mcp',
    local: { port: 47821, fellBack: false, error: null, helperCommand: HELPER },
    clients: [
      {
        id: 'client-1',
        name: 'claude-code',
        version: '2.4.1',
        transport: 'local',
        address: null,
        firstSeenMs: Date.UTC(2026, 0, 1, 14, 2),
        lastSeenMs: Date.UTC(2026, 0, 1, 14, 31),
        active: true,
        toolCalls: 2,
        lastTool: 'get_thread_status'
      }
    ],
    activity: [
      {
        atMs: Date.UTC(2026, 0, 1, 14, 31),
        clientId: 'client-1',
        clientName: 'claude-code',
        tool: 'get_thread_status',
        threadId: 'chat-7',
        ok: true
      },
      {
        atMs: Date.UTC(2026, 0, 1, 14, 2),
        clientId: 'client-1',
        clientName: 'claude-code',
        tool: 'list_projects',
        threadId: null,
        ok: true
      }
    ],
    canChange: true,
    sameComputer: true,
    notSaved: null,
    ...overrides
  }
}

function serve(current: TroupeMcpStatus): void {
  api.getStatus.mockResolvedValue({ success: true, data: current })
  api.updateSettings.mockImplementation(async (change: Partial<TroupeMcpStatus>) => ({
    success: true,
    data: { ...current, ...change }
  }))
  api.forgetClient.mockResolvedValue({ success: true, data: { ...current, clients: [] } })
}

beforeEach(() => {
  vi.clearAllMocks()
})

describe('TroupeMcpSettings', () => {
  it('starts off with the prompt hidden and turns on from the switch', async () => {
    serve(
      status({
        enabled: false,
        clients: [],
        activity: [],
        local: { port: null, fellBack: false, error: null, helperCommand: HELPER }
      })
    )
    render(<TroupeMcpSettings />)
    const toggle = await screen.findByRole('switch', { name: 'Let other AI apps use Troupe' })
    expect(toggle).not.toBeChecked()
    expect(screen.getByText(/Turn on Troupe MCP, then connect an AI/)).toBeInTheDocument()
    expect(
      screen.getByText('Turn on Troupe MCP to get the prompt for your AI.')
    ).toBeInTheDocument()
    expect(screen.queryByText(/Connect yourself to my Troupe app/)).toBeNull()
    expect(screen.queryByRole('button', { name: 'Copy prompt' })).toBeNull()
    fireEvent.click(toggle)
    await waitFor(() => expect(api.updateSettings).toHaveBeenCalledWith({ enabled: true }))
  })

  it('shows the local URL, connected apps, their activity and a token-free prompt', async () => {
    serve(status())
    render(<TroupeMcpSettings />)
    expect(await screen.findByText('http://127.0.0.1:47821/mcp')).toBeInTheDocument()
    expect(screen.getByText('claude-code')).toBeInTheDocument()
    expect(screen.getByText('1 active')).toBeInTheDocument()
    expect(screen.getByText(/Verified · claude-code listed your projects/)).toBeInTheDocument()

    const prompt = screen.getByText(/Connect yourself to my Troupe app/)
    expect(prompt.textContent).toContain(HELPER)
    expect(prompt.textContent).not.toMatch(/token/i)

    fireEvent.click(screen.getByRole('button', { name: 'Show claude-code activity' }))
    expect(screen.getByText('Checked status')).toBeInTheDocument()
    expect(screen.getByText('chat-7')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Remove from list' }))
    await waitFor(() => expect(api.forgetClient).toHaveBeenCalledWith('client-1'))
    expect(await screen.findByText(/No AI has connected yet/)).toBeInTheDocument()
  })

  it('keeps a failed change on screen and labels unknown tools by name', async () => {
    serve(status())
    api.updateSettings.mockResolvedValue({
      success: false,
      error: 'The change is on now but was not saved.',
      code: 'NOT_SAVED'
    })
    render(<TroupeMcpSettings />)
    fireEvent.click(
      await screen.findByRole('switch', { name: 'Let connected AI answer permission requests' })
    )
    expect(await screen.findByText('The change is on now but was not saved.')).toBeInTheDocument()
    expect(toolLabel('__proto__')).toBe('__proto__')
    expect(toolLabel('constructor')).toBe('constructor')
  })

  it('shows settings the host could not save and saves them again', async () => {
    serve(status({ notSaved: 'disk full' }))
    render(<TroupeMcpSettings />)
    expect(
      await screen.findByText(/were not saved, so they reset when Troupe restarts: disk full/)
    ).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Save again' }))
    await waitFor(() => expect(api.updateSettings).toHaveBeenCalledWith({}))
  })

  it('offers Save again next to the error of a change that was not saved', async () => {
    serve(status())
    api.updateSettings.mockResolvedValueOnce({
      success: false,
      error: 'The change is on now but was not saved.',
      code: 'NOT_SAVED'
    })
    render(<TroupeMcpSettings />)
    fireEvent.click(
      await screen.findByRole('switch', { name: 'Let connected AI answer permission requests' })
    )
    expect(await screen.findByText('The change is on now but was not saved.')).toBeInTheDocument()
    // The next status read reports the unsaved settings.
    api.getStatus.mockResolvedValue({
      success: true,
      data: status({ allowApprovals: true, notSaved: 'disk full' })
    })
    fireEvent.click(await screen.findByRole('button', { name: 'Save again' }, { timeout: 7000 }))
    await waitFor(() => expect(api.updateSettings).toHaveBeenLastCalledWith({}))
  }, 10000)

  it('names a local listener that could not start', async () => {
    serve(
      status({
        local: {
          port: null,
          fellBack: false,
          error: 'Ports 47821 to 47830 are all in use.',
          helperCommand: HELPER
        }
      })
    )
    render(<TroupeMcpSettings />)
    expect(await screen.findByText('Not listening')).toBeInTheDocument()
    expect(screen.getByText('Ports 47821 to 47830 are all in use.')).toBeInTheDocument()
  })

  it('is view only for a remote viewer, with a URL prompt instead of the helper', async () => {
    serve(status({ canChange: false, sameComputer: false }))
    render(<TroupeMcpSettings />)
    expect(await screen.findByText(/View only on this device/)).toBeInTheDocument()
    expect(screen.getByRole('switch', { name: 'Let other AI apps use Troupe' })).toBeDisabled()
    expect(
      screen.getByRole('switch', { name: 'Let connected AI answer permission requests' })
    ).toBeDisabled()
    const prompt = screen.getByText(/Connect yourself to my Troupe app/)
    expect(prompt.textContent).toContain('/mcp')
    expect(prompt.textContent).toContain('TROUPE_TOKEN')
    expect(prompt.textContent).not.toContain(HELPER)
  })

  it('offers a retry when the status cannot be read', async () => {
    api.getStatus.mockResolvedValue({
      success: false,
      error: 'Troupe MCP is not available on this host.',
      code: 'CAPABILITY_UNAVAILABLE'
    })
    render(<TroupeMcpSettings />)
    expect(await screen.findByText('Troupe MCP is not available on this host.')).toBeInTheDocument()
    serve(status())
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByText('claude-code')).toBeInTheDocument()
  })

  it('L1: shows a human error with Try again and clears Listening when the server goes down after a good load', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      serve(status({ sameComputer: false }))
      render(<TroupeMcpSettings />)
      expect(await screen.findByText('Listening on this server')).toBeInTheDocument()

      api.getStatus.mockResolvedValue({
        success: false,
        error: 'Failed to fetch',
        code: 'NETWORK_ERROR'
      })
      await vi.advanceTimersByTimeAsync(5000)

      expect(await screen.findByRole('alert')).not.toHaveTextContent('Failed to fetch')
      expect(screen.getByRole('alert')).toHaveTextContent(/Could not reach Troupe/i)
      expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
      expect(screen.queryByText('Listening on this server')).toBeNull()
      expect(screen.getByText('Server unreachable')).toBeInTheDocument()

      serve(status({ sameComputer: false }))
      fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
      expect(await screen.findByText('Listening on this server')).toBeInTheDocument()
      expect(screen.queryByRole('alert')).toBeNull()
    } finally {
      vi.useRealTimers()
    }
  })

  it('L2: keeps activity timestamps on one line without wrapping', async () => {
    serve(status())
    render(<TroupeMcpSettings />)
    fireEvent.click(await screen.findByRole('button', { name: 'Show claude-code activity' }))
    const checked = screen.getByText('Checked status')
    const row = checked.closest('li')
    expect(row).not.toBeNull()
    const timeEl = row?.querySelector('span')
    expect(timeEl).toHaveClass('whitespace-nowrap')
  })
})

describe('troupe MCP copy', () => {
  it('keeps the token out of both prompts', () => {
    expect(connectPrompt({ kind: 'local', command: HELPER })).toContain(`Command:  ${HELPER}`)
    const remote = connectPrompt({ kind: 'remote', url: 'https://troupe.example/mcp' })
    expect(remote).toContain('URL:      https://troupe.example/mcp')
    expect(remote).toContain('TROUPE_TOKEN env variable')
  })

  it('summarizes apps, badges and the verifying call', () => {
    const current = status()
    expect(clientsSummary([])).toBeNull()
    expect(
      clientsSummary([...current.clients, { ...current.clients[0], id: 'c2', active: false }])
    ).toBe('1 active · 1 idle')
    expect(clientInitials('claude-code')).toBe('CC')
    expect(clientInitials('cursor')).toBe('Cu')
    expect(verifiedCall(current.activity)?.tool).toBe('list_projects')
    expect(verifiedCall([{ ...current.activity[1], ok: false }])).toBeNull()
  })
})
