import {
  act,
  cleanup,
  fireEvent,
  render,
  renderHook,
  screen,
  waitFor,
  within
} from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import type { BackgroundCommand, ToolCall } from '@/lib/acp-api'
import {
  endedState,
  type SubagentRecordOverrides,
  subagentToolCall
} from '@/lib/test-utils/subagent'
import { useAcpStore } from '@/stores/acp-store'
import type { AcpSession, ChatMessage } from '@/stores/acp-store/types'
import { useOverlayStackStore } from '@/stores/overlay-stack-store'
import { useToolCallRevealStore } from '@/stores/tool-call-reveal-store'
import { AgentsTray } from './AgentsTray'
import { subagentRowDetail, subagentUsageParts } from './agents-tray-parts'
import { SubagentSurfaceProvider } from './SubagentSurface'
import { useThrottledValue } from './TrayRow'
import { agentsTraySummary, useAgentsTray } from './use-agents-tray'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))

const mobileRef = vi.hoisted(() => ({ current: false }))
const reducedRef = vi.hoisted(() => ({ current: true }))
vi.mock('@/hooks/use-mobile-web-shell', () => ({ useMobileWebShell: () => mobileRef.current }))
vi.mock('framer-motion', async () => {
  const actual = await vi.importActual<typeof import('framer-motion')>('framer-motion')
  return { ...actual, useReducedMotion: () => reducedRef.current }
})

const user: ChatMessage = {
  id: 'u1',
  role: 'user',
  blocks: [],
  streaming: false,
  timestamp: 1,
  seq: 1
}

type Kind = 'running' | 'waiting' | 'done' | 'failed' | 'stopped'

/** A subagent dispatch in the state the host reports it. */
function sub(id: string, kind: Kind = 'running', record: SubagentRecordOverrides = {}): ToolCall {
  const state =
    kind === 'done'
      ? endedState('completed')
      : kind === 'failed'
        ? ({ activity: 'idle', end: { reason: 'failed', error: 'It broke' } } as const)
        : kind === 'stopped'
          ? endedState('cancelled')
          : kind === 'waiting'
            ? ({ activity: 'requires_action' } as const)
            : ({ activity: 'running' } as const)
  const settled = kind === 'done' || kind === 'failed' || kind === 'stopped'
  return subagentToolCall(
    { title: `Agent ${id}`, background: true, state, caps: { liveProgress: true }, ...record },
    { toolCallId: id, seq: 2, timestamp: Date.now(), status: settled ? 'completed' : 'in_progress' }
  )
}

const dev: BackgroundCommand = {
  toolCallId: 'exec-dev',
  title: 'Start the dev server',
  command: 'bun run dev',
  startedAtMs: Date.now() - 5_000,
  state: 'running'
}
const typecheck: BackgroundCommand = {
  toolCallId: 'exec-tc',
  title: 'Typecheck the renderer',
  command: 'bun run typecheck',
  startedAtMs: Date.now() - 9_000,
  state: 'ended',
  endedAtMs: Date.now() - 1_000
}

function seed(toolCalls: ToolCall[], commands: BackgroundCommand[] = []): void {
  useAcpStore.setState({
    messages: { s1: [user] },
    toolCalls: { s1: toolCalls },
    sessions: {
      s1: {
        id: 's1',
        agentId: 'agent-1',
        status: 'active',
        backgroundCommands: { agentId: 'agent-1', revision: 1, commands }
      } as unknown as AcpSession
    }
  })
}

function Tray({ toolCalls, turnActive = true }: { toolCalls: ToolCall[]; turnActive?: boolean }) {
  return (
    <TooltipProvider>
      <SubagentSurfaceProvider
        sessionId="s1"
        agentId="agent-1"
        toolCalls={toolCalls}
        messages={[user]}
        turnActive={turnActive}
        filePathContext={undefined}
        isVisible
      >
        <AgentsTray sessionId="s1" turnActive={turnActive} isVisible />
      </SubagentSurfaceProvider>
    </TooltipProvider>
  )
}

function renderTray(toolCalls: ToolCall[], commands: BackgroundCommand[] = []) {
  seed(toolCalls, commands)
  return render(<Tray toolCalls={toolCalls} />)
}

const header = () => document.querySelector<HTMLElement>('[data-agents-tray-header]')!
const rows = () => document.querySelectorAll('[data-subagent-row]')

