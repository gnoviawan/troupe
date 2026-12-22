import type { SubagentCaps } from '@shared/types/subagent'
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { acpStopSubagent, type ToolCall } from '@/lib/acp-api'
import {
  endedState,
  orchestratedSubagentRecord,
  type SubagentRecordOverrides,
  subagentToolCall
} from '@/lib/test-utils/subagent'
import { useAcpStore } from '@/stores/acp-store'
import type { ChatMessage } from '@/stores/acp-store/types'
import { useOverlayStackStore } from '@/stores/overlay-stack-store'
import { AgentsTray } from './AgentsTray'
import { SubagentSurfaceProvider } from './SubagentSurface'

/*
 * The subagent detail in the chat column's place (Wonder "S11" to "S14", "M1"):
 * open and back, the focus and the scroll the chat keeps, Previous and Next,
 * the Stop gate, reduced motion and the strings.
 */

const reducedRef = vi.hoisted(() => ({ current: true }))
vi.mock('@/hooks/use-mobile-web-shell', () => ({ useMobileWebShell: () => false }))
vi.mock('framer-motion', async () => {
  const actual = await vi.importActual<typeof import('framer-motion')>('framer-motion')
  return { ...actual, useReducedMotion: () => reducedRef.current }
})
vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))
vi.mock('sonner', () => ({ toast: { error: vi.fn() } }))
vi.mock('@/lib/acp-api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/acp-api')>()),
  acpStopSubagent: vi.fn()
}))
vi.mock('./chat-agent-prose', () => ({
  AgentProse: ({ text }: { text: string }) => <div data-testid="agent-prose">{text}</div>
}))
vi.mock('./ChatMessage', () => ({
  AgentProse: ({ text }: { text: string }) => <div data-testid="agent-prose">{text}</div>,
  ChatMessage: ({ message }: { message: ChatMessage }) => (
    <div>{message.blocks.map((block) => block.text ?? '').join('')}</div>
  )
}))

const SESSION = 's1'
const user: ChatMessage = {
  id: 'u1',
  role: 'user',
  blocks: [{ type: 'text', text: 'Port the composer fold' }],
  streaming: false,
  timestamp: 1_000,
  seq: 1
}
const STOPPABLE: Partial<SubagentCaps> = { stop: 'session-cancel', liveProgress: true }

let seq = 10
function dispatch(
  id: string,
  record: SubagentRecordOverrides = {},
  call: Partial<ToolCall> = {}
): ToolCall {
  seq += 1
  return subagentToolCall(
    { title: id, startedAt: Date.now() - 5_000, ...record },
    { toolCallId: id, seq, timestamp: 1_200, ...call }
  )
}

function Chat({ toolCalls }: { toolCalls: ToolCall[] }): React.JSX.Element {
  return (
    <TooltipProvider>
      <SubagentSurfaceProvider
        sessionId={SESSION}
        agentId="agent-1"
        toolCalls={toolCalls}
        messages={[user]}
        turnActive
        filePathContext={undefined}
        isVisible
      >
        <div data-testid="chat">
          <div data-testid="scroller" style={{ overflow: 'auto', height: 100 }}>
            <p data-testid="transcript">Port the composer fold</p>
          </div>
          <textarea aria-label="Composer" />
          <AgentsTray sessionId={SESSION} turnActive isVisible />
        </div>
      </SubagentSurfaceProvider>
    </TooltipProvider>
  )
}

function renderChat(toolCalls: ToolCall[]) {
  useAcpStore.setState((s) => ({
    toolCalls: { ...s.toolCalls, [SESSION]: toolCalls },
    sessions: {
      ...s.sessions,
      [SESSION]: { id: SESSION, title: 'Composer V3 cleanup' } as never
    }
  }))
  return render(<Chat toolCalls={toolCalls} />)
}

const panel = () => screen.getByTestId('subagent-panel')
const trayHeader = () => document.querySelector<HTMLElement>('[data-agents-tray-header]')!
const chat = () => document.querySelector<HTMLElement>('[data-subagent-chat]')!
const detail = () => document.querySelector<HTMLElement>('[data-subagent-detail]')
const back = () => within(panel()).getByRole('button', { name: 'Back' })

