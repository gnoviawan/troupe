import { renderHook, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { __resetHostAuthenticationForTesting, setActiveHostId } from '../host-context'
import {
  buildSavedHostDeepLinkUrl,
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
    expect(deps.openCachedChat).toHaveBeenCalledWith('chat-cached')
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
    __resetHostAuthenticationForTesting()
    __resetSavedHostsForTesting()
    hostIdRef.current = null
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
})