describe('AgentsTray', () => {
  beforeEach(() => {
    mobileRef.current = false
    reducedRef.current = true
    useOverlayStackStore.setState({ stack: [] })
    useToolCallRevealStore.setState({ target: null })
  })
  afterEach(async () => {
    cleanup()
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)))
    useAcpStore.setState({ messages: {}, toolCalls: {}, sessions: {} })
  })

  it('renders nothing while the chat has no subagent and no command', () => {
    renderTray([])
    expect(document.querySelector('[data-agents-tray]')).toBeNull()
    expect(header()).toBeNull()
  })

  it.each([
    [
      'subagents only',
      [sub('a'), sub('b'), sub('c', 'waiting'), sub('d', 'done'), sub('e', 'failed')],
      [],
      '3 working · 1 done · 1 failed'
    ],
    [
      'subagents and commands',
      [sub('a'), sub('b'), sub('c')],
      [dev, { ...dev, toolCallId: 'exec-2' }],
      '3 agents working · 2 commands running'
    ],
    ['commands only', [], [dev, { ...dev, toolCallId: 'exec-2' }], '2 commands running'],
    [
      'all settled',
      [sub('a', 'done'), sub('b', 'done'), sub('c', 'done'), sub('d', 'done'), sub('e', 'stopped')],
      [],
      '4 done · 1 stopped'
    ]
  ])('says the count words for %s', (_name, toolCalls, commands, summary) => {
    renderTray(toolCalls, commands)
    expect(header()).toHaveAccessibleName(summary)
    expect(document.querySelector('[data-agents-tray]')).toBeInTheDocument()
  })

  it('is a collapsed 32px toggle: aria-expanded, aria-controls, Enter and Space', () => {
    renderTray([sub('a'), sub('b')])
    expect(header()).toHaveClass('h-8')
    expect(header()).toHaveAttribute('aria-expanded', 'false')
    const controlled = document.getElementById(header().getAttribute('aria-controls')!)!
    expect(controlled).toHaveAttribute('aria-hidden', 'true')
    expect(controlled).toHaveAttribute('inert')

    fireEvent.click(header())
    expect(header()).toHaveAttribute('aria-expanded', 'true')
    expect(controlled).not.toHaveAttribute('aria-hidden')
    expect(controlled).not.toHaveAttribute('inert')
    expect(rows()).toHaveLength(2)
    expect(screen.getByText('Click a row to open it')).toBeInTheDocument()

    // A button toggles on Enter and Space through its click; the header is a real button.
    expect(header().tagName).toBe('BUTTON')
    expect(header()).toHaveAttribute('type', 'button')
  })

  it('collapses on Escape and puts focus back on the header', () => {
    renderTray([sub('a')])
    fireEvent.click(header())
    const row = document.querySelector<HTMLElement>('[data-subagent-row]')!
    row.focus()
    fireEvent.keyDown(row, { key: 'Escape' })
    expect(header()).toHaveAttribute('aria-expanded', 'false')
    expect(header()).toHaveFocus()
  })

  it('names Subagents and Background only when both sections exist', () => {
    const both = renderTray([sub('a')], [dev])
    fireEvent.click(header())
    expect(screen.getByText('Subagents')).toBeInTheDocument()
    expect(screen.getByText('Background')).toBeInTheDocument()
    expect(
      screen.getByText('· The agent gets each result when the command ends.')
    ).toBeInTheDocument()
    both.unmount()

    const agentsOnly = renderTray([sub('a')])
    fireEvent.click(header())
    expect(screen.queryByText('Subagents')).toBeNull()
    expect(screen.queryByText('Background')).toBeNull()
    agentsOnly.unmount()

    renderTray([], [dev])
    fireEvent.click(header())
    expect(screen.queryByText('Subagents')).toBeNull()
    expect(screen.queryByText('Background')).toBeNull()
    expect(
      screen.getByText('The agent gets each result when the command ends.')
    ).toBeInTheDocument()
  })

  it('stacks at most three agent icons, then "+N", then the terminal glyph for commands', () => {
    renderTray([sub('a'), sub('b'), sub('c'), sub('d'), sub('e')], [dev])
    const stack = document.querySelector('[data-avatar-stack]')!
    const avatars = stack.querySelectorAll('[data-stack-avatar]')
    // Three agents and the terminal; the +N chip is not an avatar.
    expect(avatars).toHaveLength(4)
    expect(stack).toHaveTextContent('+2')
    expect(avatars[3]!.querySelector('[data-termul-icon="TerminalSquare"]')).not.toBeNull()
  })

  it('settles: a muted summary, dimmed avatars, no spinner', () => {
    const live = renderTray([sub('a'), sub('b', 'done')])
    expect(header().querySelector('.tm-comet')).not.toBeNull()
    expect(document.querySelector('[data-avatar-stack]')).toHaveAttribute(
      'data-avatar-stack',
      'live'
    )
    live.unmount()

    renderTray([sub('a', 'done'), sub('b', 'failed')])
    expect(header().querySelector('.tm-comet')).toBeNull()
    expect(document.querySelector('[data-avatar-stack]')).toHaveAttribute(
      'data-avatar-stack',
      'settled'
    )
    expect(document.querySelector('[data-agents-tray]')).toHaveAttribute(
      'data-agents-tray',
      'settled'
    )
    expect(within(header()).getByText('1 done · 1 failed').parentElement).toHaveClass(
      'text-muted-foreground'
    )
  })

  it('shows each state: Needs input, Failed with its error, the result of a done row', () => {
    renderTray([
      sub('wait', 'waiting', { title: 'Ask the user' }),
      sub('fail', 'failed', { title: 'Lint' }),
      {
        ...sub('ok', 'done', { title: 'Find code', background: false }),
        rawOutput: { text: 'Found it.\nMore.' }
      }
    ])
    fireEvent.click(header())
    const byTitle = (title: string) => screen.getByRole('button', { name: new RegExp(`^${title}`) })
    expect(byTitle('Ask the user')).toHaveTextContent('Needs input')
    expect(byTitle('Ask the user').querySelector('[data-status-mark="waiting"]')).not.toBeNull()
    expect(byTitle('Lint')).toHaveTextContent('Failed')
    expect(byTitle('Lint')).toHaveTextContent('· It broke')
    expect(byTitle('Find code')).toHaveTextContent('Found it.')
    expect(byTitle('Find code').querySelector('[data-status-mark="done"]')).not.toBeNull()
  })

  it('opens the subagent surface from a subagent row and leaves the tray as it was', () => {
    renderTray([sub('a', 'running', { title: 'Audit' })])
    fireEvent.click(header())
    fireEvent.click(screen.getByRole('button', { name: /^Audit/ }))
    expect(screen.getByTestId('subagent-panel')).toBeInTheDocument()
    // The detail takes the chat's place and the tray stays open under it, so Back
    // lands on the same tray with its row to focus.
    expect(header()).toHaveAttribute('aria-expanded', 'true')
  })

  it('collapses and asks the chat to reveal the card from a command row', () => {
    renderTray([], [dev])
    fireEvent.click(header())
    fireEvent.click(screen.getByRole('button', { name: /^Start the dev server/ }))
    expect(header()).toHaveAttribute('aria-expanded', 'false')
    expect(useToolCallRevealStore.getState().target).toMatchObject({
      sessionId: 's1',
      toolCallId: 'exec-dev'
    })
  })

  it('keeps an ended command in the list and out of the count words', () => {
    renderTray([sub('a')], [dev, typecheck])
    expect(header()).toHaveAccessibleName('1 agent working · 1 command running')
    fireEvent.click(header())
    expect(screen.getByRole('button', { name: /^Typecheck the renderer/ })).toHaveTextContent(
      'Ended'
    )
  })

  it('has a live region with the subagent counts and the running commands', () => {
    renderTray([sub('a'), sub('b', 'done')], [dev])
    expect(document.querySelector('[aria-live="polite"]')).toHaveTextContent(
      'Subagents: 1 working, 1 done. 1 command running in the background'
    )
  })

  it('collapses when its tab hides', () => {
    seed([sub('a')])
    const view = render(<Tray toolCalls={[sub('a')]} />)
    fireEvent.click(header())
    expect(header()).toHaveAttribute('aria-expanded', 'true')
    view.rerender(
      <TooltipProvider>
        <AgentsTray sessionId="s1" turnActive isVisible={false} />
      </TooltipProvider>
    )
    expect(header()).toHaveAttribute('aria-expanded', 'false')
  })

  describe('reduced motion', () => {
    it('is instant: no transform on anything it draws, and the spinner keeps turning', async () => {
      reducedRef.current = true
      renderTray([sub('a'), sub('b', 'done')], [dev])
      fireEvent.click(header())
      await waitFor(() => expect(rows().length).toBeGreaterThan(0))
      const tray = document.querySelector('[data-agents-tray]')!
      const transformed = [tray, ...tray.querySelectorAll<HTMLElement>('*')].filter(
        (el) => el.style.transform !== '' && el.style.transform !== 'none'
      )
      expect(transformed).toEqual([])
      // The disclosure swaps its chevron instead of turning it.
      expect(header().querySelector('[data-termul-icon="ChevronUp"]')).not.toBeNull()
      const spinner = header().querySelector<HTMLElement>('.tm-comet')!
      expect(spinner).toHaveAttribute('data-keep-spinning')
      expect(spinner.style.getPropertyValue('--tm-comet-play')).toBe('running')
    })
  })

  describe('animated', () => {
    it('rotates the chevron 180 degrees when it opens', async () => {
      reducedRef.current = false
      renderTray([sub('a')])
      fireEvent.click(header())
      await waitFor(() => {
        const chevron = header().querySelector<HTMLElement>('[data-termul-icon="ChevronDown"]')!
        expect(chevron.parentElement!.getAttribute('style')).toMatch(/rotate\(180deg\)/)
      })
    })
  })

  describe('on the phone', () => {
    beforeEach(() => {
      mobileRef.current = true
    })

    it('opens the existing bottom sheet with the same sections, titled with the summary', () => {
      renderTray([sub('a', 'running', { title: 'Audit' })], [dev])
      expect(header()).toHaveAttribute('aria-haspopup', 'dialog')
      fireEvent.click(header())
      const sheet = screen.getByRole('dialog', { name: '1 agent working · 1 command running' })
      expect(within(sheet).getByText('Subagents')).toBeInTheDocument()
      expect(within(sheet).getByText('Background')).toBeInTheDocument()
      expect(within(sheet).getByText('Audit')).toBeInTheDocument()
      expect(within(sheet).getByText('Start the dev server')).toBeInTheDocument()
      expect(
        within(sheet).getByText('The agent gets each result when the command ends.')
      ).toBeInTheDocument()
    })

    it('names the state of every row for a screen reader, since the mark is decoration', () => {
      renderTray([
        sub('a', 'running', { title: 'Audit' }),
        sub('b', 'done', { title: 'Review' }),
        sub('c', 'stopped', { title: 'Scan' }),
        sub('d', 'failed', { title: 'Build' })
      ])
      fireEvent.click(header())
      const sheet = screen.getByRole('dialog')
      expect(within(sheet).getByRole('button', { name: /^Audit.*Working/ })).toBeInTheDocument()
      expect(within(sheet).getByRole('button', { name: /^Review.*Done/ })).toBeInTheDocument()
      expect(within(sheet).getByRole('button', { name: /^Scan.*Stopped/ })).toBeInTheDocument()
      // A failed row already says "Failed" in its visible detail line, once.
      const failed = within(sheet).getByRole('button', { name: /^Build.*Failed/ })
      expect(failed.textContent?.match(/Failed/g)).toHaveLength(1)
    })

    it('closes the sheet before a command row reveals its card', () => {
      renderTray([], [dev])
      fireEvent.click(header())
      fireEvent.click(screen.getByRole('button', { name: /^Start the dev server/ }))
      expect(screen.queryByRole('dialog')).toBeNull()
      expect(useToolCallRevealStore.getState().target?.toolCallId).toBe('exec-dev')
    })
  })
})