function row(name: RegExp): HTMLElement {
  if (trayHeader().getAttribute('aria-expanded') !== 'true') fireEvent.click(trayHeader())
  return screen.getByRole('button', { name, hidden: true })
}

const THREE = () => [
  dispatch('a', { title: 'Audit auth flow' }),
  dispatch('b', { title: 'Fix session tests' }),
  dispatch('c', { title: 'Lint the renderer' })
]

describe('the subagent detail takes the chat column', () => {
  beforeEach(() => {
    reducedRef.current = true
    seq = 10
    useOverlayStackStore.setState({ stack: [] })
  })
  afterEach(async () => {
    cleanup()
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)))
    useAcpStore.setState({ toolCalls: {}, sessions: {} })
    vi.restoreAllMocks()
  })

  it('opens in place of the chat, hides the composer and puts focus on Back', () => {
    renderChat(THREE())
    fireEvent.click(row(/^Fix session tests/))

    expect(within(panel()).getByRole('heading', { name: 'Fix session tests' })).toBeVisible()
    // The chat is still mounted, but out of reach for the pointer, the keyboard and a screen reader.
    expect(screen.getByTestId('transcript')).toBeInTheDocument()
    expect(chat()).toHaveAttribute('inert')
    expect(chat()).toHaveAttribute('aria-hidden', 'true')
    expect(screen.queryByRole('textbox', { name: 'Composer' })).toBeNull()
    // The footer stands where the composer was.
    expect(panel()).toHaveTextContent("You can't message it.")
    expect(document.activeElement).toBe(back())
    // The tray stays open under the detail: Back lands on the same tray.
    expect(trayHeader()).toHaveAttribute('aria-expanded', 'true')
  })

  it('names the chat and the subagent in the header, with no pager pill and no Close', () => {
    renderChat(THREE())
    fireEvent.click(row(/^Fix session tests/))
    const header = panel().querySelector('header')!
    expect(header).toHaveTextContent('Composer V3 cleanup/Fix session tests')
    expect(within(header).getByText('2 of 3 · ↑↓')).toBeVisible()
    expect(within(panel()).queryByRole('button', { name: 'Close' })).toBeNull()
    expect(panel()).not.toHaveTextContent('Subagent of this chat')
  })

  it('returns to the chat from Back, Back to chat and Esc, with focus on the row', () => {
    renderChat(THREE())
    for (const leave of [
      () => fireEvent.click(back()),
      () => fireEvent.click(within(panel()).getByRole('button', { name: 'Back to chat' })),
      () => fireEvent.keyDown(panel(), { key: 'Escape' })
    ]) {
      fireEvent.click(row(/^Fix session tests/))
      expect(screen.getByTestId('subagent-panel')).toBeInTheDocument()
      leave()
      expect(screen.queryByTestId('subagent-panel')).toBeNull()
      expect(chat()).not.toHaveAttribute('inert')
      expect(document.activeElement).toBe(row(/^Fix session tests/))
    }
  })

  it('puts focus on the tray header when the row is gone', async () => {
    renderChat(THREE())
    fireEvent.click(row(/^Fix session tests/))
    // The tray is collapsed under the detail, so its rows unmount.
    fireEvent.click(trayHeader())
    await waitFor(() => expect(document.querySelector('[data-subagent-row]')).toBeNull())
    fireEvent.click(back())
    expect(document.activeElement).toBe(trayHeader())
  })

  it('keeps the chat mounted: its scroll and its draft are as they were on Back', () => {
    renderChat(THREE())
    const scroller = screen.getByTestId('scroller')
    scroller.scrollTop = 140
    const draft = screen.getByRole<HTMLTextAreaElement>('textbox', { name: 'Composer' })
    fireEvent.change(draft, { target: { value: 'half typed' } })

    fireEvent.click(row(/^Fix session tests/))
    fireEvent.click(back())

    expect(screen.getByTestId('scroller')).toBe(scroller)
    expect(scroller.scrollTop).toBe(140)
    expect(screen.getByRole('textbox', { name: 'Composer' })).toBe(draft)
    expect(draft.value).toBe('half typed')
  })

  it('does not nest a second detail: Back from the only one closes', () => {
    renderChat([dispatch('a', { title: 'Audit auth flow' })])
    fireEvent.click(row(/^Audit auth flow/))
    expect(within(panel()).queryByText(/of 1/)).toBeNull()
    fireEvent.click(back())
    expect(screen.queryByTestId('subagent-panel')).toBeNull()
  })
})

