import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { hostKey } from '@/lib/host-context'
import { DESKTOP_LOCAL_ONLY_NOTE, OFFLINE_SAVED_CHATS_LABEL } from '@/lib/host-management'
import {
  createOfflineChatCache,
  type OfflineChat,
  type OfflineChatBackend
} from '@/lib/offline-chat-cache'
import { createSavedHostStore, type SavedHost, type SavedHostsBackend } from '@/lib/saved-hosts'
import type { FleetHostRecord } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { useConnectionStatusStore, useShownConnectionStore } from '@/stores/connection-status-store'
import { useSettingsModalStore } from '@/stores/settings-modal-store'
import { HostSwitcher, type HostSwitcherProps } from '../HostSwitcher'
import { PICKER_FLEET_REFRESH_MS } from '../use-host-picker'

const { mockSwitchHost, mockRetryHostOffline, mockLog, mockOpenExternal } = vi.hoisted(() => ({
  mockSwitchHost: vi.fn(),
  mockRetryHostOffline: vi.fn(),
  mockLog: vi.fn(() => Promise.resolve()),
  mockOpenExternal: vi.fn(async () => ({ success: true, data: undefined }))
}))

vi.mock('@/lib/log-api', () => ({ logFrontendError: mockLog }))
vi.mock('@/lib/tauri-opener-api', () => ({
  openerApi: {
    openUrlWithSystemBrowser: mockOpenExternal
  }
}))
vi.mock('@/lib/host-context', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/host-context')>()
  return {
    ...actual,
    switchHost: mockSwitchHost
  }
})
vi.mock('@/stores/connection-status-store', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/stores/connection-status-store')>()
  return {
    ...actual,
    retryHostOffline: mockRetryHostOffline
  }
})

const NOW = 1_700_000_000_000

function createMemoryHostsBackend(): SavedHostsBackend & { map: Map<string, SavedHost> } {
  const map = new Map<string, SavedHost>()
  return {
    map,
    async getAll() {
      return [...map.values()].map((h) => JSON.parse(JSON.stringify(h)) as SavedHost)
    },
    async put(host) {
      map.set(host.id, JSON.parse(JSON.stringify(host)) as SavedHost)
    },
    async delete(id) {
      map.delete(id)
    },
    async clear() {
      map.clear()
    }
  }
}

function createMemoryChatBackend(): {
  rows: Map<string, OfflineChat>
  backend: OfflineChatBackend
} {
  const rows = new Map<string, OfflineChat>()
  return {
    rows,
    backend: {
      all: async () => [...rows.values()],
      put: async (row) => {
        rows.set(`${row.hostId}/${row.chatId}`, row)
      },
      delete: async (hostId, chatId) => {
        rows.delete(`${hostId}/${chatId}`)
      }
    }
  }
}

async function seedTwoHosts() {
  const hostsBackend = createMemoryHostsBackend()
  const hostsStore = createSavedHostStore(hostsBackend)
  await hostsStore.upsertHost(
    {
      id: 'host-alpha',
      displayName: 'Home Studio',
      publicSpki: 'spki-alpha',
      generation: 1
    },
    [{ url: 'https://alpha.example.com', kind: 'tunnel', source: 'advertised' }],
    NOW - 120_000
  )
  await hostsStore.upsertHost(
    {
      id: 'host-beta',
      displayName: 'Cloud Box',
      publicSpki: 'spki-beta',
      generation: 1
    },
    [{ url: 'https://beta.example.com', kind: 'tunnel', source: 'advertised' }],
    NOW - 300_000
  )

  const chatBacking = createMemoryChatBackend()
  const chatCache = createOfflineChatCache(async () => chatBacking.backend)
  return { hostsBackend, hostsStore, chatBacking, chatCache }
}

function renderSwitcher(props: HostSwitcherProps) {
  return render(
    <TooltipProvider>
      <HostSwitcher now={NOW} {...props} />
    </TooltipProvider>
  )
}

async function openPopover() {
  fireEvent.click(screen.getByRole('button', { name: /^Switch host: / }))
  return screen.findByRole('list', { name: 'Saved hosts' })
}