describe('useThrottledValue', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.setSystemTime(10_000)
  })
  afterEach(() => {
    vi.useRealTimers()
  })

  it('shows the first change at once and holds the next for the window', () => {
    const { result, rerender } = renderHook(({ value }) => useThrottledValue(value, 500), {
      initialProps: { value: 'a' }
    })
    expect(result.current).toBe('a')

    rerender({ value: 'b' })
    expect(result.current).toBe('b')

    act(() => {
      vi.advanceTimersByTime(100)
    })
    rerender({ value: 'c' })
    expect(result.current).toBe('b')

    act(() => {
      vi.advanceTimersByTime(399)
    })
    expect(result.current).toBe('b')
    act(() => {
      vi.advanceTimersByTime(1)
    })
    expect(result.current).toBe('c')
  })

  it('skips the values in between and shows the newest one', () => {
    const { result, rerender } = renderHook(({ value }) => useThrottledValue(value, 500), {
      initialProps: { value: 'a' }
    })
    rerender({ value: 'b' })
    act(() => {
      vi.advanceTimersByTime(50)
    })
    rerender({ value: 'c' })
    act(() => {
      vi.advanceTimersByTime(50)
    })
    rerender({ value: 'd' })
    act(() => {
      vi.advanceTimersByTime(500)
    })
    expect(result.current).toBe('d')
  })

  it('shows a change after a quiet spell at once', () => {
    const { result, rerender } = renderHook(({ value }) => useThrottledValue(value, 500), {
      initialProps: { value: 'a' }
    })
    rerender({ value: 'b' })
    act(() => {
      vi.advanceTimersByTime(800)
    })
    rerender({ value: 'c' })
    expect(result.current).toBe('c')
  })
})