describe('Previous and Next across the tray', () => {
  beforeEach(() => {
    reducedRef.current = true
    seq = 10
    useOverlayStackStore.setState({ stack: [] })
  })
  afterEach(async () => {
    cleanup()
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)))
    useAcpStore.setState({ toolCalls: {}, sessions: {} })
  })

  it('steps through every row as one set with ↑ and ↓, keeping the header frame', () => {
    renderChat(THREE())
    fireEvent.click(row(/^Audit auth flow/))
    const frame = back()
    expect(panel()).toHaveTextContent('1 of 3 · ↑↓')

    fireEvent.keyDown(frame, { key: 'ArrowUp' })
    expect(panel()).toHaveTextContent('1 of 3 · ↑↓')
    fireEvent.keyDown(frame, { key: 'ArrowDown' })
    expect(within(panel()).getByRole('heading', { name: 'Fix session tests' })).toBeVisible()
    expect(panel()).toHaveTextContent('2 of 3 · ↑↓')
    fireEvent.keyDown(frame, { key: 'ArrowDown' })
    expect(within(panel()).getByRole('heading', { name: 'Lint the renderer' })).toBeVisible()
    fireEvent.keyDown(frame, { key: 'ArrowDown' })
    expect(panel()).toHaveTextContent('3 of 3 · ↑↓')
    fireEvent.keyDown(frame, { key: 'ArrowUp' })
    expect(within(panel()).getByRole('heading', { name: 'Fix session tests' })).toBeVisible()
    // The frame (Back, the footer) is the same element throughout.
    expect(back()).toBe(frame)
    expect(panel()).toBeInTheDocument()
  })

  it('leaves the arrows to the scrolling body', () => {
    renderChat(THREE())
    fireEvent.click(row(/^Audit auth flow/))
    const body = panel().querySelector('[data-subagent-panel-body]')!
    fireEvent.keyDown(body, { key: 'ArrowDown' })
    expect(panel()).toHaveTextContent('1 of 3 · ↑↓')
  })

  it('returns to the row of the subagent it ended on', () => {
    renderChat(THREE())
    fireEvent.click(row(/^Audit auth flow/))
    fireEvent.keyDown(back(), { key: 'ArrowDown' })
    fireEvent.click(back())
    expect(document.activeElement).toBe(row(/^Fix session tests/))
  })
})

