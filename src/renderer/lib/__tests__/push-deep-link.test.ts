import { renderHook, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  handlePushDeepLink,
  type PushDeepLinkDeps,
  parsePushDeepLinkFromSearch,
  parsePushDeepLinkMessage
} from '../push-deep-link'

const {
  hostIdRef,
  hostListeners,
  openAgentChatMock,
  navigateToChatMock,
  navigateToWorkspaceRootMock,
  sessionsRef,
  tauriRef
} = vi.hoisted(() => ({
  hostIdRef: { current: null as string | null },
  hostListeners: new Set<(hostId: string | null) => void>(),
  openAgentChatMock: vi.fn(),
  navigateToChatMock: vi.fn(),
  navigateToWorkspaceRootMock: vi.fn(),
  sessionsRef: { current: {} as Record<string, { id: string }> },
  tauriRef: { current: false }
}))

vi.mock('../log-api', () => ({
  logFrontendError: vi.fn(() => Promise.resolve())
}))

vi.mock('../tauri-runtime', () => ({
  isTauriContext: () => tauriRef.current
}))

vi.mock('../acp-transport', () => ({
  getAcpTransport: () => ({
    getAuthenticatedHostId: () => hostIdRef.current,
    onAuthenticatedHostChange: (listener: (hostId: string | null) => void) => {
      hostListeners.add(listener)
      return () => {
        hostListeners.delete(listener)
      }
    }
  })
}))

vi.mock('../open-agent-chat', () => ({
  openAgentChatInOwnProject: (chatId: string, source: string) => openAgentChatMock(chatId, source)
}))

vi.mock('../router-navigate', () => ({
  navigateToChatSession: (chatId: string) => navigateToChatMock(chatId),
  navigateToWorkspaceRoot: () => navigateToWorkspaceRootMock()
}))

vi.mock('@/stores/acp-store', () => ({
  useAcpStore: {
    getState: () => ({ sessions: sessionsRef.current })
  }
}))

import { usePushDeepLink } from '@/hooks/use-push-deep-link'

function makeDeps(overrides: Partial<PushDeepLinkDeps> = {}): PushDeepLinkDeps {
  return {
    getAuthenticatedHostId: () => 'host-1',
    getStoredHostId: () => null,
    findSavedHostIdForOrigin: async () => null,
    hasSavedHost: async () => false,
    switchToSavedHost: vi.fn(),
    origin: 'https://troupe.example',
    isOnline: () => true,
    hasCachedSession: () => false,
    openCachedChat: vi.fn(),
    navigateToChat: vi.fn(),
    openHostHome: vi.fn(),
    ...overrides
  }
}