const latest = {
  toolCallId: 'c1',
  title: 'Edit',
  kind: 'edit',
  rawInput: { path: 'src/net/retry.ts' },
  status: 'in_progress',
  parentToolCallId: 'sub-1'
} as ToolCall

describe('subagentRowDetail', () => {
  const agent = { name: 'Codex', configId: 'acp-registry:codex-acp', agentId: 'agent-c' }

  it('names the work, not the child agent (its icon does), with the counts it reports', () => {
    const running = subagentToolCall(
      { model: 'gpt-5.5', agent, usage: { toolUses: 6, totalTokens: 37_847 } },
      { toolCallId: 'sub-1', status: 'in_progress' }
    )
    expect(subagentRowDetail(running, 'running', [latest])).toBe(
      'Editing retry.ts · 6 tools · 37.8k tok'
    )
    expect(subagentUsageParts(running, [latest])).toEqual(['6 tools', '37.8k tok'])
  })

  it('drops the progress and keeps the counts while a stop is pending', () => {
    const running = subagentToolCall(
      { agent, usage: { toolUses: 31, totalTokens: 102_400 } },
      { toolCallId: 'sub-1', status: 'in_progress' }
    )
    expect(subagentRowDetail(running, 'running', [latest], { stopping: true })).toBe(
      '31 tools · 102.4k tok'
    )
  })

  it('falls back to the newest line of text, and says nothing when nothing was reported', () => {
    const talking = subagentToolCall(
      {},
      {
        toolCallId: 'sub-2',
        status: 'in_progress',
        subagentMessages: [
          { seq: 3, timestamp: 1, text: 'Looking.\nApproval needed to run Bash\n' }
        ]
      }
    )
    expect(subagentRowDetail(talking, 'running', [])).toBe('Approval needed to run Bash')
    const silent = subagentToolCall({}, { toolCallId: 'sub-3', status: 'in_progress' })
    expect(subagentRowDetail(silent, 'running', [])).toBeUndefined()
  })

  it('says the first line of a result once settled, and the error for a failure', () => {
    const done = subagentToolCall(
      { agent, state: endedState() },
      {
        toolCallId: 'sub-4',
        status: 'completed',
        content: [{ type: 'content', content: { type: 'text', text: 'Fixed.\nAll pass.' } }]
      }
    )
    expect(subagentRowDetail(done, 'done', [])).toBe('Fixed.')

    const failed = subagentToolCall(
      { state: { activity: 'idle', end: { reason: 'failed', error: 'ENOENT biome.json\nmore' } } },
      { toolCallId: 'sub-5', status: 'failed' }
    )
    expect(subagentRowDetail(failed, 'failed', [])).toBe('ENOENT biome.json')
  })

  it('counts a single tool in the singular', () => {
    const one = subagentToolCall({ usage: { toolUses: 1 } }, { toolCallId: 'sub-6' })
    expect(subagentUsageParts(one, [])).toEqual(['1 tool'])
  })
})

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn() }))

