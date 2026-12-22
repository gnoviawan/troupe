import type { SubagentCaps } from '@shared/types/subagent'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { toast } from 'sonner'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { acpStopSubagent, type ToolCall } from '@/lib/acp-api'
import { logFrontendError } from '@/lib/log-api'
import {
  endedState,
  type SubagentRecordOverrides,
  subagentToolCall
} from '@/lib/test-utils/subagent'
import { useAcpStore } from '@/stores/acp-store'
import type { ChatMessage } from '@/stores/acp-store/types'
import { useOverlayStackStore } from '@/stores/overlay-stack-store'
import { AgentsTray } from './AgentsTray'
import { SubagentSurfaceProvider } from './SubagentSurface'

const mobileRef = vi.hoisted(() => ({ current: false }))
vi.mock('@/hooks/use-mobile-web-shell', () => ({ useMobileWebShell: () => mobileRef.current }))
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))
vi.mock('sonner', () => ({ toast: { error: vi.fn() } }))
vi.mock('@/lib/acp-api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/acp-api')>()),
  acpStopSubagent: vi.fn()
}))
vi.mock('framer-motion', async () => {
  const actual = await vi.importActual<typeof import('framer-motion')>('framer-motion')
  return { ...actual, useReducedMotion: () => true }
})

const user: ChatMessage = {
  id: 'u1',
  role: 'user',
  blocks: [],
  streaming: false,
  timestamp: 1,
  seq: 1
}

const STOPPABLE: Partial<SubagentCaps> = { stop: 'session-cancel', liveProgress: true }

/** An RFD child session's dispatch card, as the host maps it. */
function child(id: string, record: SubagentRecordOverrides = {}): ToolCall {
  return subagentToolCall(
    {
      id: `child-${id}` as never,
      source: 'acp-rfd',
      title: `Agent ${id}`,
      caps: STOPPABLE,
      ...record
    },
    { toolCallId: `termul-subagent:child-${id}`, seq: 2, timestamp: Date.now() }
  )
}

function Chat({ toolCalls }: { toolCalls: ToolCall[] }): React.JSX.Element {
  useAcpStore.setState({ messages: { s1: [user] }, toolCalls: { s1: toolCalls } })
  return (
    <TooltipProvider>
      <SubagentSurfaceProvider
        sessionId="s1"
        agentId="agent-1"
        toolCalls={toolCalls}
        messages={[user]}
        turnActive
        filePathContext={undefined}
        isVisible
      >
        <AgentsTray sessionId="s1" turnActive isVisible />
      </SubagentSurfaceProvider>
    </TooltipProvider>
  )
}

const header = () => document.querySelector<HTMLElement>('[data-agents-tray-header]')!

/** Expands the tray when it is collapsed. */
function expandTray(): void {
  if (header().getAttribute('aria-expanded') !== 'true') fireEvent.click(header())
}

function openPanel(title: string) {
  expandTray()
  fireEvent.click(screen.getByRole('button', { name: new RegExp(`^${title}`) }))
  return screen.getByTestId('subagent-panel')
}