beforeEach(() => {
  vi.clearAllMocks()
  localStorage.clear()
  sessionStorage.clear()
  useConnectionStatusStore.setState({ controlChannel: 'connected', terminalChannel: 'connected' })
  useShownConnectionStore.setState({ controlChannel: 'connected', terminalChannel: 'connected' })
})

afterEach(() => {
  localStorage.clear()
  sessionStorage.clear()
  useTroupeConnectStore.setState({ hostStatus: null, fleetHosts: [] })
})

const fleet = (over: Partial<FleetHostRecord>): FleetHostRecord => ({
  hostId: 'h',
  displayName: 'h',
  publicSpki: 'spki',
  e2eeOnly: false,
  online: true,
  relayConnected: true,
  lastSeenAtMs: NOW - 3 * 3_600_000,
  managedHostname: null,
  routes: [],
  repos: [],
  ...over
})

/** Troupe Connect's view of this computer and the account's computers. */
function connectKnows(
  thisHost: { hostId: string; displayName: string; e2eeOnly?: boolean },
  hosts: FleetHostRecord[]
): void {
  useTroupeConnectStore.setState({
    hostStatus: {
      connectUrl: 'https://connect.usetroupe.dev',
      linked: true,
      relayConnected: true,
      workspaceRoot: '/w',
      e2eeOnly: false,
      ...thisHost
    },
    fleetHosts: hosts
  })
}

describe('HostSwitcher: one name, one status word (#2840 spec section 6)', () => {
  it('desktop: this computer once, under its name with a This computer tag, and drops the saved copy', async () => {
    const { hostsStore, hostsBackend, chatCache } = await seedTwoHosts()
    connectKnows({ hostId: 'host-alpha', displayName: 'HOME' }, [])
    renderSwitcher({ hostsStore, chatCache, activeHostId: 'local', isDesktop: true })

    const list = await openPopover()
    await waitFor(() => expect(within(list).getAllByRole('listitem')).toHaveLength(2))
    const items = within(list).getAllByRole('listitem')
    expect(items[0]).toHaveAttribute('data-host-id', 'local')
    expect(within(items[0]).getByText('HOME')).toBeInTheDocument()
    expect(within(items[0]).getByText('This computer')).toBeInTheDocument()
    expect(items[1]).toHaveAttribute('data-host-id', 'host-beta')
    // The saved copy of this computer is deleted at the source, with a log line.
    await waitFor(() => expect(hostsBackend.map.has('host-alpha')).toBe(false))
    expect(mockLog).toHaveBeenCalledWith(
      expect.objectContaining({
        message: '[host-switcher] dropped saved host host-alpha: it is this computer'
      })
    )
  })

  it('orders online A–Z then offline A–Z with the vocabulary words and a lock for E2EE only', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()
    await hostsStore.upsertHost(
      { id: 'host-gamma', displayName: 'build-box', publicSpki: 'spki-g', generation: 1 },
      [],
      NOW - 60_000
    )
    await hostsStore.upsertHost(
      { id: 'host-delta', displayName: 'studio-mac', publicSpki: 'spki-d', generation: 1 },
      [],
      NOW - 60_000
    )
    connectKnows({ hostId: 'host-local', displayName: 'HOME' }, [
      fleet({ hostId: 'host-alpha', online: false, lastSeenAtMs: NOW - 3 * 3_600_000 }),
      fleet({ hostId: 'host-beta', online: false }),
      fleet({ hostId: 'host-gamma', online: true }),
      fleet({ hostId: 'host-delta', online: true, e2eeOnly: true })
    ])
    renderSwitcher({ hostsStore, chatCache, activeHostId: 'local', isDesktop: true })

    const list = await openPopover()
    await waitFor(() => expect(within(list).getAllByRole('listitem')).toHaveLength(5))
    const items = within(list).getAllByRole('listitem')
    expect(items.map((item) => item.getAttribute('data-host-id'))).toEqual([
      'local',
      'host-gamma',
      'host-delta',
      'host-beta',
      'host-alpha'
    ])
    expect(within(items[1]).getByText(/^Online/)).toBeInTheDocument()
    expect(within(items[2]).getByLabelText('End-to-end encrypted only')).toBeInTheDocument()
    expect(within(items[4]).getByText(/^Offline · Last seen 2m/)).toBeInTheDocument()
    // The route never leaks into the status word.
    expect(list.textContent).not.toMatch(/Online · Cloud|Encrypted relay|Active/)
  })

  it('web: the host serving the page carries This window, and its saved copy is hidden', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()
    connectKnows({ hostId: 'host-alpha', displayName: 'HOME' }, [])
    renderSwitcher({ hostsStore, chatCache, activeHostId: 'local', isDesktop: false })

    const list = await openPopover()
    await waitFor(() => expect(within(list).getAllByRole('listitem')).toHaveLength(2))
    const items = within(list).getAllByRole('listitem')
    expect(within(items[0]).getByText('HOME')).toBeInTheDocument()
    expect(within(items[0]).getByText('This window')).toBeInTheDocument()
    expect(items[1]).toHaveAttribute('data-host-id', 'host-beta')
  })

  it('re-reads the fleet when it opens and every 30 s while open (#2859 review)', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      const refresh = vi.fn(async () => {})
      const { hostsStore, chatCache } = await seedTwoHosts()
      useTroupeConnectStore.setState({
        refresh,
        session: {
          connectUrl: 'https://connect.usetroupe.dev',
          sessionToken: 't',
          issuerPublicSpki: 's',
          user: { githubUserId: 1, githubLogin: 'ana-dev', avatarUrl: null }
        }
      })
      renderSwitcher({ hostsStore, chatCache, activeHostId: 'local', isDesktop: true })
      expect(refresh).not.toHaveBeenCalled()
      await openPopover()
      expect(refresh).toHaveBeenCalledTimes(1)
      await act(async () => {
        vi.advanceTimersByTime(PICKER_FLEET_REFRESH_MS)
      })
      expect(refresh).toHaveBeenCalledTimes(2)
    } finally {
      vi.useRealTimers()
      useTroupeConnectStore.setState({ session: null })
    }
  })

  it('titles the list Computers and links to Remote access settings', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()
    renderSwitcher({ hostsStore, chatCache, activeHostId: 'local', isDesktop: true })

    await openPopover()
    expect(screen.getByText('Computers')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Remote access settings' }))
    expect(useSettingsModalStore.getState().view).toBe('app')
  })
})