const counts = (running = 0, done = 0, failed = 0, stopped = 0) => ({
  running,
  done,
  failed,
  stopped
})

describe('agentsTraySummary', () => {
  it('joins the subagent counts', () => {
    expect(agentsTraySummary(counts(3, 1, 1), { running: 0, ended: 0 })).toBe(
      '3 working · 1 done · 1 failed'
    )
    expect(agentsTraySummary(counts(0, 4, 0, 1), { running: 0, ended: 0 })).toBe(
      '4 done · 1 stopped'
    )
    expect(agentsTraySummary(counts(1), { running: 0, ended: 0 })).toBe('1 working')
  })

  it('names the nouns when subagents and commands share the tray', () => {
    expect(agentsTraySummary(counts(3), { running: 2, ended: 0 })).toBe(
      '3 agents working · 2 commands running'
    )
    expect(agentsTraySummary(counts(3), { running: 1, ended: 0 })).toBe(
      '3 agents working · 1 command running'
    )
    expect(agentsTraySummary(counts(1, 2), { running: 1, ended: 0 })).toBe(
      '1 agent working · 2 done · 1 command running'
    )
  })

  it('says commands alone, running or ended', () => {
    expect(agentsTraySummary(counts(), { running: 2, ended: 0 })).toBe('2 commands running')
    expect(agentsTraySummary(counts(), { running: 1, ended: 1 })).toBe('1 command running')
    expect(agentsTraySummary(counts(3), { running: 2, ended: 1 })).toBe(
      '3 agents working · 2 commands running'
    )
    expect(agentsTraySummary(counts(), { running: 0, ended: 2 })).toBe('2 commands ended')
  })

  it('is empty without rows', () => {
    expect(agentsTraySummary(counts(), { running: 0, ended: 0 })).toBe('')
  })
})