describe('push deep link helpers', () => {
  it('parses host and chat query parameters', () => {
    expect(parsePushDeepLinkFromSearch('?host=host-1&chat=chat-42')).toEqual({
      hostId: 'host-1',
      chatId: 'chat-42'
    })
    expect(parsePushDeepLinkFromSearch('?host=host%2F1&chat=chat%207')).toEqual({
      hostId: 'host/1',
      chatId: 'chat 7'
    })
    expect(parsePushDeepLinkFromSearch('')).toBeNull()
  })

  it('parses SW postMessage and refuses absolute external URLs', () => {
    expect(
      parsePushDeepLinkMessage({
        type: 'troupe:push-navigate',
        hostId: 'host-1',
        chatId: 'chat-9',
        url: '/?host=host-1&chat=chat-9'
      })
    ).toEqual({
      hostId: 'host-1',
      chatId: 'chat-9'
    })
    expect(
      parsePushDeepLinkMessage({
        type: 'troupe:push-navigate',
        url: 'https://evil.example/?host=host-1&chat=chat-9'
      })
    ).toBeNull()
    expect(
      parsePushDeepLinkMessage({
        type: 'troupe:push-navigate',
        url: '/\\evil.example/?host=host-1&chat=chat-9'
      })
    ).toBeNull()
    expect(
      parsePushDeepLinkMessage({
        type: 'troupe:push-navigate',
        url: '//evil.example/?host=host-1&chat=chat-9'
      })
    ).toBeNull()
    expect(parsePushDeepLinkMessage({ type: 'other', hostId: 'h', chatId: 'c' })).toBeNull()
  })

  it('opens the right chat when host matches the current host', async () => {
    const deps = makeDeps()

    const outcome = await handlePushDeepLink({ hostId: 'host-1', chatId: 'chat-7' }, deps)

    expect(outcome).toBe('navigated')
    expect(deps.navigateToChat).toHaveBeenCalledWith('chat-7')
  })

  it('opens a cached chat immediately even when offline', async () => {
    const deps = makeDeps({
      getAuthenticatedHostId: () => null,
      getStoredHostId: () => 'host-1',
      isOnline: () => false,
      hasCachedSession: (id) => id === 'chat-cached'
    })

    const outcome = await handlePushDeepLink({ hostId: 'host-1', chatId: 'chat-cached' }, deps)

    expect(outcome).toBe('opened-cached')
    expect(deps.openCachedChat).toHaveBeenCalledWith('chat-cached')
    expect(deps.navigateToChat).toHaveBeenCalledWith('chat-cached')
  })

  it('does not open the chat when host does not match an unknown host', async () => {
    const deps = makeDeps({ getAuthenticatedHostId: () => 'host-local' })

    const outcome = await handlePushDeepLink({ hostId: 'host-other', chatId: 'chat-9' }, deps)

    expect(outcome).toBe('host-mismatch')
    expect(deps.switchToSavedHost).not.toHaveBeenCalled()
    expect(deps.openCachedChat).not.toHaveBeenCalled()
    expect(deps.navigateToChat).not.toHaveBeenCalled()
  })

  it('switches to a matching saved host when deep link targets another saved host', async () => {
    const deps = makeDeps({
      getAuthenticatedHostId: () => 'host-local',
      hasSavedHost: async (id) => id === 'host-saved'
    })

    const outcome = await handlePushDeepLink({ hostId: 'host-saved', chatId: 'chat-9' }, deps)

    expect(outcome).toBe('switched-host')
    expect(deps.switchToSavedHost).toHaveBeenCalledWith('host-saved', 'chat-9')
    expect(deps.openCachedChat).not.toHaveBeenCalled()
    expect(deps.navigateToChat).not.toHaveBeenCalled()
  })

  it('switches to the saved host for a host-only device-paired deep link on another host', async () => {
    const deps = makeDeps({
      getAuthenticatedHostId: () => 'host-a',
      hasSavedHost: async (id) => id === 'host-b'
    })

    const outcome = await handlePushDeepLink({ hostId: 'host-b', chatId: null }, deps)

    expect(outcome).toBe('switched-host')
    expect(deps.switchToSavedHost).toHaveBeenCalledWith('host-b', null)
    expect(deps.openHostHome).not.toHaveBeenCalled()
    expect(deps.navigateToChat).not.toHaveBeenCalled()
  })

  it('opens the host home for a host-only device-paired deep link matching the current host', async () => {
    const deps = makeDeps({ getAuthenticatedHostId: () => 'host-b' })

    const outcome = await handlePushDeepLink({ hostId: 'host-b', chatId: null }, deps)

    expect(outcome).toBe('opened-host')
    expect(deps.openHostHome).toHaveBeenCalledTimes(1)
    expect(deps.navigateToChat).not.toHaveBeenCalled()
  })

  it('refuses a host-only device-paired deep link for an unknown host', async () => {
    const deps = makeDeps({ getAuthenticatedHostId: () => 'host-a' })

    const outcome = await handlePushDeepLink({ hostId: 'host-unknown', chatId: null }, deps)

    expect(outcome).toBe('host-mismatch')
    expect(deps.switchToSavedHost).not.toHaveBeenCalled()
    expect(deps.openHostHome).not.toHaveBeenCalled()
  })
})

describe('usePushDeepLink hook', () => {
  const originalLocation = window.location.href

  beforeEach(() => {
    vi.clearAllMocks()
    hostIdRef.current = null
    hostListeners.clear()
    sessionsRef.current = {}
    tauriRef.current = false
    window.localStorage.clear()
    window.history.replaceState(null, '', '/')
  })

  afterEach(() => {
    window.history.replaceState(null, '', originalLocation)
  })

  it('waits for host authentication on initial load deep link and opens the chat once host matches', async () => {
    window.history.replaceState(null, '', '/?host=host-1&chat=chat-boot')

    renderHook(() => usePushDeepLink())

    // Query params stay intact until host authentication settles so a reload cannot lose them.
    expect(window.location.search).toBe('?host=host-1&chat=chat-boot')
    expect(navigateToChatMock).not.toHaveBeenCalled()

    await waitFor(() => {
      expect(hostListeners.size).toBe(1)
    })

    hostIdRef.current = 'host-1'
    for (const listener of hostListeners) listener('host-1')

    await waitFor(() => {
      expect(navigateToChatMock).toHaveBeenCalledWith('chat-boot')
      expect(window.location.search).toBe('')
    })
  })

  it('opens the right chat on SW postMessage when host matches', async () => {
    hostIdRef.current = 'host-1'
    sessionsRef.current = { 'chat-live': { id: 'chat-live' } }
    const swListeners = new Set<(event: MessageEvent) => void>()
    const originalSw = navigator.serviceWorker
    Object.defineProperty(navigator, 'serviceWorker', {
      configurable: true,
      value: {
        addEventListener: (_type: string, fn: (event: MessageEvent) => void) => {
          swListeners.add(fn)
        },
        removeEventListener: (_type: string, fn: (event: MessageEvent) => void) => {
          swListeners.delete(fn)
        }
      }
    })

    try {
      renderHook(() => usePushDeepLink())

      for (const listener of swListeners) {
        listener({
          data: {
            type: 'troupe:push-navigate',
            hostId: 'host-1',
            chatId: 'chat-live',
            url: '/?host=host-1&chat=chat-live'
          }
        } as MessageEvent)
      }

      await waitFor(() => {
        expect(openAgentChatMock).toHaveBeenCalledWith('chat-live', 'push-deep-link')
        expect(navigateToChatMock).toHaveBeenCalledWith('chat-live')
      })
    } finally {
      Object.defineProperty(navigator, 'serviceWorker', {
        configurable: true,
        value: originalSw
      })
    }
  })
})