describe('Stop in the detail', () => {
  beforeEach(() => {
    reducedRef.current = true
    seq = 10
    useOverlayStackStore.setState({ stack: [] })
    vi.mocked(acpStopSubagent).mockReset()
  })
  afterEach(async () => {
    cleanup()
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)))
    useAcpStore.setState({ toolCalls: {}, sessions: {} })
  })

  it('shows Stop only for a running subagent the agent lets Troupe stop', async () => {
    vi.mocked(acpStopSubagent).mockResolvedValue('sent')
    renderChat([
      dispatch('stoppable', { title: 'Stoppable', id: 'rec-1' as never, caps: STOPPABLE }),
      dispatch('plain', { title: 'Plain', caps: { stop: null } }),
      dispatch('ended', { title: 'Ended', caps: STOPPABLE, state: endedState() })
    ])
    fireEvent.click(row(/^Stoppable/))
    fireEvent.click(within(panel()).getByRole('button', { name: 'Stop' }))
    expect(acpStopSubagent).toHaveBeenCalledWith('agent-1', 's1', 'rec-1')
    expect(within(panel()).getByRole('button', { name: 'Stopping' })).toBeDisabled()

    fireEvent.keyDown(back(), { key: 'ArrowDown' })
    expect(within(panel()).getByRole('heading', { name: 'Plain' })).toBeVisible()
    expect(within(panel()).queryByRole('button', { name: /Stop/ })).toBeNull()
    fireEvent.keyDown(back(), { key: 'ArrowDown' })
    expect(within(panel()).getByRole('heading', { name: 'Ended' })).toBeVisible()
    expect(within(panel()).queryByRole('button', { name: /Stop/ })).toBeNull()
  })

  it('has no Stop all, no message box and no way to kill a command', () => {
    renderChat([dispatch('stoppable', { title: 'Stoppable', caps: STOPPABLE })])
    fireEvent.click(row(/^Stoppable/))
    expect(within(panel()).queryByRole('button', { name: /Stop all/i })).toBeNull()
    expect(within(panel()).queryByRole('textbox')).toBeNull()
    expect(within(panel()).queryByRole('button', { name: /kill/i })).toBeNull()
  })
})

