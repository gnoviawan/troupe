import { act, renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  _resetNotificationEventDedupeForTesting,
  recordPushNotificationEventId
} from '@/lib/chat-notify'
import { openAgentChatInOwnProject } from '@/lib/open-agent-chat'
import { sendDesktopNotification } from '@/lib/tauri-notification-api'
import { mockProject, seedAppSettingsStore, seedProjectStore } from '@/lib/test-utils/store'
import { type AcpSession, useAcpStore } from '@/stores/acp-store'
import { DEFERRED_FINISH_SETTLE_MS, useAgentChatNotification } from './use-agent-chat-notification'
import { useChatNotifications } from './use-chat-notifications'

const acpListeners = vi.hoisted(() => new Map<string, Set<(payload: unknown) => void>>())

vi.mock('@/lib/acp-api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/acp-api')>()
  return {
    ...actual,
    acpApi: {
      ...actual.acpApi,
      onEvent: (name: string, cb: (payload: unknown) => void) => {
        let set = acpListeners.get(name)
        if (!set) {
          set = new Set()
          acpListeners.set(name, set)
        }
        set.add(cb)
        return () => {
          set?.delete(cb)
        }
      }
    }
  }
})

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))
vi.mock('@/lib/open-agent-chat', () => ({ openAgentChatInOwnProject: vi.fn() }))
vi.mock('@/lib/tauri-notification-api', () => ({
  sendDesktopNotification: vi.fn()
}))

function session(overrides: Partial<AcpSession> = {}): AcpSession {
  return {
    id: 's1',
    agentId: 'agent-1',
    cwd: '/work',
    projectId: 'proj-1',
    status: 'active',
    title: 'Deploy',
    activeTurn: true,
    openTurnId: 'turn-1',
    latestPromptTurnId: 'turn-1',
    modes: null,
    models: null,
    configOptions: [],
    lastError: null,
    createdAt: 1,
    ...overrides
  }
}