describe('HostSwitcher', () => {
  it('renders two saved hosts with the active one marked and shows online and last-seen states', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()

    renderSwitcher({
      hostsStore,
      chatCache,
      activeHostId: 'host-alpha',
      isDesktop: false
    })

    const list = await openPopover()
    const items = within(list).getAllByRole('listitem')
    expect(items).toHaveLength(2)

    const alphaItem = items[0]
    expect(alphaItem).toHaveAttribute('data-host-id', 'host-alpha')
    expect(alphaItem).toHaveAttribute('data-active', 'true')
    expect(within(alphaItem).getByText('Home Studio')).toBeInTheDocument()
    // The picked row is neutral (bg-foreground/10): no "Active" tag, no tick.
    expect(within(alphaItem).queryByText('Active')).toBeNull()
    expect(alphaItem.className).toContain('bg-foreground/10')
    expect(within(alphaItem).getByText('Online')).toBeInTheDocument()
    expect(within(alphaItem).getByRole('button', { name: /^Home Studio/ })).toHaveAttribute(
      'aria-current',
      'true'
    )

    const betaItem = items[1]
    expect(betaItem).toHaveAttribute('data-host-id', 'host-beta')
    expect(betaItem).not.toHaveAttribute('data-active')
    expect(within(betaItem).getByText('Cloud Box')).toBeInTheDocument()
    expect(within(betaItem).getByText('Last seen 5m')).toBeInTheDocument()
    expect(within(betaItem).getByRole('button', { name: /^Cloud Box/ })).not.toHaveAttribute(
      'aria-current'
    )
  })

  it('selecting another host calls switchHost with its id exactly once', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()

    renderSwitcher({
      hostsStore,
      chatCache,
      activeHostId: 'host-alpha',
      isDesktop: false
    })

    const list = await openPopover()
    fireEvent.click(within(list).getByRole('button', { name: /^Cloud Box/ }))

    expect(mockSwitchHost).toHaveBeenCalledTimes(1)
    expect(mockSwitchHost).toHaveBeenCalledWith('host-beta')
  })

  it('shows "This computer" first on desktop, explains browser scope, and uses route racing before opening in browser', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()
    await hostsStore.mergeRoutes(
      'host-beta',
      [
        { url: 'http://192.168.1.99:8080', kind: 'lan', source: 'advertised' },
        { url: 'https://beta.example.com', kind: 'tunnel', source: 'advertised' }
      ],
      NOW - 10_000
    )
    const selectDesktopRoute = vi.fn(async () => 'https://beta.example.com')

    renderSwitcher({
      hostsStore,
      chatCache,
      selectDesktopRoute,
      activeHostId: 'local',
      isDesktop: true
    })

    const list = await openPopover()
    expect(screen.getByText(DESKTOP_LOCAL_ONLY_NOTE)).toBeInTheDocument()
    const items = within(list).getAllByRole('listitem')
    expect(items).toHaveLength(3)

    expect(items[0]).toHaveAttribute('data-host-id', 'local')
    expect(items[0]).toHaveAttribute('data-active', 'true')
    expect(within(items[0]).getByText('This computer')).toBeInTheDocument()
    expect(within(items[0]).getByText('Online')).toBeInTheDocument()
    expect(within(items[0]).queryByRole('button', { name: /Remove/ })).toBeNull()
    expect(within(items[0]).queryByRole('button', { name: /Rename/ })).toBeNull()

    // Neither saved host has a known status, so they sort A–Z.
    expect(within(items[1]).getByText('Cloud Box')).toBeInTheDocument()
    expect(within(items[2]).getByText('Home Studio')).toBeInTheDocument()

    // Selecting a saved remote host on desktop races routes and opens the winning URL in browser.
    fireEvent.click(within(items[1]).getByRole('button', { name: /^Cloud Box/ }))
    await waitFor(() => expect(mockOpenExternal).toHaveBeenCalledTimes(1))
    expect(selectDesktopRoute).toHaveBeenCalledTimes(1)
    expect(mockOpenExternal).toHaveBeenCalledWith('https://beta.example.com')
    expect(mockSwitchHost).not.toHaveBeenCalled()
  })

  it('lists this desktop computer once even when it was saved as a remote host (#2840)', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()
    renderSwitcher({
      hostsStore,
      chatCache,
      activeHostId: 'local',
      isDesktop: true,
      thisHostId: 'host-alpha'
    })

    const list = await openPopover()
    const ids = within(list)
      .getAllByRole('listitem')
      .map((item) => item.getAttribute('data-host-id'))
    expect(ids).toEqual(['local', 'host-beta'])
  })

  it('shows cached chats inline on desktop when route racing finds no reachable route', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()
    await chatCache.put('host-beta', 'chat-b1', {
      metadata: {
        id: 'chat-b1',
        projectId: 'p1',
        agentId: 'claude',
        title: 'Cloud Box incident notes',
        createdAt: NOW - 120_000,
        lastActivityAt: NOW - 60_000
      },
      messages: [
        {
          id: 'm1',
          role: 'agent',
          blocks: [{ type: 'text', text: 'Captured logs before shutdown' }],
          streaming: false,
          timestamp: NOW - 60_000
        }
      ]
    })
    const selectDesktopRoute = vi.fn(async () => null)

    renderSwitcher({
      hostsStore,
      chatCache,
      selectDesktopRoute,
      activeHostId: 'local',
      isDesktop: true
    })

    const list = await openPopover()
    fireEvent.click(within(list).getByRole('button', { name: /^Cloud Box/ }))

    expect(await screen.findByText('Offline - showing saved chats')).toBeInTheDocument()
    expect(await screen.findByText('Cloud Box incident notes')).toBeInTheDocument()
    expect(mockOpenExternal).not.toHaveBeenCalled()
  })

  it('shows the literal offline label, reconnect control, and cached chats for an unreachable host', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()
    await chatCache.put('host-alpha', 'chat-1', {
      metadata: {
        id: 'chat-1',
        projectId: 'p1',
        agentId: 'claude',
        title: 'Deploy pipeline review',
        createdAt: NOW - 120_000,
        lastActivityAt: NOW - 60_000
      },
      messages: [
        {
          id: 'm1',
          role: 'user',
          blocks: [{ type: 'text', text: 'Check the release script' }],
          streaming: false,
          timestamp: NOW - 90_000
        },
        {
          id: 'm2',
          role: 'agent',
          blocks: [{ type: 'text', text: 'All checks passed on staging.' }],
          streaming: false,
          timestamp: NOW - 60_000
        }
      ]
    })
    await chatCache.put('host-beta', 'chat-other', {
      metadata: {
        id: 'chat-other',
        projectId: 'p1',
        agentId: 'claude',
        title: 'Beta private chat',
        createdAt: NOW - 120_000,
        lastActivityAt: NOW - 60_000
      },
      messages: [
        {
          id: 'm3',
          role: 'user',
          blocks: [{ type: 'text', text: 'Belongs to beta only' }],
          streaming: false,
          timestamp: NOW - 60_000
        }
      ]
    })

    useShownConnectionStore.setState({ controlChannel: 'host-offline' })

    renderSwitcher({
      hostsStore,
      chatCache,
      activeHostId: 'host-alpha',
      isDesktop: false
    })

    await openPopover()

    const offlineSection = await screen.findByTestId('offline-host-chats')
    expect(within(offlineSection).getByText(OFFLINE_SAVED_CHATS_LABEL)).toBeInTheDocument()
    expect(within(offlineSection).getByText('Offline - showing saved chats')).toBeInTheDocument()
    expect(await within(offlineSection).findByText('Deploy pipeline review')).toBeInTheDocument()
    expect(within(offlineSection).queryByText('Beta private chat')).toBeNull()

    // Clicking a cached chat reveals its saved messages read-only.
    fireEvent.click(within(offlineSection).getByRole('button', { name: /Deploy pipeline review/ }))
    expect(within(offlineSection).getByText('Check the release script')).toBeInTheDocument()
    expect(within(offlineSection).getByText('All checks passed on staging.')).toBeInTheDocument()

    // Reconnect button invokes host reconnect.
    fireEvent.click(within(offlineSection).getByRole('button', { name: 'Reconnect' }))
    expect(mockRetryHostOffline).toHaveBeenCalledTimes(1)

    // Archiving is local-only and moves the host to the local archived section without deleting it.
    expect(
      within(offlineSection).getByText('Archive is local to this device only.')
    ).toBeInTheDocument()
    fireEvent.click(within(offlineSection).getByRole('button', { name: 'Archive' }))
    await waitFor(async () => {
      expect((await hostsStore.getHost('host-alpha', NOW))?.archived).toBe(true)
    })
  })

  it('renames a host and persists the new display name across reload and reconnect', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()

    const { unmount } = renderSwitcher({
      hostsStore,
      chatCache,
      activeHostId: 'host-alpha',
      isDesktop: false
    })

    await openPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Rename Cloud Box' }))

    const input = screen.getByRole('textbox', { name: 'Host name' })
    fireEvent.change(input, { target: { value: 'Production EU' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    await waitFor(() => expect(screen.getByText('Production EU')).toBeInTheDocument())
    expect((await hostsStore.getHost('host-beta', NOW))?.displayName).toBe('Production EU')

    // Subsequent reconnect upsert preserves the user's local rename.
    await hostsStore.upsertHost(
      {
        id: 'host-beta',
        displayName: 'Cloud Box',
        publicSpki: 'spki-beta',
        generation: 1
      },
      [],
      NOW + 1_000
    )
    expect((await hostsStore.getHost('host-beta', NOW + 1_000))?.displayName).toBe('Production EU')

    // Remounting shows the persisted name.
    unmount()
    renderSwitcher({
      hostsStore,
      chatCache,
      activeHostId: 'host-alpha',
      isDesktop: false
    })
    await openPopover()
    expect(screen.getByText('Production EU')).toBeInTheDocument()
  })

  it('removes only the confirmed host record, cached chats, credential, and namespaced storage', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()

    const credentials = new Map<string, string>([
      ['host-alpha', 'cred-alpha'],
      ['host-beta', 'cred-beta']
    ])
    const clearCredential = vi.fn(async (id: string) => {
      credentials.delete(id)
    })

    await chatCache.put('host-alpha', 'c1', {
      metadata: { id: 'c1', title: 'Alpha chat' },
      messages: []
    })
    await chatCache.put('host-beta', 'c1', {
      metadata: { id: 'c1', title: 'Beta chat' },
      messages: []
    })

    localStorage.setItem(hostKey('termul.favoriteModels.v1', 'host-alpha'), '["a"]')
    localStorage.setItem(hostKey('termul.favoriteModels.v1', 'host-beta'), '["b"]')
    sessionStorage.setItem(hostKey('termul.commandJournal', 'host-alpha'), '["cmd-a"]')
    sessionStorage.setItem(hostKey('termul.commandJournal', 'host-beta'), '["cmd-b"]')

    renderSwitcher({
      hostsStore,
      chatCache,
      clearCredential,
      activeHostId: 'host-alpha',
      isDesktop: false
    })

    await openPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Remove Cloud Box' }))

    // Confirmation dialog appears before anything is deleted.
    const dialog = await screen.findByRole('alertdialog')
    expect(within(dialog).getByText('Remove host')).toBeInTheDocument()
    expect(await hostsStore.getHost('host-beta', NOW)).not.toBeNull()

    // Confirm removal and wait for full cleanup to finish (dialog closes).
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove' }))

    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(clearCredential).toHaveBeenCalledTimes(1)
    expect(clearCredential).toHaveBeenCalledWith('host-beta')

    // Removed host is completely deleted.
    expect(await hostsStore.getHost('host-beta', NOW)).toBeNull()
    expect(await chatCache.get('host-beta', 'c1')).toBeNull()
    expect(credentials.has('host-beta')).toBe(false)
    expect(localStorage.getItem(hostKey('termul.favoriteModels.v1', 'host-beta'))).toBeNull()
    expect(sessionStorage.getItem(hostKey('termul.commandJournal', 'host-beta'))).toBeNull()

    // Other host's record, cached chats, credential, and namespaced storage are untouched.
    expect((await hostsStore.getHost('host-alpha', NOW))?.displayName).toBe('Home Studio')
    expect(await chatCache.get('host-alpha', 'c1')).toEqual({
      metadata: { id: 'c1', title: 'Alpha chat' },
      messages: []
    })
    expect(credentials.get('host-alpha')).toBe('cred-alpha')
    expect(localStorage.getItem(hostKey('termul.favoriteModels.v1', 'host-alpha'))).toBe('["a"]')
    expect(sessionStorage.getItem(hostKey('termul.commandJournal', 'host-alpha'))).toBe('["cmd-a"]')
  })

  it('Add a computer opens its steps in a sheet, or hands off to onAddHost', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()
    const onAddHost = vi.fn()

    const { unmount } = renderSwitcher({
      hostsStore,
      chatCache,
      activeHostId: 'host-alpha',
      isDesktop: false,
      onAddHost
    })

    await openPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Add a computer' }))
    expect(onAddHost).toHaveBeenCalledTimes(1)
    expect(screen.queryByRole('dialog', { name: 'Add a computer' })).toBeNull()

    unmount()
    renderSwitcher({
      hostsStore,
      chatCache,
      activeHostId: 'host-alpha',
      isDesktop: false
    })
    await openPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Add a computer' }))
    const sheet = await screen.findByRole('dialog', { name: 'Add a computer' })
    expect(
      within(sheet)
        .getAllByRole('tab')
        .map((tab) => tab.textContent)
    ).toEqual(['It has a screen', "It's a server", 'I have a link'])
    expect(within(sheet).getByRole('tab', { name: 'It has a screen' })).toHaveAttribute(
      'aria-selected',
      'true'
    )
    expect(screen.queryByRole('list', { name: 'Saved hosts' })).toBeNull()
  })

  it('cancelling remove confirmation leaves host records and credentials untouched', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()
    const clearCredential = vi.fn(async () => {})

    renderSwitcher({
      hostsStore,
      chatCache,
      clearCredential,
      activeHostId: 'host-alpha',
      isDesktop: false
    })

    await openPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Remove Cloud Box' }))

    const dialog = await screen.findByRole('alertdialog')
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }))

    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(clearCredential).not.toHaveBeenCalled()
    expect((await hostsStore.getHost('host-beta', NOW))?.displayName).toBe('Cloud Box')
  })

  it('rejects an empty rename without changing the persisted display name', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()

    renderSwitcher({
      hostsStore,
      chatCache,
      activeHostId: 'host-alpha',
      isDesktop: false
    })

    await openPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Rename Cloud Box' }))
    fireEvent.change(screen.getByRole('textbox', { name: 'Host name' }), {
      target: { value: '   ' }
    })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))

    expect(await screen.findByRole('alert')).toHaveTextContent('Enter a host name.')
    expect((await hostsStore.getHost('host-beta', NOW))?.displayName).toBe('Cloud Box')
  })

  it('switches to the remaining host when the active host is removed', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()
    const clearCredential = vi.fn(async () => {})

    renderSwitcher({
      hostsStore,
      chatCache,
      clearCredential,
      activeHostId: 'host-alpha',
      isDesktop: false
    })

    await openPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Remove Home Studio' }))
    const dialog = await screen.findByRole('alertdialog')
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove' }))

    await waitFor(() => expect(mockSwitchHost).toHaveBeenCalledTimes(1))
    expect(mockSwitchHost).toHaveBeenCalledWith('host-beta')
    expect(await hostsStore.getHost('host-alpha', NOW)).toBeNull()
    expect((await hostsStore.getHost('host-beta', NOW))?.displayName).toBe('Cloud Box')
  })

  it('surfaces deletion errors in the remove dialog and keeps the host record when cleanup fails', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()
    const clearCredential = vi.fn(async () => {
      throw new Error('IndexedDB key store blocked')
    })

    renderSwitcher({
      hostsStore,
      chatCache,
      clearCredential,
      activeHostId: 'host-alpha',
      isDesktop: false
    })

    await openPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Remove Cloud Box' }))

    const dialog = await screen.findByRole('alertdialog')
    fireEvent.click(within(dialog).getByRole('button', { name: 'Remove' }))

    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'Could not remove the device credential for this host. The host was kept so you can try again.'
    )
    // Dialog stays open and host record was NOT deleted.
    expect(screen.getByRole('alertdialog')).toBeInTheDocument()
    expect((await hostsStore.getHost('host-beta', NOW))?.displayName).toBe('Cloud Box')
  })

  it('surfaces inline errors when rename or archive store calls fail', async () => {
    const { hostsStore, chatCache } = await seedTwoHosts()
    vi.spyOn(hostsStore, 'renameHost').mockRejectedValueOnce(new Error('idb locked'))
    vi.spyOn(hostsStore, 'setArchived').mockRejectedValueOnce(new Error('idb locked'))

    renderSwitcher({
      hostsStore,
      chatCache,
      activeHostId: 'host-alpha',
      isDesktop: false
    })

    await openPopover()
    fireEvent.click(screen.getByRole('button', { name: 'Rename Cloud Box' }))
    fireEvent.change(screen.getByRole('textbox', { name: 'Host name' }), {
      target: { value: 'New Name' }
    })
    fireEvent.click(screen.getByRole('button', { name: 'Save' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not rename this host.')
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }))

    fireEvent.click(screen.getByRole('button', { name: 'Archive Cloud Box' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Could not update archive state for this host.'
    )
  })

  it('keeps cached chats accessible on desktop when all saved routes have expired', async () => {
    const hostsStore = createSavedHostStore(createMemoryHostsBackend())
    await hostsStore.upsertHost(
      { id: 'host-expired', displayName: 'Old Mini', publicSpki: 'spki-exp', generation: 1 },
      [],
      NOW - 10_000
    )
    const chatCache = createOfflineChatCache(async () => createMemoryChatBackend().backend)
    await chatCache.put('host-expired', 'chat-1', {
      metadata: { id: 'chat-1', title: 'Saved before expiry', lastActivityAt: NOW - 5_000 },
      messages: [
        { id: 'm1', role: 'user', blocks: [{ type: 'text', text: 'Keep this log' }] },
        { id: 'm2', role: 'agent', blocks: [{ type: 'text', text: 'Log preserved.' }] }
      ]
    })

    renderSwitcher({
      hostsStore,
      chatCache,
      activeHostId: 'local',
      isDesktop: true
    })

    await openPopover()
    const rowButton = screen.getByRole('button', { name: /^Old Mini/ })
    expect(rowButton).not.toBeDisabled()
    fireEvent.click(rowButton)

    const offlineSection = await screen.findByTestId('offline-host-chats')
    expect(within(offlineSection).getByText('Offline - showing saved chats')).toBeInTheDocument()
    expect(await within(offlineSection).findByText('Saved before expiry')).toBeInTheDocument()
  })
})
