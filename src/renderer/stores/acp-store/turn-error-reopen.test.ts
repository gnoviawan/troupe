import { beforeEach, describe, expect, it, vi } from 'vitest'

vi.mock('sonner', () => ({
  toast: { error: vi.fn(), warning: vi.fn() }
}))

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn()
}))
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn()
}))
vi.mock('@/lib/tauri-runtime', () => ({
  isTauriContext: vi.fn(() => false),
  cleanupTauriListener: vi.fn()
}))
vi.mock('@/lib/log-api', () => ({
  logFrontendError: vi.fn()
}))
vi.mock('@/lib/acp-agents-persistence', async (orig) => {
  const actual = await orig<typeof import('@/lib/acp-agents-persistence')>()
  return {
    ...actual,
    loadAgentConfigs: vi.fn(async () => []),
    saveAgentConfigs: vi.fn(async () => {})
  }
})
vi.mock('@/lib/acp-history-persistence', async (orig) => {
  const actual = await orig<typeof import('@/lib/acp-history-persistence')>()
  return {
    ...actual,
    loadSessionIndex: vi.fn(async () => []),
    saveSessionIndex: vi.fn(async () => {}),
    saveSessionPayload: vi.fn(async () => {}),
    queueSessionPayloadSave: vi.fn(async () => {}),
    queueSessionPayloadDelete: vi.fn(async () => {}),
    loadSessionPayload: actual.loadSessionPayload,
    loadSessionPayloadTail: vi.fn(async () => null)
  }
})
vi.mock('@/lib/acp-mcp-persistence', async (orig) => {
  const actual = await orig<typeof import('@/lib/acp-mcp-persistence')>()
  return {
    ...actual,
    loadMcpServers: vi.fn(async () => []),
    saveMcpServers: vi.fn(async () => {})
  }
})

vi.mock('@/stores/workspace-store', () => ({
  agentChatTabId: (sessionId: string) => `chat-${sessionId}`,
  getAllLeafPanes: () => [],
  findPaneContainingTab: () => null,
  getAgentChatSessionIdsInAllTrees: () => new Set(),
  useWorkspaceStore: {
    getState: () => ({ addAgentChatTab: vi.fn(), root: null })
  }
}))

vi.mock('@/lib/web-tab-session', () => ({
  setTabFocusedSessionId: vi.fn(),
  getTabFocusedSessionId: vi.fn(() => null)
}))

const { mockPersistenceApi } = vi.hoisted(() => ({
  mockPersistenceApi: {
    read: vi.fn(async () => ({ success: false })),
    write: vi.fn(),
    writeDebounced: vi.fn(async () => ({ success: true })),
    delete: vi.fn(async () => ({ success: true }))
  }
}))
vi.mock('@/lib/api', async (importActual) => {
  const actual = await importActual<typeof import('@/lib/api')>()
  return {
    ...actual,
    persistenceApi: mockPersistenceApi
  }
})

import { toast } from 'sonner'
import type { ContentBlock } from '@/lib/acp-api'
import type { AcpTransport } from '@/lib/acp-transport'
import { _resetAcpTransportForTests, _setAcpTransportForTests } from '@/lib/acp-transport'
import { describeProviderFailure } from '@/lib/agents/acp-spawn-errors'
import { isTauriContext } from '@/lib/tauri-runtime'
import {
  _resetAcpAuthForTesting,
  _resetEphemeralSessionIdsForTesting,
  _resetHistorySeqWatermarksForTesting,
  _resetInFlightHistoryOpensForTesting,
  _resetInFlightPreparedForTesting,
  _resetLiveSwitchSourcesForTesting,
  _resetSessionIndexLoadGenerationForTesting,
  agentReuseKey,
  type ChatMessage,
  useAcpStore
} from '@/stores/acp-store'
import { chatsContinuedElsewhere } from './shared-state'
import { FRESH } from './testkit'

const CONFIG_ID = 'acp-registry:claude-acp'
const OWNER = 'agent-owner'
const FRESH_AGENT = 'agent-fresh'
const SESSION = 's1'

type FakeTransport = AcpTransport & {
  loadSession: ReturnType<typeof vi.fn>
  sendPrompt: ReturnType<typeof vi.fn>
  closeSession: ReturnType<typeof vi.fn>
  subscribeSession: ReturnType<typeof vi.fn>
  spawnAgent: ReturnType<typeof vi.fn>
}