describe('the strings of the detail', () => {
  beforeEach(() => {
    reducedRef.current = true
    seq = 10
    useOverlayStackStore.setState({ stack: [] })
  })
  afterEach(async () => {
    cleanup()
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)))
    useAcpStore.setState({ toolCalls: {}, sessions: {} })
    vi.restoreAllMocks()
  })

  const FOOTER = "You can't message it."
  const REPORTS = 'It reports back to this chat when it finishes.'

  it('says where a running subagent reports, and only then', () => {
    renderChat([
      dispatch('run', { title: 'Running' }),
      dispatch('bg', { title: 'Background', background: true }),
      dispatch('orch', {
        ...orchestratedSubagentRecord({ title: 'Orchestrated' }),
        id: 'orch' as never
      } as never),
      dispatch('done', { title: 'Done one', state: endedState() })
    ])
    fireEvent.click(row(/^Running/))
    expect(panel()).toHaveTextContent(`${FOOTER} ${REPORTS}`)
    expect(within(panel()).getByRole('button', { name: 'Back to chat' })).toBeVisible()

    fireEvent.keyDown(back(), { key: 'ArrowDown' })
    expect(within(panel()).getByRole('heading', { name: 'Background' })).toBeVisible()
    expect(panel()).toHaveTextContent(FOOTER)
    expect(panel()).not.toHaveTextContent(REPORTS)

    fireEvent.keyDown(back(), { key: 'ArrowDown' })
    expect(within(panel()).getByRole('heading', { name: 'Orchestrated' })).toBeVisible()
    expect(panel()).toHaveTextContent(REPORTS)

    fireEvent.keyDown(back(), { key: 'ArrowDown' })
    expect(within(panel()).getByRole('heading', { name: 'Done one' })).toBeVisible()
    expect(panel()).toHaveTextContent(FOOTER)
    expect(panel()).not.toHaveTextContent(REPORTS)
  })

  it('keeps the missing-data lines and the workspace line verbatim', () => {
    renderChat([
      dispatch('final', {
        title: 'Final only',
        caps: { transcript: 'final' },
        state: endedState()
      }),
      dispatch('none', {
        title: 'No transcript',
        caps: { transcript: 'none' },
        state: endedState()
      }),
      dispatch('empty', { title: 'Empty', state: endedState() })
    ])
    fireEvent.click(row(/^Final only/))
    expect(panel()).toHaveTextContent('The agent did not share the task it gave this subagent.')
    expect(panel()).toHaveTextContent(
      "The agent reports only this subagent's result, not its steps."
    )
    expect(panel()).toHaveTextContent("Runs in the chat's own folder.")
    fireEvent.keyDown(back(), { key: 'ArrowDown' })
    expect(panel()).toHaveTextContent("The agent doesn't report what this subagent does.")
    fireEvent.keyDown(back(), { key: 'ArrowDown' })
    expect(panel()).toHaveTextContent('The subagent returned no result.')
  })

  it('names an orchestrated run by its own agent where the steps are not reported', () => {
    renderChat([
      dispatch('orch', {
        ...orchestratedSubagentRecord({
          title: 'Orchestrated',
          state: endedState(),
          caps: { transcript: 'final' }
        }),
        id: 'orch' as never
      } as never)
    ])
    fireEvent.click(row(/^Orchestrated/))
    expect(panel()).toHaveTextContent("Codex reports only this subagent's result, not its steps.")
  })

  it('offers "Show full prompt" and "Show less" for a prompt that overflows its clamp', () => {
    vi.spyOn(HTMLElement.prototype, 'scrollHeight', 'get').mockReturnValue(160)
    vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(72)
    renderChat([dispatch('a', { title: 'Audit auth flow', prompt: 'Find the auth race.' })])
    fireEvent.click(row(/^Audit auth flow/))
    fireEvent.click(within(panel()).getByRole('button', { name: 'Show full prompt' }))
    expect(within(panel()).getByRole('button', { name: 'Show less' })).toBeVisible()
  })

  it('shows the agent, the status and the numbers on one line, each only when present', () => {
    renderChat([
      dispatch('full', {
        title: 'Full',
        role: 'Explore',
        model: 'claude-sonnet-4.5',
        usage: { toolUses: 9, totalTokens: 21_700 },
        state: endedState()
      }),
      dispatch('bare', { title: 'Bare', state: { activity: 'idle', end: { reason: 'failed' } } })
    ])
    fireEvent.click(row(/^Full/))
    expect(panel().querySelector('[data-subagent-status]')).toHaveTextContent('Done')
    expect(panel()).toHaveTextContent('Explore · claude-sonnet-4.5 · 9 tools · 21.7k tok')
    fireEvent.keyDown(back(), { key: 'ArrowDown' })
    expect(panel().querySelector('[data-subagent-status]')).toHaveTextContent('Failed')
    expect(panel()).not.toHaveTextContent('tools')
    expect(panel()).not.toHaveTextContent('tok')
  })

  it('puts a failure in an error card and a result in a result card', () => {
    renderChat([
      dispatch(
        'bad',
        {
          title: 'Bad',
          state: { activity: 'idle', end: { reason: 'failed', error: 'the agent process exited' } }
        },
        { status: 'failed' }
      ),
      dispatch(
        'good',
        { title: 'Good', state: endedState() },
        { status: 'completed', rawOutput: { text: 'Safe to delete.' } }
      )
    ])
    fireEvent.click(row(/^Bad/))
    expect(panel().querySelector('[data-subagent-error]')).toHaveTextContent(
      'the agent process exited'
    )
    expect(panel().querySelector('[data-subagent-result]')).toBeNull()
    fireEvent.keyDown(back(), { key: 'ArrowDown' })
    expect(panel().querySelector('[data-subagent-result]')).toHaveTextContent('Safe to delete.')
    expect(panel().querySelector('[data-subagent-error]')).toBeNull()
    expect(within(panel()).getByRole('heading', { name: 'Result' })).toBeVisible()
  })
})