describe('useAgentsTray', () => {
  beforeEach(() => {
    useAcpStore.setState({ messages: {}, toolCalls: {}, sessions: {} })
  })

  it('is empty for a chat with no subagents and no commands', () => {
    seed([])
    const { result } = renderHook(() => useAgentsTray('s1', true, true))
    expect(result.current.subagents).toEqual([])
    expect(result.current.commands).toEqual([])
    expect(result.current.summary).toBe('')
    expect(result.current.anyRunning).toBe(false)
    expect(result.current.allSettled).toBe(false)
  })

  it('reads subagents and commands, and says one summary for both', () => {
    seed([sub('a'), sub('b'), sub('c')], [dev])
    const { result } = renderHook(() => useAgentsTray('s1', true, true))
    expect(result.current.subagents.map((tc) => tc.toolCallId)).toEqual(['a', 'b', 'c'])
    expect(result.current.statuses).toEqual(['running', 'running', 'running'])
    expect(result.current.commands).toEqual([dev])
    expect(result.current.summary).toBe('3 agents working · 1 command running')
    expect(result.current.anyRunning).toBe(true)
    expect(result.current.allSettled).toBe(false)
    expect(result.current.liveText).toBe(
      'Subagents: 3 working. 1 command running in the background'
    )
  })

  it('settles once nothing runs', () => {
    seed([sub('a', 'done')], [{ ...dev, state: 'ended', endedAtMs: 9 }])
    const { result } = renderHook(() => useAgentsTray('s1', false, true))
    expect(result.current.anyRunning).toBe(false)
    expect(result.current.allSettled).toBe(true)
    expect(result.current.summary).toBe('1 agent done · 1 command ended')
  })

  it('keeps an older-turn background subagent that still runs', () => {
    const older = { ...sub('bg', 'running', { title: 'Watcher' }), seq: 0, timestamp: 0 }
    seed([older, sub('a', 'done')])
    const { result } = renderHook(() => useAgentsTray('s1', false, true))
    expect(result.current.subagents.map((tc) => tc.toolCallId)).toEqual(['a', 'bg'])
    expect(result.current.liveText).toBe('Waiting on 1 background subagent')
  })

  it("counts no subagent as running once the chat's agent process is gone", () => {
    seed([sub('a'), sub('b')])
    useAcpStore.setState((state) => ({
      sessions: { s1: { ...state.sessions.s1!, status: 'closed' } }
    }))
    const { result } = renderHook(() => useAgentsTray('s1', false, true))
    expect(result.current.statuses).not.toContain('running')
    expect(result.current.anyRunning).toBe(false)
    expect(result.current.allSettled).toBe(true)
  })

  it('has no commands for a closed chat', () => {
    seed([], [dev])
    useAcpStore.setState({
      sessions: {
        s1: {
          id: 's1',
          agentId: 'agent-1',
          status: 'closed',
          backgroundCommands: { agentId: 'agent-1', revision: 1, commands: [dev] }
        } as unknown as AcpSession
      }
    })
    const { result } = renderHook(() => useAgentsTray('s1', false, true))
    expect(result.current.commands).toEqual([])
  })
})