function fakeWebTransport(
  summaries: Array<Record<string, unknown>>,
  payloads: Record<string, unknown>
): FakeTransport {
  return {
    listAgentDetails: async () => summaries,
    spawnAgent: vi.fn(async () => ({
      agentId: FRESH_AGENT,
      capabilities: { loadSession: true }
    })),
    loadSession: vi.fn(async () => ({})),
    resumeSession: vi.fn(async () => ({})),
    sendPrompt: vi.fn(async () => 'end_turn'),
    sendPromptBlocks: vi.fn(async () => 'end_turn'),
    closeSession: vi.fn(async () => {}),
    killAgent: vi.fn(async () => {}),
    getSessionPayload: async (id: string) => payloads[id] ?? null,
    getSessionPayloadTail: async () => null,
    subscribeSession: vi.fn(async () => {}),
    seedSessionCursor: vi.fn(),
    connect: async () => {},
    dispose: () => {},
    historyMode: () => 'server' as const
  } as unknown as FakeTransport
}

function persistedRecord(status: 'active' | 'error'): Record<string, unknown> {
  return {
    metadata: {
      id: SESSION,
      agentId: OWNER,
      agentConfigId: CONFIG_ID,
      title: 'Chat',
      cwd: '/w',
      projectId: 'p1',
      createdAt: 1,
      lastActivityAt: 2,
      messageCount: 1,
      lastSeq: 1,
      status
    },
    messages: [
      {
        id: 'm1',
        role: 'user',
        blocks: [{ type: 'text', text: 'do the thing' }],
        streaming: false,
        timestamp: 0,
        seq: 1
      }
    ]
  }
}

function ownerSummary(): Record<string, unknown> {
  return {
    id: OWNER,
    name: 'Claude',
    configId: CONFIG_ID,
    capabilities: { loadSession: true },
    ownsSession: [SESSION]
  }
}

function seedLiveTurn(): void {
  useAcpStore.setState({
    agentConfigs: [
      {
        id: CONFIG_ID,
        name: 'Claude',
        command: 'claude',
        args: [],
        env: {},
        templateId: 'claude-acp'
      }
    ],
    agents: { [OWNER]: { id: OWNER, capabilities: { loadSession: true } } },
    agentStatus: { [OWNER]: 'connected' },
    sessions: {
      [SESSION]: {
        id: SESSION,
        agentId: OWNER,
        cwd: '/w',
        projectId: 'p1',
        status: 'active',
        title: 'Chat',
        activeTurn: true,
        openTurnId: 'turn:m1',
        modes: null,
        models: null,
        configOptions: [],
        lastError: null,
        createdAt: 1
      }
    },
    messages: {
      [SESSION]: [
        {
          id: 'm1',
          role: 'user',
          blocks: [{ type: 'text', text: 'do the thing' }],
          streaming: false,
          timestamp: 0,
          seq: 1
        }
      ]
    },
    sessionIndex: [
      {
        id: SESSION,
        agentId: OWNER,
        agentConfigId: CONFIG_ID,
        title: 'Chat',
        cwd: '/w',
        projectId: 'p1',
        createdAt: 1,
        lastActivityAt: 2,
        messageCount: 1,
        status: 'active'
      }
    ]
  })
}

function failTurn(): void {
  useAcpStore.getState()._onAgentError({
    agentId: OWNER,
    sessionId: SESSION,
    message: 'Internal error',
    code: -32603,
    data: { detail: 'boom' }
  })
  useAcpStore.getState()._onPromptComplete({
    agentId: OWNER,
    sessionId: SESSION,
    stopReason: 'error'
  })
}