describe('Stop one subagent', () => {
  beforeEach(() => {
    mobileRef.current = false
    useOverlayStackStore.setState({ stack: [] })
    vi.mocked(acpStopSubagent).mockReset()
    vi.mocked(toast.error).mockReset()
    vi.mocked(logFrontendError).mockClear()
  })

  it('stops from the panel header at once and waits for the agent to confirm', async () => {
    vi.mocked(acpStopSubagent).mockResolvedValue('sent')
    const { rerender } = render(<Chat toolCalls={[child('1'), child('2')]} />)
    const panel = openPanel('Agent 1')
    fireEvent.click(within(panel).getByRole('button', { name: 'Stop' }))
    expect(acpStopSubagent).toHaveBeenCalledWith('agent-1', 's1', 'child-1')
    const pending = within(panel).getByRole('button', { name: 'Stopping' })
    expect(pending).toBeDisabled()
    await act(async () => {})
    expect(within(panel).getByRole('button', { name: 'Stopping' })).toBeDisabled()

    rerender(
      <Chat
        toolCalls={[
          child('1', { state: endedState('cancelled'), caps: { ...STOPPABLE, stop: null } }),
          child('2')
        ]}
      />
    )
    const stopped = screen.getByTestId('subagent-panel')
    expect(within(stopped).queryByRole('button', { name: /^Stop/ })).toBeNull()
    expect(stopped).toHaveTextContent('Stopped')
  })

  it('stops from a tray row without asking, shows Stopping, and frees the row after 15s', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      vi.mocked(acpStopSubagent).mockResolvedValue('sent')
      render(<Chat toolCalls={[child('1'), child('2', { caps: { stop: null } })]} />)
      expandTray()
      // Only the row whose agent lets Troupe stop it has the button; the other keeps an empty slot.
      expect(screen.getAllByRole('button', { name: /^Stop / })).toHaveLength(1)
      fireEvent.click(screen.getByRole('button', { name: 'Stop Agent 1' }))
      expect(screen.queryByRole('alertdialog')).toBeNull()
      expect(acpStopSubagent).toHaveBeenCalledWith('agent-1', 's1', 'child-1')
      const pending = screen.getByRole('button', { name: 'Stop Agent 1' })
      expect(pending).toBeDisabled()
      expect(
        within(screen.getByRole('button', { name: /^Agent 1/ })).getByText('Stopping')
      ).toBeVisible()
      await act(async () => {
        vi.advanceTimersByTime(15_000)
      })
      expect(screen.getByRole('button', { name: 'Stop Agent 1' })).toBeEnabled()
    } finally {
      vi.useRealTimers()
    }
  })

  it('shows a tray Stop only while the subagent runs and the agent offers it', () => {
    render(
      <Chat
        toolCalls={[
          child('1'),
          child('2', { caps: { stop: null } }),
          child('3', { state: endedState('completed') })
        ]}
      />
    )
    expandTray()
    expect(screen.getAllByRole('button', { name: /^Stop / })).toHaveLength(1)
    expect(screen.getByRole('button', { name: 'Stop Agent 1' })).toBeInTheDocument()
  })

  it('surfaces a refused stop from a tray row as a toast and frees the button', async () => {
    vi.mocked(acpStopSubagent).mockRejectedValue(new Error('No stop for you'))
    render(<Chat toolCalls={[child('1')]} />)
    expandTray()
    fireEvent.click(screen.getByRole('button', { name: 'Stop Agent 1' }))
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("Couldn't stop the subagent", {
        description: 'No stop for you'
      })
    )
    expect(screen.getByRole('button', { name: 'Stop Agent 1' })).toBeEnabled()
  })

  it('shows no Stop when the agent offers none or the subagent ended', () => {
    render(
      <Chat
        toolCalls={[
          child('1', { caps: { stop: null } }),
          child('2', { state: endedState('completed') })
        ]}
      />
    )
    expect(within(openPanel('Agent 1')).queryByRole('button', { name: 'Stop' })).toBeNull()
  })

  it('surfaces a refused stop as a toast and frees the button', async () => {
    vi.mocked(acpStopSubagent).mockRejectedValue(
      new Error('The agent does not let Troupe stop this subagent')
    )
    render(<Chat toolCalls={[child('1')]} />)
    const panel = openPanel('Agent 1')
    fireEvent.click(within(panel).getByRole('button', { name: 'Stop' }))
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith("Couldn't stop the subagent", {
        description: 'The agent does not let Troupe stop this subagent'
      })
    )
    expect(within(panel).getByRole('button', { name: 'Stop' })).toBeEnabled()
    expect(logFrontendError).toHaveBeenCalledWith(
      expect.objectContaining({ level: 'warn', source: 'chat.subagentStop' })
    )
  })

  it('asks on the phone before it stops a row, and only that row', async () => {
    mobileRef.current = true
    vi.mocked(acpStopSubagent).mockResolvedValue('sent')
    render(<Chat toolCalls={[child('1'), child('2', { caps: { stop: null } })]} />)
    fireEvent.click(header())
    const sheet = screen.getByRole('dialog', { name: '2 working' })
    expect(within(sheet).queryByRole('button', { name: 'Stop Agent 2' })).toBeNull()

    fireEvent.click(within(sheet).getByRole('button', { name: 'Stop Agent 1' }))
    const confirm = await screen.findByRole('alertdialog', { name: 'Stop agent?' })
    expect(confirm).toHaveTextContent('Its work so far is kept.')
    // Its shadow is the popover edge and the menu elevation token, not a raw rgb literal.
    expect(confirm.className).toContain('var(--elevation-menu)')
    expect(confirm.className).not.toMatch(/rgb\(/)
    fireEvent.click(within(confirm).getByRole('button', { name: 'Cancel' }))
    expect(acpStopSubagent).not.toHaveBeenCalled()

    fireEvent.click(within(sheet).getByRole('button', { name: 'Stop Agent 1' }))
    fireEvent.click(
      within(await screen.findByRole('alertdialog')).getByRole('button', { name: 'Stop' })
    )
    expect(acpStopSubagent).toHaveBeenCalledWith('agent-1', 's1', 'child-1')
    expect(screen.getByRole('dialog', { name: '2 working' })).toBeInTheDocument()
  })
})