describe('useAgentChatNotification', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    acpListeners.clear()
    _resetNotificationEventDedupeForTesting()
    vi.spyOn(document, 'hasFocus').mockReturnValue(false)
    seedAppSettingsStore({
      notifyOnAgentChatTurnFinished: true,
      notifyOnAgentChatNeedsYou: true
    })
    seedProjectStore([mockProject({ id: 'proj-1', name: 'My Project' })], 'proj-1')
    useAcpStore.setState({
      sessions: { s1: session() },
      sessionIndex: [],
      turnEndNotices: {},
      promptQueues: {},
      pendingPermissions: {},
      pendingQuestions: {}
    })
  })

  it('sends one notification when a live turn finishes', () => {
    renderHook(() => useAgentChatNotification())

    act(() => {
      useAcpStore.setState({
        sessions: { s1: session({ activeTurn: false, openTurnId: null }) },
        turnEndNotices: { s1: { seq: 1, stopReason: 'end_turn' } },
        promptQueues: { s1: [] }
      })
    })

    expect(sendDesktopNotification).toHaveBeenCalledTimes(1)
    expect(sendDesktopNotification).toHaveBeenCalledWith('My Project', 'Deploy — finished', {
      tag: 'turn-1',
      onClick: expect.any(Function)
    })
  })

  it('suppresses turn-finished notification when Web Push already recorded the same turnId', () => {
    renderHook(() => useAgentChatNotification())
    recordPushNotificationEventId('turn-1')

    act(() => {
      useAcpStore.setState({
        sessions: { s1: session({ activeTurn: false, openTurnId: null }) },
        turnEndNotices: { s1: { seq: 1, stopReason: 'end_turn' } },
        promptQueues: { s1: [] }
      })
    })

    expect(sendDesktopNotification).not.toHaveBeenCalled()
  })

  it('dedupes turn-finished across both useChatNotifications and useAgentChatNotification and with Web Push', () => {
    const originalVisibility = document.visibilityState
    Object.defineProperty(document, 'visibilityState', {
      configurable: true,
      value: 'hidden'
    })
    try {
      renderHook(() => {
        useChatNotifications()
        useAgentChatNotification()
      })

      // Local-only turn finish: both hooks see turn-1, only ONE notification shows.
      act(() => {
        for (const cb of acpListeners.get('acp:prompt_complete') ?? []) {
          cb({ agentId: 'agent-1', sessionId: 's1', stopReason: 'end_turn', turnId: 'turn-1' })
        }
        useAcpStore.setState({
          sessions: { s1: session({ activeTurn: false, openTurnId: null }) },
          turnEndNotices: { s1: { seq: 1, stopReason: 'end_turn' } },
          promptQueues: { s1: [] }
        })
      })

      expect(sendDesktopNotification).toHaveBeenCalledTimes(1)
      expect(sendDesktopNotification).toHaveBeenCalledWith(
        expect.any(String),
        expect.any(String),
        expect.objectContaining({ tag: 'turn-1' })
      )

      // Push arrived first for turn-2: NEITHER hook shows a local notification.
      vi.mocked(sendDesktopNotification).mockClear()
      recordPushNotificationEventId('turn-2')
      act(() => {
        useAcpStore.setState({
          sessions: {
            s1: session({ activeTurn: true, openTurnId: 'turn-2', latestPromptTurnId: 'turn-2' })
          }
        })
      })
      act(() => {
        for (const cb of acpListeners.get('acp:prompt_complete') ?? []) {
          cb({ agentId: 'agent-1', sessionId: 's1', stopReason: 'end_turn', turnId: 'turn-2' })
        }
        useAcpStore.setState({
          sessions: {
            s1: session({ activeTurn: false, openTurnId: null, latestPromptTurnId: 'turn-2' })
          },
          turnEndNotices: { s1: { seq: 2, stopReason: 'end_turn' } },
          promptQueues: { s1: [] }
        })
      })

      expect(sendDesktopNotification).not.toHaveBeenCalled()
    } finally {
      Object.defineProperty(document, 'visibilityState', {
        configurable: true,
        value: originalVisibility
      })
    }
  })

  it('leaves out the turns that the host starts for a crew member', () => {
    renderHook(() => {
      useChatNotifications()
      useAgentChatNotification()
    })
    const turns = ['crew-0b8f6a52-6c1e-4d0a-9a53-1f2e3d4c5b6a', 'turn-1']
    const calls = turns.map((turnId, at) => {
      act(() => {
        useAcpStore.setState({
          sessions: { s1: session({ openTurnId: `turn:${turnId}`, latestPromptTurnId: turnId }) }
        })
      })
      act(() => {
        for (const cb of acpListeners.get('acp:prompt_complete') ?? []) {
          cb({ agentId: 'agent-1', sessionId: 's1', stopReason: 'end_turn', turnId })
        }
        useAcpStore.setState({
          sessions: { s1: session({ activeTurn: false, openTurnId: null }) },
          turnEndNotices: { s1: { seq: at + 1, stopReason: 'end_turn' } },
          promptQueues: { s1: [] }
        })
      })
      return vi.mocked(sendDesktopNotification).mock.calls.length
    })

    expect(calls).toEqual([0, 1])
  })

  it('sends one notification for a new permission request', () => {
    renderHook(() => useAgentChatNotification())

    act(() => {
      useAcpStore.setState({
        pendingPermissions: {
          'req-1': {
            requestId: 'req-1',
            agentId: 'agent-1',
            sessionId: 's1',
            options: [],
            toolCall: null
          }
        }
      })
    })

    expect(sendDesktopNotification).toHaveBeenCalledTimes(1)
    expect(sendDesktopNotification).toHaveBeenCalledWith('My Project', 'Deploy — needs approval', {
      tag: 'req-1',
      onClick: expect.any(Function)
    })
  })

  it('clicking a notification opens the chat in its own project', () => {
    renderHook(() => useAgentChatNotification())

    act(() => {
      useAcpStore.setState({
        pendingQuestions: {
          'q-1': { questionId: 'q-1', sessionId: 's1' } as never
        }
      })
    })

    const options = vi.mocked(sendDesktopNotification).mock.calls[0]?.[2]
    options?.onClick?.()
    expect(openAgentChatInOwnProject).toHaveBeenCalledWith('s1', 'useAgentChatNotification')
  })

  describe('with a background command still running', () => {
    const running = {
      agentId: 'agent-1',
      revision: 1,
      commands: [
        {
          toolCallId: 'tc-1',
          title: 'timer',
          command: 'sleep 60',
          startedAtMs: 1,
          state: 'running'
        }
      ]
    } as unknown as AcpSession['backgroundCommands']
    const ended = {
      agentId: 'agent-1',
      revision: 2,
      commands: [
        {
          toolCallId: 'tc-1',
          title: 'timer',
          command: 'sleep 60',
          startedAtMs: 1,
          state: 'ended',
          endedAtMs: 2
        }
      ]
    } as unknown as AcpSession['backgroundCommands']
    const idle = { activeTurn: false, openTurnId: null }

    beforeEach(() => {
      vi.useFakeTimers()
    })
    afterEach(() => {
      vi.useRealTimers()
    })

    function finishTurnWithCommandRunning(): void {
      act(() => {
        useAcpStore.setState({
          sessions: { s1: session({ ...idle, backgroundCommands: running }) },
          turnEndNotices: { s1: { seq: 1, stopReason: 'end_turn' } }
        })
      })
    }

    it('waits until the command ends and the chat stays idle', () => {
      renderHook(() => useAgentChatNotification())
      finishTurnWithCommandRunning()
      expect(sendDesktopNotification).not.toHaveBeenCalled()

      act(() => {
        useAcpStore.setState({ sessions: { s1: session({ ...idle, backgroundCommands: ended }) } })
      })
      act(() => {
        vi.advanceTimersByTime(DEFERRED_FINISH_SETTLE_MS)
      })
      expect(sendDesktopNotification).toHaveBeenCalledTimes(1)
      expect(sendDesktopNotification).toHaveBeenCalledWith('My Project', 'Deploy — finished', {
        tag: 'turn-1',
        onClick: expect.any(Function)
      })
    })

    it('restarts the settle window when the agent wakes up', () => {
      renderHook(() => useAgentChatNotification())
      finishTurnWithCommandRunning()
      act(() => {
        useAcpStore.setState({ sessions: { s1: session({ ...idle, backgroundCommands: ended }) } })
      })
      act(() => {
        vi.advanceTimersByTime(DEFERRED_FINISH_SETTLE_MS - 1_000)
        useAcpStore.setState({
          sessions: { s1: session({ ...idle, agentWorking: true, backgroundCommands: ended }) }
        })
        vi.advanceTimersByTime(500)
        useAcpStore.setState({ sessions: { s1: session({ ...idle, backgroundCommands: ended }) } })
        vi.advanceTimersByTime(DEFERRED_FINISH_SETTLE_MS - 1)
      })
      expect(sendDesktopNotification).not.toHaveBeenCalled()
      act(() => {
        vi.advanceTimersByTime(1)
      })
      expect(sendDesktopNotification).toHaveBeenCalledTimes(1)
    })

    it('drops the deferred finish when a later turn is cancelled', () => {
      renderHook(() => useAgentChatNotification())
      finishTurnWithCommandRunning()
      act(() => {
        useAcpStore.setState({
          sessions: { s1: session({ ...idle, backgroundCommands: ended }) },
          turnEndNotices: { s1: { seq: 2, stopReason: 'cancelled' } }
        })
      })
      act(() => {
        vi.advanceTimersByTime(DEFERRED_FINISH_SETTLE_MS * 2)
      })
      expect(sendDesktopNotification).not.toHaveBeenCalled()
    })
  })
})