describe('acp-store: a turn-scoped agent_error keeps the chat on its live agent (#1190)', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(isTauriContext).mockReturnValue(false)
    _resetAcpTransportForTests(null)
    _resetInFlightHistoryOpensForTesting()
    _resetAcpAuthForTesting()
    _resetInFlightPreparedForTesting()
    _resetEphemeralSessionIdsForTesting()
    _resetSessionIndexLoadGenerationForTesting()
    _resetHistorySeqWatermarksForTesting()
    _resetLiveSwitchSourcesForTesting()
    useAcpStore.setState(FRESH)
    seedLiveTurn()
  })

  it('web: the reopen keeps the error and never re-attaches to the finished turn', async () => {
    const transport = fakeWebTransport([ownerSummary()], { [SESSION]: persistedRecord('active') })
    _setAcpTransportForTests(transport)

    failTurn()
    await useAcpStore.getState().openHistorySession(SESSION)

    const session = useAcpStore.getState().sessions[SESSION]
    expect(session.lastError).toBe('Internal error')
    expect(session.lastErrorCode).toBe(-32603)
    expect(session.lastErrorData).toEqual({ detail: 'boom' })
    expect(session.activeTurn).toBe(false)
    expect(session.openTurnId).toBeNull()
    expect(session.status).toBe('active')
    expect(session.agentId).toBe(OWNER)
    expect(useAcpStore.getState().agentStatus[OWNER]).toBe('connected')
    expect(transport.subscribeSession).not.toHaveBeenCalled()
    expect(transport.spawnAgent).not.toHaveBeenCalled()

    await useAcpStore.getState().sendPrompt(SESSION, 'try again')
    expect(transport.sendPrompt).toHaveBeenCalledWith(
      OWNER,
      SESSION,
      'try again',
      expect.any(String),
      undefined
    )
  })

  it('desktop: the reopen keeps the error and never spawns a replacement agent', async () => {
    vi.mocked(isTauriContext).mockReturnValue(true)
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    _setAcpTransportForTests(transport)

    failTurn()
    await useAcpStore.getState().openHistorySession(SESSION)

    const session = useAcpStore.getState().sessions[SESSION]
    expect(session.lastError).toBe('Internal error')
    expect(session.lastErrorCode).toBe(-32603)
    expect(session.lastErrorData).toEqual({ detail: 'boom' })
    expect(session.activeTurn).toBe(false)
    expect(session.status).toBe('active')
    expect(session.agentId).toBe(OWNER)
    expect(useAcpStore.getState().agentStatus[OWNER]).toBe('connected')
    expect(transport.spawnAgent).not.toHaveBeenCalled()
    expect(transport.loadSession).not.toHaveBeenCalled()
  })

  it('agent_crashed still runs the dead-agent reopen onto a fresh agent', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('error') })
    _setAcpTransportForTests(transport)

    useAcpStore.getState()._onAgentCrashed({
      agentId: OWNER,
      sessionId: SESSION,
      message: 'child exited: signal 11'
    })
    useAcpStore.getState()._onAgentError({ agentId: OWNER, message: 'child exited: signal 11' })
    useAcpStore.getState()._onAgentDisconnected({ agentId: OWNER, reason: 'crashed' })
    expect(useAcpStore.getState().sessions[SESSION].status).toBe('error')
    expect(useAcpStore.getState().sessions[SESSION].lastError).toBe('child exited: signal 11')

    await useAcpStore.getState().openHistorySession(SESSION)

    const session = useAcpStore.getState().sessions[SESSION]
    expect(transport.spawnAgent).toHaveBeenCalledTimes(1)
    expect(transport.loadSession).toHaveBeenCalledWith(
      FRESH_AGENT,
      SESSION,
      '/w',
      [],
      expect.objectContaining({ commandId: expect.any(String) })
    )
    expect(session.status).toBe('active')
    expect(session.agentId).toBe(FRESH_AGENT)
    expect(session.activeTurn).toBe(false)
    expect(session.lastError).toBeNull()
  })
})

