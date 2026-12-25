import { renderHook, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useConnectionStatusStore } from '@/stores/connection-status-store'
import type { AcpConnectionState } from '../acp-transport'
import { __resetHostAuthenticationForTesting, setActiveHostId } from '../host-context'
import {
  createOfflineChatCache,
  type OfflineChat,
  type OfflineChatBackend
} from '../offline-chat-cache'
import {
  buildSavedHostDeepLinkUrl,
  clearPendingOfflineCachedChat,
  getPendingOfflineCachedChat,
  handleOfflineCachedDeepLinkFallback,
  handlePushDeepLink,
  LAST_HOST_ID_STORAGE_KEY,
  type PushDeepLinkDeps,
  parsePushDeepLinkFromSearch,
  parsePushDeepLinkMessage,
  pickSavedHostRouteUrl
} from '../push-deep-link'
import { __resetSavedHostsForTesting, type SavedHost, savedHostsStore } from '../saved-hosts'

const {
  hostIdRef,
  connectionStateRef,
  hostListeners,
  openAgentChatMock,
  chatOpenAskedMock,
  navigateToChatMock,
  navigateToWorkspaceRootMock,
  sessionsRef,
  tauriRef
} = vi.hoisted(() => ({
  hostIdRef: { current: null as string | null },
  connectionStateRef: { current: 'connecting' as AcpConnectionState },
  hostListeners: new Set<(hostId: string | null) => void>(),
  openAgentChatMock: vi.fn(),
  chatOpenAskedMock: vi.fn(),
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
    getConnectionState: () => connectionStateRef.current,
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

vi.mock('../chat-open-timing', () => ({ chatOpenAsked: chatOpenAskedMock }))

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
    findSavedHostRouteUrl: async () => null,
    navigateToSavedHost: vi.fn(),
    origin: 'https://troupe.example',
    isOnline: () => true,
    hasCachedSession: () => false,
    openCachedChat: vi.fn(),
    navigateToChat: vi.fn(),
    openHostHome: vi.fn(),
    ...overrides
  }
}

function makeSavedHost(overrides: Partial<SavedHost> = {}): SavedHost {
  return {
    id: 'host-b',
    displayName: 'Host B',
    publicSpki: 'spki-b',
    archived: false,
    routes: [
      {
        url: 'https://host-b.example',
        kind: 'tunnel',
        source: 'advertised',
        firstSeenAt: 1000,
        lastSeenAt: 2000
      }
    ],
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

  it('waits for authenticated host while online instead of trusting stored host ids', async () => {
    const deps = makeDeps({
      getAuthenticatedHostId: () => null,
      getStoredHostId: () => 'host-1',
      findSavedHostIdForOrigin: async () => 'host-1',
      isOnline: () => true
    })

    const outcome = await handlePushDeepLink({ hostId: 'host-1', chatId: 'chat-7' }, deps)

    expect(outcome).toBe('pending-host')
    expect(deps.openCachedChat).not.toHaveBeenCalled()
    expect(deps.navigateToChat).not.toHaveBeenCalled()
    expect(deps.navigateToSavedHost).not.toHaveBeenCalled()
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
    expect(deps.openCachedChat).toHaveBeenCalledWith('chat-cached', 'host-1')
    expect(deps.navigateToChat).toHaveBeenCalledWith('chat-cached')
  })

  it('does not open the chat when host does not match an unknown host', async () => {
    const deps = makeDeps({ getAuthenticatedHostId: () => 'host-local' })

    const outcome = await handlePushDeepLink({ hostId: 'host-other', chatId: 'chat-9' }, deps)

    expect(outcome).toBe('host-mismatch')
    expect(deps.navigateToSavedHost).not.toHaveBeenCalled()
    expect(deps.openCachedChat).not.toHaveBeenCalled()
    expect(deps.navigateToChat).not.toHaveBeenCalled()
  })

  it('navigates to a distinct saved host route when deep link targets another saved host', async () => {
    const deps = makeDeps({
      getAuthenticatedHostId: () => 'host-local',
      origin: 'https://host-local.example',
      findSavedHostRouteUrl: async (id, excludeOrigin) =>
        id === 'host-saved' && excludeOrigin === 'https://host-local.example'
          ? 'https://host-saved.example'
          : null
    })

    const outcome = await handlePushDeepLink({ hostId: 'host-saved', chatId: 'chat-9' }, deps)

    expect(outcome).toBe('switched-host')
    expect(deps.navigateToSavedHost).toHaveBeenCalledWith(
      'https://host-saved.example/?host=host-saved&chat=chat-9'
    )
    expect(deps.openCachedChat).not.toHaveBeenCalled()
    expect(deps.navigateToChat).not.toHaveBeenCalled()
  })

  it('refuses cross-host deep link when the target host has no route distinct from the current origin', async () => {
    const deps = makeDeps({
      getAuthenticatedHostId: () => 'host-a',
      origin: 'https://shared-tunnel.example',
      findSavedHostRouteUrl: async () => 'https://shared-tunnel.example'
    })

    const outcome = await handlePushDeepLink({ hostId: 'host-b', chatId: 'chat-9' }, deps)

    expect(outcome).toBe('host-mismatch')
    expect(deps.navigateToSavedHost).not.toHaveBeenCalled()
    expect(deps.navigateToChat).not.toHaveBeenCalled()
  })

  it('navigates to a distinct saved route for a host-only device-paired deep link on another host', async () => {
    const deps = makeDeps({
      getAuthenticatedHostId: () => 'host-a',
      origin: 'https://host-a.example',
      findSavedHostRouteUrl: async (id) => (id === 'host-b' ? 'https://host-b.example' : null)
    })

    const outcome = await handlePushDeepLink({ hostId: 'host-b', chatId: null }, deps)

    expect(outcome).toBe('switched-host')
    expect(deps.navigateToSavedHost).toHaveBeenCalledWith('https://host-b.example/?host=host-b')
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
    expect(deps.navigateToSavedHost).not.toHaveBeenCalled()
    expect(deps.openHostHome).not.toHaveBeenCalled()
  })

  it('pickSavedHostRouteUrl excludes the current origin, prefers HTTPS and recent hints, and ignores archived hosts', () => {
    const host = makeSavedHost({
      routes: [
        {
          url: 'https://reassigned.example',
          kind: 'tunnel',
          source: 'advertised',
          firstSeenAt: 1000,
          lastSeenAt: 5000
        },
        {
          url: 'http://192.168.1.20:3123',
          kind: 'lan',
          source: 'advertised',
          firstSeenAt: 1000,
          lastSeenAt: 6000
        },
        {
          url: 'https://host-b.ts.net',
          kind: 'tailnet',
          source: 'advertised',
          firstSeenAt: 1000,
          lastSeenAt: 3000
        },
        {
          url: 'https://host-b-tunnel.example',
          kind: 'tunnel',
          source: 'advertised',
          firstSeenAt: 1000,
          lastSeenAt: 4000
        }
      ],
      networkHints: [{ epoch: 1, routeUrl: 'https://host-b-tunnel.example', lastSuccessAt: 7000 }]
    })

    expect(pickSavedHostRouteUrl(host, 'https://reassigned.example')).toBe(
      'https://host-b-tunnel.example'
    )
    expect(pickSavedHostRouteUrl({ ...host, networkHints: [] }, 'https://reassigned.example')).toBe(
      'https://host-b.ts.net'
    )
    expect(pickSavedHostRouteUrl({ ...host, archived: true }, 'https://reassigned.example')).toBe(
      null
    )
    expect(
      pickSavedHostRouteUrl(
        makeSavedHost({
          routes: [
            {
              url: 'https://reassigned.example',
              kind: 'tunnel',
              source: 'advertised',
              firstSeenAt: 1000,
              lastSeenAt: 5000
            }
          ]
        }),
        'https://reassigned.example'
      )
    ).toBeNull()
    expect(buildSavedHostDeepLinkUrl('https://host-b.ts.net', 'host/b', 'chat 9')).toBe(
      'https://host-b.ts.net/?host=host%2Fb&chat=chat%209'
    )
  })

  it('handleOfflineCachedDeepLinkFallback opens a cached matching-host chat and never consumes cross-host targets', async () => {
    const matchingDeps = makeDeps({
      getAuthenticatedHostId: () => null,
      getStoredHostId: () => 'host-1',
      isOnline: () => true,
      hasCachedSession: (id) => id === 'chat-cached'
    })

    expect(
      await handleOfflineCachedDeepLinkFallback(
        { hostId: 'host-1', chatId: 'chat-cached' },
        matchingDeps
      )
    ).toBe('opened-cached')
    expect(matchingDeps.openCachedChat).toHaveBeenCalledWith('chat-cached', 'host-1')
    expect(matchingDeps.navigateToChat).toHaveBeenCalledWith('chat-cached')

    const crossHostDeps = makeDeps({
      getAuthenticatedHostId: () => null,
      getStoredHostId: () => 'host-1',
      isOnline: () => true,
      hasCachedSession: (id) => id === 'chat-cached'
    })

    expect(
      await handleOfflineCachedDeepLinkFallback(
        { hostId: 'host-other', chatId: 'chat-cached' },
        crossHostDeps
      )
    ).toBe('pending-host')
    expect(crossHostDeps.openCachedChat).not.toHaveBeenCalled()
    expect(crossHostDeps.navigateToChat).not.toHaveBeenCalled()
    expect(crossHostDeps.navigateToSavedHost).not.toHaveBeenCalled()
  })
})

describe('usePushDeepLink hook', () => {
  const originalLocation = window.location

  function mockBrowserLocation(initialHref: string) {
    let current = new URL(initialHref)
    const assign = vi.fn((next: string) => {
      current = new URL(next, current.href)
    })
    const reload = vi.fn()
    const replaceState = vi
      .spyOn(window.history, 'replaceState')
      .mockImplementation((_s, _t, u) => {
        if (typeof u === 'string') {
          current = new URL(u, current.href)
        }
      })
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: {
        get href() {
          return current.href
        },
        get origin() {
          return current.origin
        },
        get pathname() {
          return current.pathname
        },
        get search() {
          return current.search
        },
        get hash() {
          return current.hash
        },
        assign,
        reload
      }
    })
    return {
      assign,
      reload,
      restore: () => {
        replaceState.mockRestore()
        Object.defineProperty(window, 'location', {
          configurable: true,
          value: originalLocation
        })
      }
    }
  }

  beforeEach(() => {
    vi.clearAllMocks()
    clearPendingOfflineCachedChat()
    __resetHostAuthenticationForTesting()
    __resetSavedHostsForTesting()
    hostIdRef.current = null
    connectionStateRef.current = 'connecting'
    useConnectionStatusStore.setState({
      controlChannel: 'connecting',
      terminalChannel: 'connected'
    })
    hostListeners.clear()
    sessionsRef.current = {}
    tauriRef.current = false
    window.localStorage.clear()
    window.sessionStorage.clear()
    window.history.replaceState(null, '', '/')
  })

  afterEach(() => {
    Object.defineProperty(window, 'location', {
      configurable: true,
      value: originalLocation
    })
    window.history.replaceState(null, '', '/')
  })

  it('waits for host authentication on initial load deep link and opens the chat once host matches', async () => {
    window.history.replaceState(null, '', '/?host=host-1&chat=chat-boot')
    // Even if storage already remembers host-1, online load must wait for live authentication.
    window.localStorage.setItem(LAST_HOST_ID_STORAGE_KEY, 'host-1')
    setActiveHostId('host-1')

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
    expect(chatOpenAskedMock).toHaveBeenCalledExactlyOnceWith('chat-boot')
  })

  it('navigates to target host route after reassigned-origin auth and opens chat once target host authenticates', async () => {
    await savedHostsStore().upsertHost(
      { id: 'host-b', displayName: 'Host B', publicSpki: 'spki-b', generation: 1 },
      [
        { url: 'https://tunnel.example', kind: 'tunnel' },
        { url: 'https://host-b.ts.net', kind: 'tailnet' }
      ]
    )
    window.localStorage.setItem(LAST_HOST_ID_STORAGE_KEY, 'host-b')
    setActiveHostId('host-b')

    const phase1Loc = mockBrowserLocation('https://tunnel.example/?host=host-b&chat=chat-9')
    try {
      const phase1 = renderHook(() => usePushDeepLink())

      // Pre-auth: stale stored host-b must NOT cause premature consumption or param stripping.
      await waitFor(() => {
        expect(hostListeners.size).toBe(1)
      })
      expect(window.location.search).toBe('?host=host-b&chat=chat-9')
      expect(navigateToChatMock).not.toHaveBeenCalled()
      expect(phase1Loc.assign).not.toHaveBeenCalled()
      expect(phase1Loc.reload).not.toHaveBeenCalled()

      // Live handshake identifies host-a on the reassigned tunnel origin.
      hostIdRef.current = 'host-a'
      for (const listener of hostListeners) listener('host-a')

      await waitFor(() => {
        expect(phase1Loc.assign).toHaveBeenCalledTimes(1)
        expect(phase1Loc.assign).toHaveBeenCalledWith(
          'https://host-b.ts.net/?host=host-b&chat=chat-9'
        )
      })
      expect(phase1Loc.reload).not.toHaveBeenCalled()
      expect(navigateToChatMock).not.toHaveBeenCalled()
      phase1.unmount()
    } finally {
      phase1Loc.restore()
    }

    // Phase 2: browser now loads the target host's own origin with the preserved deep link.
    hostIdRef.current = null
    hostListeners.clear()
    const phase2Loc = mockBrowserLocation('https://host-b.ts.net/?host=host-b&chat=chat-9')
    try {
      const phase2 = renderHook(() => usePushDeepLink())

      await waitFor(() => {
        expect(hostListeners.size).toBe(1)
      })
      expect(window.location.search).toBe('?host=host-b&chat=chat-9')
      expect(navigateToChatMock).not.toHaveBeenCalled()

      hostIdRef.current = 'host-b'
      for (const listener of hostListeners) listener('host-b')

      await waitFor(() => {
        expect(navigateToChatMock).toHaveBeenCalledWith('chat-9')
        expect(window.location.search).toBe('')
      })
      expect(phase2Loc.assign).not.toHaveBeenCalled()
      expect(phase2Loc.reload).not.toHaveBeenCalled()
      phase2.unmount()
    } finally {
      phase2Loc.restore()
    }
  })

  it('refuses a stale push target on a reassigned origin without reloading when target has no other route', async () => {
    await savedHostsStore().upsertHost(
      { id: 'host-b', displayName: 'Host B', publicSpki: 'spki-b', generation: 1 },
      [{ url: 'https://tunnel.example', kind: 'tunnel' }]
    )
    window.localStorage.setItem(LAST_HOST_ID_STORAGE_KEY, 'host-b')
    setActiveHostId('host-b')

    const loc = mockBrowserLocation('https://tunnel.example/?host=host-b&chat=chat-9')
    try {
      const { unmount } = renderHook(() => usePushDeepLink())

      await waitFor(() => {
        expect(hostListeners.size).toBe(1)
      })
      expect(window.location.search).toBe('?host=host-b&chat=chat-9')

      hostIdRef.current = 'host-a'
      for (const listener of hostListeners) listener('host-a')

      await waitFor(() => {
        expect(window.location.search).toBe('')
      })
      expect(loc.assign).not.toHaveBeenCalled()
      expect(loc.reload).not.toHaveBeenCalled()
      expect(navigateToChatMock).not.toHaveBeenCalled()
      unmount()
    } finally {
      loc.restore()
    }
  })

  it('opens the right chat on SW postMessage when host matches and acknowledges the reply port', async () => {
    hostIdRef.current = 'host-1'
    sessionsRef.current = { 'chat-live': { id: 'chat-live' } }
    const swListeners = new Set<(event: MessageEvent) => void>()
    const originalSw = navigator.serviceWorker
    const replyPort = { postMessage: vi.fn() }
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
          },
          ports: [replyPort]
        } as unknown as MessageEvent)
      }

      expect(replyPort.postMessage).toHaveBeenCalledWith({ type: 'troupe:push-navigate-ack' })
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

  it('falls back to a cached chat within bounded time when navigator.onLine is true but host never authenticates, and preserves reconnect', async () => {
    window.localStorage.setItem(LAST_HOST_ID_STORAGE_KEY, 'host-1')
    sessionsRef.current = { 'chat-cached': { id: 'chat-cached' } }
    window.history.replaceState(null, '', '/?host=host-1&chat=chat-cached')

    const { unmount } = renderHook(() => usePushDeepLink({ authFallbackTimeoutMs: 30 }))

    // Before the bounded wait expires, we wait for live auth.
    expect(openAgentChatMock).not.toHaveBeenCalled()
    expect(navigateToChatMock).not.toHaveBeenCalled()
    expect(window.location.search).toBe('?host=host-1&chat=chat-cached')

    await waitFor(() => {
      expect(openAgentChatMock).toHaveBeenCalledTimes(1)
      expect(openAgentChatMock).toHaveBeenCalledWith('chat-cached', 'push-deep-link')
      expect(navigateToChatMock).toHaveBeenCalledTimes(1)
      expect(navigateToChatMock).toHaveBeenCalledWith('chat-cached')
    })
    // URL params stay intact until live auth confirms host identity.
    expect(window.location.search).toBe('?host=host-1&chat=chat-cached')

    // When the host later comes back online and authenticates as host-1, params
    // are cleaned up without opening the chat a second time.
    hostIdRef.current = 'host-1'
    for (const listener of hostListeners) listener('host-1')

    await waitFor(() => {
      expect(window.location.search).toBe('')
    })
    expect(openAgentChatMock).toHaveBeenCalledTimes(1)
    expect(navigateToChatMock).toHaveBeenCalledTimes(1)
    unmount()
  })

  it('opens cached chat immediately when host enters host-offline while online, without consuming cross-host targets', async () => {
    await savedHostsStore().upsertHost(
      { id: 'host-b', displayName: 'Host B', publicSpki: 'spki-b', generation: 1 },
      [{ url: 'https://host-b.ts.net', kind: 'tailnet' }]
    )
    window.localStorage.setItem(LAST_HOST_ID_STORAGE_KEY, 'host-a')
    sessionsRef.current = { 'chat-cached': { id: 'chat-cached' } }

    const loc = mockBrowserLocation('https://tunnel.example/?host=host-b&chat=chat-cached')
    try {
      const { unmount } = renderHook(() => usePushDeepLink({ authFallbackTimeoutMs: 5_000 }))
      await waitFor(() => {
        expect(hostListeners.size).toBe(1)
      })

      // Host connection fails while browser is online: cross-host target must NOT be consumed.
      connectionStateRef.current = 'host-offline'
      useConnectionStatusStore.setState({ controlChannel: 'host-offline' })

      await new Promise((resolve) => setTimeout(resolve, 20))
      expect(openAgentChatMock).not.toHaveBeenCalled()
      expect(navigateToChatMock).not.toHaveBeenCalled()
      expect(loc.assign).not.toHaveBeenCalled()
      expect(window.location.search).toBe('?host=host-b&chat=chat-cached')

      // Once host-a recovers and authenticates, cross-host navigation proceeds.
      hostIdRef.current = 'host-a'
      for (const listener of hostListeners) listener('host-a')

      await waitFor(() => {
        expect(loc.assign).toHaveBeenCalledWith(
          'https://host-b.ts.net/?host=host-b&chat=chat-cached'
        )
      })
      unmount()
    } finally {
      loc.restore()
    }
  })

  it('persists last authenticated host outside push dispatch so a cold offline restart resolves cached chat', async () => {
    // Phase 1: ordinary online session at / (no push deep link in URL).
    window.history.replaceState(null, '', '/')
    const online = renderHook(() => usePushDeepLink())

    await waitFor(() => {
      expect(hostListeners.size).toBe(1)
    })
    hostIdRef.current = 'host-1'
    for (const listener of hostListeners) listener('host-1')

    expect(window.localStorage.getItem(LAST_HOST_ID_STORAGE_KEY)).toBe('host-1')
    online.unmount()

    // Phase 2: cold browser/PWA restart while offline (sessionStorage cleared,
    // no live host, ambiguous saved-host routes on this origin).
    __resetHostAuthenticationForTesting()
    window.sessionStorage.clear()
    hostIdRef.current = null
    hostListeners.clear()
    sessionsRef.current = { 'chat-cold': { id: 'chat-cold' } }
    await savedHostsStore().upsertHost(
      { id: 'host-stale', displayName: 'Host Stale', publicSpki: 'spki-s', generation: 1 },
      [{ url: window.location.origin, kind: 'tunnel' }]
    )
    await savedHostsStore().upsertHost(
      { id: 'host-1', displayName: 'Host 1', publicSpki: 'spki-1', generation: 1 },
      [{ url: window.location.origin, kind: 'tunnel' }]
    )

    const onLineDescriptor = Object.getOwnPropertyDescriptor(navigator, 'onLine')
    Object.defineProperty(navigator, 'onLine', { configurable: true, value: false })
    window.history.replaceState(null, '', '/?host=host-1&chat=chat-cold')
    try {
      const offline = renderHook(() => usePushDeepLink())
      await waitFor(() => {
        expect(openAgentChatMock).toHaveBeenCalledWith('chat-cold', 'push-deep-link')
        expect(navigateToChatMock).toHaveBeenCalledWith('chat-cold')
      })
      offline.unmount()
    } finally {
      if (onLineDescriptor) {
        Object.defineProperty(navigator, 'onLine', onLineDescriptor)
      } else {
        Object.defineProperty(navigator, 'onLine', { configurable: true, value: true })
      }
    }
  })

  it('opens durable offlineChatCache chat after a cold online restart with empty useAcpStore.sessions when host is down', async () => {
    const rows = new Map<string, OfflineChat>()
    const backend: OfflineChatBackend = {
      all: async () => [...rows.values()],
      put: async (row) => {
        rows.set(`${row.hostId}/${row.chatId}`, row)
      },
      delete: async (hostId, chatId) => {
        rows.delete(`${hostId}/${chatId}`)
      }
    }
    const durableCache = createOfflineChatCache(async () => backend)
    await durableCache.put('host-1', 'chat-idb-only', {
      metadata: {
        id: 'chat-idb-only',
        title: 'Cached deploy check',
        lastActivityAt: 1_700_000_000_000
      },
      messages: [
        { id: 'm1', role: 'agent', blocks: [{ type: 'text', text: 'Deploy finished cleanly.' }] }
      ]
    })

    // Cold restart: empty in-memory sessions, browser online, host unreachable.
    sessionsRef.current = {}
    window.localStorage.setItem(LAST_HOST_ID_STORAGE_KEY, 'host-1')
    window.history.replaceState(null, '', '/?host=host-1&chat=chat-idb-only')

    const { unmount } = renderHook(() =>
      usePushDeepLink({ authFallbackTimeoutMs: 30, chatCache: durableCache })
    )

    expect(getPendingOfflineCachedChat()).toBeNull()
    expect(navigateToChatMock).not.toHaveBeenCalled()

    await waitFor(() => {
      expect(getPendingOfflineCachedChat()).toEqual({
        hostId: 'host-1',
        chatId: 'chat-idb-only'
      })
      expect(navigateToChatMock).toHaveBeenCalledWith('chat-idb-only')
    })
    // In-memory store was empty, so we did not rely on sessionsRef.
    expect(openAgentChatMock).not.toHaveBeenCalled()
    expect(window.location.search).toBe('?host=host-1&chat=chat-idb-only')

    // Once host-1 later authenticates, offline override clears and URL params are consumed.
    hostIdRef.current = 'host-1'
    for (const listener of hostListeners) listener('host-1')

    await waitFor(() => {
      expect(getPendingOfflineCachedChat()).toBeNull()
      expect(window.location.search).toBe('')
    })
    unmount()
  })

  it('opens durable offlineChatCache chat on cold offline restart with empty useAcpStore.sessions', async () => {
    const rows = new Map<string, OfflineChat>()
    const backend: OfflineChatBackend = {
      all: async () => [...rows.values()],
      put: async (row) => {
        rows.set(`${row.hostId}/${row.chatId}`, row)
      },
      delete: async (hostId, chatId) => {
        rows.delete(`${hostId}/${chatId}`)
      }
    }
    const durableCache = createOfflineChatCache(async () => backend)
    await durableCache.put('host-1', 'chat-cold-idb', {
      metadata: { id: 'chat-cold-idb', title: 'Cold cached chat' },
      messages: [{ id: 'm1', role: 'agent', blocks: [{ type: 'text', text: 'Saved offline.' }] }]
    })

    sessionsRef.current = {}
    window.localStorage.setItem(LAST_HOST_ID_STORAGE_KEY, 'host-1')
    const onLineDescriptor = Object.getOwnPropertyDescriptor(navigator, 'onLine')
    Object.defineProperty(navigator, 'onLine', { configurable: true, value: false })
    window.history.replaceState(null, '', '/?host=host-1&chat=chat-cold-idb')
    try {
      const { unmount } = renderHook(() => usePushDeepLink({ chatCache: durableCache }))
      await waitFor(() => {
        expect(getPendingOfflineCachedChat()).toEqual({
          hostId: 'host-1',
          chatId: 'chat-cold-idb'
        })
        expect(navigateToChatMock).toHaveBeenCalledWith('chat-cold-idb')
      })
      expect(openAgentChatMock).not.toHaveBeenCalled()
      unmount()
    } finally {
      if (onLineDescriptor) {
        Object.defineProperty(navigator, 'onLine', onLineDescriptor)
      } else {
        Object.defineProperty(navigator, 'onLine', { configurable: true, value: true })
      }
    }
  })
})