describe('motion of the detail', () => {
  const rect = DOMRect.fromRect({ x: 40, y: 80, width: 32, height: 32 })
  beforeEach(() => {
    seq = 10
    useOverlayStackStore.setState({ stack: [] })
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockReturnValue(rect)
  })
  afterEach(async () => {
    cleanup()
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)))
    useAcpStore.setState({ toolCalls: {}, sessions: {} })
    vi.restoreAllMocks()
    reducedRef.current = true
  })

  it('brings the detail in from 12px to the right while the chat leaves 8px to the left', async () => {
    reducedRef.current = false
    renderChat(THREE())
    fireEvent.click(row(/^Fix session tests/), { detail: 1 })
    expect(detail()?.style.opacity).toBe('0')
    expect(detail()?.style.transform).toContain('translateX(12px)')
    await waitFor(() => expect(chat().style.opacity).toBe('0'))
    expect(chat().style.transform).toContain('translateX(-8px)')
    await waitFor(() => expect(detail()?.style.opacity).toBe('1'))
  })

  it('mirrors it on Back: the detail leaves, the chat returns, and the detail goes once it is out', async () => {
    reducedRef.current = false
    renderChat(THREE())
    fireEvent.click(row(/^Fix session tests/), { detail: 1 })
    await waitFor(() => expect(detail()?.style.opacity).toBe('1'))
    fireEvent.click(back(), { detail: 1 })
    // It is still on screen for its 150ms, but out of reach.
    expect(detail()).toHaveAttribute('inert')
    expect(chat()).not.toHaveAttribute('inert')
    await waitFor(() => expect(detail()).toBeNull())
    await waitFor(() => expect(chat().style.opacity).toBe('1'))
  })

  it('flies the avatar from the clicked row to the header and back', async () => {
    reducedRef.current = false
    renderChat(THREE())
    fireEvent.click(row(/^Fix session tests/), { detail: 1 })
    expect(document.body.querySelector('[data-subagent-ghost]')).not.toBeNull()
    // The header icon stays out of sight until the avatar lands on it.
    expect(panel().querySelector('[data-subagent-header-icon]')).toHaveClass('opacity-0')
    await waitFor(() => expect(document.body.querySelector('[data-subagent-ghost]')).toBeNull())
    expect(panel().querySelector('[data-subagent-header-icon]')).not.toHaveClass('opacity-0')

    fireEvent.click(back(), { detail: 1 })
    expect(document.body.querySelector('[data-subagent-ghost]')).not.toBeNull()
    await waitFor(() => expect(document.body.querySelector('[data-subagent-ghost]')).toBeNull())
  })

  it.each([
    ['ArrowDown', 'Lint the renderer', 'translateY(8px)'],
    ['ArrowUp', 'Audit auth flow', 'translateY(-8px)']
  ])('slides the new subagent in 8px the way it steps (%s)', (key, title, offset) => {
    reducedRef.current = false
    renderChat(THREE())
    fireEvent.click(row(/^Fix session tests/), { detail: 0 })
    fireEvent.keyDown(back(), { key })
    const entering = within(panel()).getByRole('heading', { name: title })
    expect(entering.style.transform).toContain(offset)
    expect(entering.style.opacity).toBe('0')
  })

  it('is instant under reduced motion: no slide, no flight, gone at once', () => {
    reducedRef.current = true
    renderChat(THREE())
    fireEvent.click(row(/^Fix session tests/), { detail: 1 })
    expect(detail()?.style.transform ?? '').not.toContain('translateX')
    expect(document.body.querySelector('[data-subagent-ghost]')).toBeNull()
    fireEvent.keyDown(back(), { key: 'ArrowDown' })
    for (const heading of within(panel()).getAllByRole('heading', { name: 'Lint the renderer' })) {
      expect(heading.style.transform ?? '').not.toContain('translateY')
    }
    fireEvent.click(back(), { detail: 1 })
    expect(screen.queryByTestId('subagent-panel')).toBeNull()
    expect(document.body.querySelector('[data-subagent-ghost]')).toBeNull()
  })

  it('opens from the keyboard without a flight', () => {
    reducedRef.current = false
    renderChat(THREE())
    // A keyboard click has detail 0: no avatar to fly from.
    fireEvent.click(row(/^Fix session tests/), { detail: 0 })
    expect(document.body.querySelector('[data-subagent-ghost]')).toBeNull()
  })

  it('closes with no flight when the subagent leaves the chat under it', () => {
    reducedRef.current = true
    const view = renderChat(THREE())
    fireEvent.click(row(/^Fix session tests/), { detail: 1 })
    useAcpStore.setState({ toolCalls: { [SESSION]: [] } })
    view.rerender(<Chat toolCalls={[]} />)
    expect(screen.queryByTestId('subagent-panel')).toBeNull()
    expect(document.body.querySelector('[data-subagent-ghost]')).toBeNull()
  })
})