describe('acp-store: a turn error that leaves the agent unusable retires it from reuse', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(isTauriContext).mockReturnValue(true)
    _resetAcpTransportForTests(null)
    _resetInFlightHistoryOpensForTesting()
    _resetAcpAuthForTesting()
    _resetInFlightPreparedForTesting()
    _resetEphemeralSessionIdsForTesting()
    _resetSessionIndexLoadGenerationForTesting()
    _resetHistorySeqWatermarksForTesting()
    _resetLiveSwitchSourcesForTesting()
    chatsContinuedElsewhere.clear()
    useAcpStore.setState(FRESH)
    seedLiveTurn()
    useAcpStore.setState({ configToLiveAgent: { [agentReuseKey(CONFIG_ID, '/w')]: OWNER } })
  })

  async function closeChatThenStartAnother(transport: FakeTransport): Promise<void> {
    await useAcpStore.getState().openHistorySession(SESSION)
    expect(transport.spawnAgent).not.toHaveBeenCalled()
    await useAcpStore.getState().closeSession(SESSION)
    await useAcpStore.getState().prewarmAgent(CONFIG_ID, '/w')
  }

  it('auth required (-32000): the banner stays, the chat stays live, and a new chat spawns a fresh agent', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    _setAcpTransportForTests(transport)

    useAcpStore.getState()._onAgentError({
      agentId: OWNER,
      sessionId: SESSION,
      message: 'Authentication required',
      code: -32000
    })
    useAcpStore.getState()._onPromptComplete({
      agentId: OWNER,
      sessionId: SESSION,
      stopReason: 'error'
    })

    const session = useAcpStore.getState().sessions[SESSION]
    expect(session.status).toBe('active')
    expect(session.lastError).toBe('Authentication required')
    expect(session.lastErrorCode).toBe(-32000)
    expect(session.activeTurn).toBe(false)

    await closeChatThenStartAnother(transport)
    expect(transport.spawnAgent).toHaveBeenCalledTimes(1)
  })

  it('turn timeout: the banner stays, the chat stays live, and a new chat spawns a fresh agent', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    _setAcpTransportForTests(transport)

    useAcpStore.getState()._onAgentError({
      agentId: OWNER,
      sessionId: SESSION,
      message: 'turn idle timeout: no agent activity for 5s'
    })
    useAcpStore.getState()._onPromptComplete({
      agentId: OWNER,
      sessionId: SESSION,
      stopReason: 'timeout'
    })

    const session = useAcpStore.getState().sessions[SESSION]
    expect(session.status).toBe('active')
    expect(session.lastError).toBe('turn idle timeout: no agent activity for 5s')
    expect(session.activeTurn).toBe(false)

    await closeChatThenStartAnother(transport)
    expect(transport.spawnAgent).toHaveBeenCalledTimes(1)
  })

  it('Retry stops the retired agent, then resends on a fresh agent', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    _setAcpTransportForTests(transport)

    useAcpStore.getState()._onAgentError({
      agentId: OWNER,
      sessionId: SESSION,
      message: 'Authentication required',
      code: -32000
    })
    useAcpStore.getState()._onPromptComplete({
      agentId: OWNER,
      sessionId: SESSION,
      stopReason: 'error'
    })
    await useAcpStore.getState().retryCrashedSession(SESSION)

    const session = useAcpStore.getState().sessions[SESSION]
    expect(transport.killAgent).toHaveBeenCalledWith(OWNER)
    expect(transport.spawnAgent).toHaveBeenCalledTimes(1)
    expect(session.status).toBe('active')
    expect(session.agentId).toBe(FRESH_AGENT)
    expect(transport.sendPrompt).toHaveBeenCalledWith(
      FRESH_AGENT,
      SESSION,
      'do the thing',
      expect.any(String),
      expect.anything()
    )
  })

  function userMessage(id: string, text: string, seq: number): ChatMessage {
    return {
      id,
      role: 'user',
      blocks: [{ type: 'text', text }],
      streaming: false,
      timestamp: seq,
      seq
    }
  }

  function shownPrompts(): unknown[] {
    return useAcpStore.getState().messages[SESSION].map((message) => message.blocks[0].text)
  }

  /** The chat shows one more prompt of its own. */
  function showPrompt(text: string, id = `turn:${text}`): void {
    useAcpStore.setState((s) => ({
      messages: { [SESSION]: [...s.messages[SESSION], userMessage(id, text, 2)] }
    }))
  }

  /** The saved history when it holds these prompts. */
  function savedPrompts(texts: string[]): Record<string, unknown> {
    const messages = texts.map((text, at) =>
      userMessage(text === 'do the thing' ? 'm1' : `turn:${text}`, text, at + 1)
    )
    return { ...persistedRecord('active'), messages }
  }

  function crash(): void {
    const agentId = useAcpStore.getState().sessions[SESSION].agentId
    useAcpStore.getState()._onAgentCrashed({ agentId, sessionId: SESSION, message: 'boom' })
  }

  /** A prompt that this client did not send reaches it. */
  function promptArrives(
    turnId: string,
    content: ContentBlock[] = [{ type: 'text', text: turnId }],
    agentId = OWNER
  ): void {
    useAcpStore.getState()._onUserPrompt({ agentId, sessionId: SESSION, turnId, content })
  }

  /** What the host sends when a subagent reports back. */
  const SUBAGENT_REPORT = [
    {
      type: 'text',
      text: 'wake',
      _meta: {
        'troupe.dev/subagentUpdate': {
          version: 1,
          items: [{ kind: 'settled', runId: 'r1', title: 'T', agentName: 'A', state: 'completed' }]
        }
      }
    }
  ] as ContentBlock[]

  it('Retry sends the prompt that failed when a full disk kept it out of the history', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    _setAcpTransportForTests(transport)
    showPrompt('and now this')

    retireOnAuthRequired()
    await useAcpStore.getState().retryCrashedSession(SESSION)

    expect(transport.sendPrompt).toHaveBeenCalledTimes(1)
    expect(transport.sendPrompt).toHaveBeenCalledWith(
      FRESH_AGENT,
      SESSION,
      'and now this',
      expect.any(String),
      expect.anything()
    )
    expect(shownPrompts()).toEqual(['do the thing', 'and now this'])
  })

  it.each([
    ['is saved', ['do the thing', 'and now this', 'from the phone']],
    ['was never saved', ['do the thing', 'from the phone']],
    ['is older than the tail the chat reopens with', ['from the phone']]
  ])('Retry sends nothing when another device went on and the failed prompt %s', async (_, saved) => {
    const transport = fakeWebTransport([], { [SESSION]: savedPrompts(saved) })
    _setAcpTransportForTests(transport)
    showPrompt('and now this')

    retireOnAuthRequired()
    await useAcpStore.getState().retryCrashedSession(SESSION)

    expect(transport.sendPrompt).not.toHaveBeenCalled()
    expect(shownPrompts()).toEqual(saved)
    expect(toast.error).toHaveBeenLastCalledWith('Could not retry. Try again.')
  })

  it('Retry does not run a prompt again that another device sent while the chat was stopped', async () => {
    const transport = fakeWebTransport([], {
      [SESSION]: savedPrompts(['do the thing', 'from the phone'])
    })
    _setAcpTransportForTests(transport)

    crash()
    promptArrives('from the phone')
    await useAcpStore.getState().retryCrashedSession(SESSION)

    expect(transport.sendPrompt).not.toHaveBeenCalled()
    expect(useAcpStore.getState().sessions[SESSION].status).toBe('active')
    expect(toast.error).toHaveBeenLastCalledWith('Could not retry. Try again.')
  })

  it('Retry sends nothing when another device sent the same text after the failed prompt', async () => {
    const saved = [
      userMessage('m1', 'do the thing', 1),
      userMessage('turn:t1', 'continue', 2),
      userMessage('turn:p1', 'continue', 3)
    ]
    const transport = fakeWebTransport([], {
      [SESSION]: { ...persistedRecord('active'), messages: saved }
    })
    _setAcpTransportForTests(transport)
    showPrompt('continue', 'turn:t1')

    retireOnAuthRequired()
    await useAcpStore.getState().retryCrashedSession(SESSION)

    expect(transport.sendPrompt).not.toHaveBeenCalled()
    expect(shownPrompts()).toEqual(['do the thing', 'continue', 'continue'])
    expect(toast.error).toHaveBeenLastCalledWith('Could not retry. Try again.')
  })

  it('a second Retry sends the prompt again when only its first attempt is saved', async () => {
    const transport = fakeWebTransport([], {
      [SESSION]: savedPrompts(['do the thing', 'and now this'])
    })
    _setAcpTransportForTests(transport)
    showPrompt('and now this')

    crash()
    await useAcpStore.getState().retryCrashedSession(SESSION)
    crash()
    await useAcpStore.getState().retryCrashedSession(SESSION)

    expect(transport.sendPrompt).toHaveBeenCalledTimes(2)
    expect(transport.sendPrompt.mock.calls[1][2]).toBe('and now this')
    expect(shownPrompts()).toEqual(['do the thing', 'and now this'])
  })

  it('Retry works for the next own prompt after another device went on', async () => {
    const transport = fakeWebTransport([], {
      [SESSION]: savedPrompts(['do the thing', 'from the phone'])
    })
    _setAcpTransportForTests(transport)

    crash()
    promptArrives('from the phone')
    await useAcpStore.getState().retryCrashedSession(SESSION)
    transport.sendPrompt.mockRejectedValueOnce(new Error('unknown agent'))
    await useAcpStore
      .getState()
      .sendPrompt(SESSION, 'my next prompt')
      .catch(() => undefined)
    crash()
    await useAcpStore.getState().retryCrashedSession(SESSION)

    expect(transport.sendPrompt).toHaveBeenCalledTimes(2)
    expect(transport.sendPrompt.mock.calls[1][2]).toBe('my next prompt')
    expect(shownPrompts()).toEqual(['do the thing', 'from the phone', 'my next prompt'])
  })

  it('Retry works in a chat that was closed and opened again after another device went on', async () => {
    const transport = fakeWebTransport([], {
      [SESSION]: savedPrompts(['do the thing', 'from the phone'])
    })
    _setAcpTransportForTests(transport)

    crash()
    promptArrives('from the phone')
    await useAcpStore.getState().closeSession(SESSION)
    await useAcpStore.getState().openHistorySession(SESSION)
    crash()
    await useAcpStore.getState().retryCrashedSession(SESSION)

    expect(transport.sendPrompt).toHaveBeenCalledTimes(1)
  })

  it('Retry does not stop the turn that another device runs on the retired agent', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    _setAcpTransportForTests(transport)

    retireOnAuthRequired()
    promptArrives('from the phone')
    await useAcpStore.getState().retryCrashedSession(SESSION)

    expect(transport.killAgent).not.toHaveBeenCalled()
    expect(transport.closeSession).not.toHaveBeenCalled()
    expect(transport.sendPrompt).not.toHaveBeenCalled()
    expect(useAcpStore.getState().sessions[SESSION].activeTurn).toBe(true)
    expect(toast.error).toHaveBeenLastCalledWith('Could not retry. Try again.')
  })

  it('Retry sends the failed prompt when a subagent reported back while the chat was stopped', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    _setAcpTransportForTests(transport)

    retireOnAuthRequired()
    promptArrives('w1', SUBAGENT_REPORT)
    await useAcpStore.getState().retryCrashedSession(SESSION)

    expect(transport.sendPrompt).toHaveBeenCalledTimes(1)
    expect(transport.sendPrompt.mock.calls[0][2]).toBe('do the thing')
  })

  it("another device's prompt in a live chat takes the error of an earlier prompt away", () => {
    failTurn()
    promptArrives('from the phone')

    const session = useAcpStore.getState().sessions[SESSION]
    expect(session.lastError).toBeNull()
    expect(session.lastErrorCode).toBeNull()
    expect(session.lastErrorData).toBeUndefined()
    expect(session.activeTurn).toBe(true)
  })

  it('the error stays when a subagent reports back in a live chat', () => {
    failTurn()
    promptArrives('w1', SUBAGENT_REPORT)

    expect(useAcpStore.getState().sessions[SESSION].lastError).toBe('Internal error')
  })

  it('a restart that sends nothing adds no bubble to a chat whose saved tail holds no prompt', async () => {
    const reply: ChatMessage = { ...userMessage('a9', 'step nine', 9), role: 'agent' }
    const transport = fakeWebTransport([], {
      [SESSION]: { ...persistedRecord('active'), messages: [{ ...reply, id: 'seq-9' }] }
    })
    _setAcpTransportForTests(transport)
    useAcpStore.setState((s) => ({ messages: { [SESSION]: [...s.messages[SESSION], reply] } }))

    await useAcpStore.getState().retryCrashedSession(SESSION, { resend: false })

    expect(shownPrompts()).toEqual(['step nine'])
  })

  it('a chat that was closed during a Retry gets no transcript back', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    let started: (agent: unknown) => void = () => {}
    transport.spawnAgent.mockReturnValue(
      new Promise((resolve) => {
        started = resolve
      })
    )
    _setAcpTransportForTests(transport)

    crash()
    const retry = useAcpStore
      .getState()
      .retryCrashedSession(SESSION)
      .catch(() => undefined)
    await vi.waitFor(() => expect(transport.spawnAgent).toHaveBeenCalled())
    await useAcpStore.getState().closeSession(SESSION)
    started({ agentId: FRESH_AGENT, capabilities: { loadSession: true } })
    await retry

    expect(useAcpStore.getState().messages[SESSION]).toBeUndefined()
  })

  it('Retry sends a repeated prompt under its own bubble when only the first one is saved', async () => {
    const transport = fakeWebTransport([], { [SESSION]: savedPrompts(['do the thing']) })
    _setAcpTransportForTests(transport)
    showPrompt('do the thing', 'turn:again')

    retireOnAuthRequired()
    await useAcpStore.getState().retryCrashedSession(SESSION)

    expect(transport.sendPrompt).toHaveBeenCalledTimes(1)
    expect(shownPrompts()).toEqual(['do the thing', 'do the thing'])
  })

  it('Retry sends the failed prompt when its long turn fills the whole saved tail', async () => {
    const reply: ChatMessage = { ...userMessage('a9', 'step nine', 9), role: 'agent' }
    const transport = fakeWebTransport([], {
      [SESSION]: { ...persistedRecord('active'), messages: [{ ...reply, id: 'seq-9' }] }
    })
    _setAcpTransportForTests(transport)
    useAcpStore.setState((s) => ({ messages: { [SESSION]: [...s.messages[SESSION], reply] } }))

    retireOnAuthRequired()
    await useAcpStore.getState().retryCrashedSession(SESSION)

    expect(transport.sendPrompt).toHaveBeenCalledTimes(1)
    expect(shownPrompts()).toEqual(['step nine', 'do the thing'])
  })

  it('Retry sends nothing when the chat opens on a turn that another device runs', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    transport.loadSession.mockRejectedValue(new Error('ACP_REOPEN_TURN_ACTIVE: a turn is running'))
    _setAcpTransportForTests(transport)

    retireOnAuthRequired()
    await useAcpStore.getState().retryCrashedSession(SESSION)

    expect(useAcpStore.getState().sessions[SESSION].activeTurn).toBe(true)
    expect(transport.sendPrompt).not.toHaveBeenCalled()
    expect(toast.error).toHaveBeenLastCalledWith('Could not retry. Try again.')
  })

  it('Retry keeps the failed prompt on screen when the chat cannot open', async () => {
    const transport = fakeWebTransport([], { [SESSION]: savedPrompts(['do the thing']) })
    transport.spawnAgent.mockRejectedValue(new Error('spawn failed'))
    _setAcpTransportForTests(transport)
    showPrompt('and now this')

    retireOnAuthRequired()
    await useAcpStore
      .getState()
      .retryCrashedSession(SESSION)
      .catch(() => undefined)

    expect(transport.sendPrompt).not.toHaveBeenCalled()
    expect(shownPrompts()).toEqual(['do the thing', 'and now this'])
  })

  it('Retry releases only this chat when another chat still runs on the retired agent', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    _setAcpTransportForTests(transport)
    const SIBLING = 's2'
    useAcpStore.setState((s) => ({
      sessions: {
        ...s.sessions,
        [SIBLING]: {
          ...s.sessions[SESSION],
          id: SIBLING,
          title: 'Sibling',
          activeTurn: true,
          openTurnId: 'turn:sibling'
        }
      }
    }))

    useAcpStore.getState()._onAgentError({
      agentId: OWNER,
      sessionId: SESSION,
      message: 'turn idle timeout: no agent activity for 5s'
    })
    useAcpStore.getState()._onPromptComplete({
      agentId: OWNER,
      sessionId: SESSION,
      stopReason: 'timeout'
    })
    await useAcpStore.getState().retryCrashedSession(SESSION)

    const { sessions } = useAcpStore.getState()
    expect(transport.killAgent).not.toHaveBeenCalled()
    expect(transport.closeSession).toHaveBeenCalledWith(OWNER, SESSION, expect.anything())
    expect(sessions[SIBLING].status).toBe('active')
    expect(sessions[SIBLING].agentId).toBe(OWNER)
    expect(sessions[SIBLING].activeTurn).toBe(true)
    expect(sessions[SESSION].status).toBe('active')
    expect(sessions[SESSION].agentId).toBe(FRESH_AGENT)
    expect(transport.sendPrompt).toHaveBeenCalledWith(
      FRESH_AGENT,
      SESSION,
      'do the thing',
      expect.any(String),
      expect.anything()
    )
  })

  it('web: Retry moves the chat to a fresh agent when the retired one cannot close the session', async () => {
    vi.mocked(isTauriContext).mockReturnValue(false)
    const transport = fakeWebTransport([ownerSummary()], { [SESSION]: persistedRecord('active') })
    transport.closeSession.mockRejectedValue(new Error('session/close is not supported'))
    _setAcpTransportForTests(transport)
    const SIBLING = 's2'
    useAcpStore.setState((s) => ({
      sessions: {
        ...s.sessions,
        [SIBLING]: {
          ...s.sessions[SESSION],
          id: SIBLING,
          title: 'Sibling',
          activeTurn: true,
          openTurnId: 'turn:sibling'
        }
      }
    }))

    useAcpStore.getState()._onAgentError({
      agentId: OWNER,
      sessionId: SESSION,
      message: 'turn idle timeout: no agent activity for 5s'
    })
    useAcpStore.getState()._onPromptComplete({
      agentId: OWNER,
      sessionId: SESSION,
      stopReason: 'timeout'
    })
    await useAcpStore.getState().retryCrashedSession(SESSION)

    const { sessions } = useAcpStore.getState()
    expect(transport.closeSession).toHaveBeenCalledWith(OWNER, SESSION, expect.anything())
    expect(transport.spawnAgent).toHaveBeenCalledTimes(1)
    expect(sessions[SESSION].status).toBe('active')
    expect(sessions[SESSION].agentId).toBe(FRESH_AGENT)
    expect(sessions[SIBLING].status).toBe('active')
    expect(sessions[SIBLING].agentId).toBe(OWNER)
    expect(sessions[SIBLING].activeTurn).toBe(true)
    expect(transport.sendPrompt).toHaveBeenCalledWith(
      FRESH_AGENT,
      SESSION,
      'do the thing',
      expect.any(String),
      expect.anything()
    )
  })

  function retireOnAuthRequired(): void {
    useAcpStore.getState()._onAgentError({
      agentId: OWNER,
      sessionId: SESSION,
      message: 'Authentication required',
      code: -32000
    })
    useAcpStore.getState()._onPromptComplete({
      agentId: OWNER,
      sessionId: SESSION,
      stopReason: 'error'
    })
  }

  function oldAgentClosesSession(): void {
    useAcpStore.getState()._onSessionClosed({
      agentId: OWNER,
      sessionId: SESSION,
      reason: 'killed'
    })
  }

  it('the stopped agent closing the chat after the restart leaves it live on the fresh agent', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    _setAcpTransportForTests(transport)

    retireOnAuthRequired()
    await useAcpStore.getState().retryCrashedSession(SESSION)
    oldAgentClosesSession()

    const session = useAcpStore.getState().sessions[SESSION]
    expect(session.status).toBe('active')
    expect(session.agentId).toBe(FRESH_AGENT)
  })

  it('the stopped agent closing the chat while the fresh agent loads it still resends', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    transport.loadSession.mockImplementation(async () => {
      oldAgentClosesSession()
      return {}
    })
    _setAcpTransportForTests(transport)

    retireOnAuthRequired()
    await useAcpStore.getState().retryCrashedSession(SESSION)

    const session = useAcpStore.getState().sessions[SESSION]
    expect(session.status).toBe('active')
    expect(session.agentId).toBe(FRESH_AGENT)
    expect(transport.sendPrompt).toHaveBeenCalledWith(
      FRESH_AGENT,
      SESSION,
      'do the thing',
      expect.any(String),
      expect.anything()
    )
  })

  it('the stopped agent closing the chat while the fresh agent spawns still resends', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    transport.spawnAgent.mockImplementation(async () => {
      oldAgentClosesSession()
      return { agentId: FRESH_AGENT, capabilities: { loadSession: true } }
    })
    _setAcpTransportForTests(transport)

    retireOnAuthRequired()
    await useAcpStore.getState().retryCrashedSession(SESSION)

    const session = useAcpStore.getState().sessions[SESSION]
    expect(session.status).toBe('active')
    expect(session.agentId).toBe(FRESH_AGENT)
    expect(transport.sendPrompt).toHaveBeenCalledWith(
      FRESH_AGENT,
      SESSION,
      'do the thing',
      expect.any(String),
      expect.anything()
    )
  })

  it('a transient turn error keeps the agent reusable for the next chat', async () => {
    const transport = fakeWebTransport([], { [SESSION]: persistedRecord('active') })
    _setAcpTransportForTests(transport)

    failTurn()

    await closeChatThenStartAnother(transport)
    expect(transport.spawnAgent).not.toHaveBeenCalled()
  })
})

function failedTurnPayload(lastTurnError?: Record<string, unknown>): Record<string, unknown> {
  const record = persistedRecord('active') as { metadata: Record<string, unknown> }
  return {
    ...record,
    metadata: { ...record.metadata, turnActive: false, ...(lastTurnError ? { lastTurnError } : {}) }
  }
}

describe('acp-store: a reload restores the error of a chat whose last turn failed (#1298)', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(isTauriContext).mockReturnValue(false)
    _resetAcpTransportForTests(null)
    _resetInFlightHistoryOpensForTesting()
    _resetAcpAuthForTesting()
    _resetInFlightPreparedForTesting()
    _resetEphemeralSessionIdsForTesting()
    _resetSessionIndexLoadGenerationForTesting()
    _resetHistorySeqWatermarksForTesting()
    _resetLiveSwitchSourcesForTesting()
    useAcpStore.setState(FRESH)
    useAcpStore.setState({
      agentConfigs: [
        {
          id: CONFIG_ID,
          name: 'Claude',
          command: 'claude',
          args: [],
          env: {},
          templateId: 'claude-acp'
        }
      ]
    })
  })

  const agentError = {
    stopReason: 'error',
    message: 'Internal error',
    code: -32603
  }

  it('web: the reopen shows the error with its code, and the chat is idle', async () => {
    const transport = fakeWebTransport([ownerSummary()], {
      [SESSION]: failedTurnPayload(agentError)
    })
    _setAcpTransportForTests(transport)

    await useAcpStore.getState().openHistorySession(SESSION)

    const session = useAcpStore.getState().sessions[SESSION]
    expect(session.lastError).toBe('Internal error')
    expect(session.lastErrorCode).toBe(-32603)
    expect(session.lastErrorData).toBeUndefined()
    expect(session.activeTurn).toBe(false)
    expect(session.openTurnId).toBeNull()
    expect(session.status).toBe('active')
  })

  it('desktop: the reopen shows the error with its code, and the chat is idle', async () => {
    vi.mocked(isTauriContext).mockReturnValue(true)
    const transport = fakeWebTransport([], { [SESSION]: failedTurnPayload(agentError) })
    _setAcpTransportForTests(transport)

    await useAcpStore.getState().openHistorySession(SESSION)

    const session = useAcpStore.getState().sessions[SESSION]
    expect(session.lastError).toBe('Internal error')
    expect(session.lastErrorCode).toBe(-32603)
    expect(session.lastErrorData).toBeUndefined()
    expect(session.activeTurn).toBe(false)
    expect(session.status).toBe('active')
  })

  it('a provider failure reopens with the same wording the live banner used', async () => {
    const transport = fakeWebTransport([ownerSummary()], {
      [SESSION]: failedTurnPayload({
        stopReason: 'error',
        message: 'quota',
        providerCode: 'provider_quota_exceeded'
      })
    })
    _setAcpTransportForTests(transport)

    await useAcpStore.getState().openHistorySession(SESSION)

    expect(useAcpStore.getState().sessions[SESSION].lastError).toBe(
      describeProviderFailure('provider_quota_exceeded', 'quota')
    )
  })

  it('a terminator without error detail reopens with its stop-reason note', async () => {
    const transport = fakeWebTransport([ownerSummary()], {
      [SESSION]: failedTurnPayload({ stopReason: 'crashed' })
    })
    _setAcpTransportForTests(transport)

    await useAcpStore.getState().openHistorySession(SESSION)

    expect(useAcpStore.getState().sessions[SESSION].lastError).toBe(
      'The agent stopped unexpectedly.'
    )
  })

  it('a chat whose last turn succeeded reopens with no error', async () => {
    const transport = fakeWebTransport([ownerSummary()], { [SESSION]: failedTurnPayload() })
    _setAcpTransportForTests(transport)

    await useAcpStore.getState().openHistorySession(SESSION)

    const session = useAcpStore.getState().sessions[SESSION]
    expect(session.lastError).toBeNull()
    expect(session.lastErrorCode).toBeNull()
    expect(session.lastErrorData).toBeUndefined()
    expect(session.status).toBe('active')
  })
})
