import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import {
  __resetHostsNeedingPairingForTesting,
  markHostNeedsPairing
} from '@/lib/host-pairing-needed'
import {
  createOfflineChatCache,
  type OfflineChat,
  type OfflineChatBackend
} from '@/lib/offline-chat-cache'
import {
  clearPendingOfflineCachedChat,
  getPendingOfflineCachedChat,
  requestOfflineCachedChatOpen
} from '@/lib/push-deep-link'
import { createSavedHostStore, type SavedHost, type SavedHostsBackend } from '@/lib/saved-hosts'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { useShownConnectionStore } from '@/stores/connection-status-store'
import { OfflineHostScreen } from '../OfflineHostScreen'

vi.mock('@/lib/log-api', () => ({ logFrontendError: vi.fn(() => Promise.resolve()) }))

const NOW = 1_700_000_000_000

function memoryHostsBackend(): SavedHostsBackend {
  const map = new Map<string, SavedHost>()
  return {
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

function memoryChatBackend(): OfflineChatBackend {
  const rows = new Map<string, OfflineChat>()
  return {
    all: async () => [...rows.values()],
    put: async (row) => {
      rows.set(`${row.hostId}/${row.chatId}`, row)
    },
    delete: async (hostId, chatId) => {
      rows.delete(`${hostId}/${chatId}`)
    }
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  clearPendingOfflineCachedChat()
  __resetHostsNeedingPairingForTesting()
  useTroupeConnectStore.setState({ session: null, fleetHosts: [] })
  useShownConnectionStore.setState({ controlChannel: 'host-offline', terminalChannel: 'connected' })
})

describe('OfflineHostScreen', () => {
  it('opens an unreachable host with the literal offline label, cached chats, reconnect state, and local-only archive', async () => {
    const hostsStore = createSavedHostStore(memoryHostsBackend())
    await hostsStore.upsertHost(
      { id: 'host-off', displayName: 'Office Mini', publicSpki: 'spki-off', generation: 1 },
      [{ url: 'https://office.example.com', kind: 'tunnel', source: 'advertised' }],
      NOW - 600_000
    )
    await hostsStore.upsertHost(
      { id: 'host-up', displayName: 'Home Server', publicSpki: 'spki-up', generation: 1 },
      [{ url: 'https://home.example.com', kind: 'tunnel', source: 'advertised' }],
      NOW - 30_000
    )

    const chatCache = createOfflineChatCache(async () => memoryChatBackend())
    await chatCache.put('host-off', 'chat-a', {
      metadata: {
        id: 'chat-a',
        projectId: 'p1',
        agentId: 'claude',
        title: 'Refactor router',
        createdAt: NOW - 240_000,
        lastActivityAt: NOW - 120_000
      },
      messages: [
        {
          id: 'm1',
          role: 'user',
          blocks: [{ type: 'text', text: 'Update all route handlers' }],
          streaming: false,
          timestamp: NOW - 180_000
        },
        {
          id: 'm2',
          role: 'agent',
          blocks: [{ type: 'text', text: 'Updated all route handlers.' }],
          streaming: false,
          timestamp: NOW - 120_000
        }
      ]
    })
    await chatCache.put('host-up', 'chat-b', {
      metadata: {
        id: 'chat-b',
        projectId: 'p1',
        agentId: 'claude',
        title: 'Other host chat',
        createdAt: NOW - 240_000,
        lastActivityAt: NOW - 120_000
      },
      messages: [
        {
          id: 'm3',
          role: 'user',
          blocks: [{ type: 'text', text: 'Must not leak into host-off.' }],
          streaming: false,
          timestamp: NOW - 120_000
        }
      ]
    })

    const onReconnect = vi.fn()
    const onSwitchHost = vi.fn()

    render(
      <TooltipProvider>
        <OfflineHostScreen
          hostId="host-off"
          hostsStore={hostsStore}
          chatCache={chatCache}
          onReconnect={onReconnect}
          onSwitchHost={onSwitchHost}
          now={NOW}
        />
      </TooltipProvider>
    )

    const root = screen.getByTestId('offline-host-screen')
    expect(await within(root).findByRole('heading', { name: 'Office Mini' })).toBeInTheDocument()
    expect(within(root).getByText('Offline - showing saved chats')).toBeInTheDocument()
    expect(await within(root).findByText('Refactor router')).toBeInTheDocument()
    expect(within(root).queryByText('Other host chat')).toBeNull()

    // Open cached chat read-only.
    fireEvent.click(within(root).getByRole('button', { name: /Refactor router/ }))
    expect(within(root).getByText('Updated all route handlers.')).toBeInTheDocument()

    // Trigger reconnect.
    fireEvent.click(within(root).getByRole('button', { name: 'Reconnect' }))
    expect(onReconnect).toHaveBeenCalledTimes(1)

    // Archive locally only.
    expect(within(root).getByText('Archive is local to this device only.')).toBeInTheDocument()
    fireEvent.click(within(root).getByRole('button', { name: 'Archive' }))
    await waitFor(async () => {
      expect((await hostsStore.getHost('host-off', NOW))?.archived).toBe(true)
    })
    expect((await hostsStore.getHost('host-up', NOW))?.archived).toBe(false)

    // Switch to another saved host from the offline screen.
    fireEvent.click(within(root).getByRole('button', { name: 'Switch host: Office Mini' }))
    const list = await screen.findByRole('list', { name: 'Saved hosts' })
    fireEvent.click(within(list).getByRole('button', { name: /^Home Server/ }))
    expect(onSwitchHost).toHaveBeenCalledTimes(1)
    expect(onSwitchHost).toHaveBeenCalledWith('host-up')
  })

  it('shows reconnecting state when the control channel is reconnecting', async () => {
    const hostsStore = createSavedHostStore(memoryHostsBackend())
    await hostsStore.upsertHost(
      { id: 'host-off', displayName: 'Office Mini', publicSpki: 'spki-off', generation: 1 },
      [],
      NOW
    )
    const chatCache = createOfflineChatCache(async () => memoryChatBackend())
    useShownConnectionStore.setState({
      controlChannel: 'reconnecting',
      terminalChannel: 'connected'
    })

    render(
      <TooltipProvider>
        <OfflineHostScreen
          hostId="host-off"
          hostsStore={hostsStore}
          chatCache={chatCache}
          onReconnect={vi.fn()}
          now={NOW}
        />
      </TooltipProvider>
    )

    expect(await screen.findByText('Offline - showing saved chats')).toBeInTheDocument()
    const reconnectButton = screen.getByRole('button', { name: 'Reconnecting…' })
    expect(reconnectButton).toBeDisabled()
  })

  it('surfaces an inline alert when archiving fails on the offline screen', async () => {
    const hostsStore = createSavedHostStore(memoryHostsBackend())
    await hostsStore.upsertHost(
      { id: 'host-off', displayName: 'Office Mini', publicSpki: 'spki-off', generation: 1 },
      [],
      NOW
    )
    vi.spyOn(hostsStore, 'setArchived').mockRejectedValueOnce(new Error('idb locked'))
    const chatCache = createOfflineChatCache(async () => memoryChatBackend())

    render(
      <TooltipProvider>
        <OfflineHostScreen
          hostId="host-off"
          hostsStore={hostsStore}
          chatCache={chatCache}
          onReconnect={vi.fn()}
          now={NOW}
        />
      </TooltipProvider>
    )

    const root = screen.getByTestId('offline-host-screen')
    fireEvent.click(await within(root).findByRole('button', { name: 'Archive' }))
    expect(await within(root).findByRole('alert')).toHaveTextContent(
      'Could not update archive state for this host.'
    )
  })

  it('automatically opens a deep-linked cached chat from offlineChatCache and allows returning to the list', async () => {
    const hostsStore = createSavedHostStore(memoryHostsBackend())
    await hostsStore.upsertHost(
      { id: 'host-off', displayName: 'Office Mini', publicSpki: 'spki-off', generation: 1 },
      [],
      NOW
    )
    const chatCache = createOfflineChatCache(async () => memoryChatBackend())
    await chatCache.put('host-off', 'chat-deep', {
      metadata: {
        id: 'chat-deep',
        title: 'Cached deploy check',
        lastActivityAt: NOW - 60_000
      },
      messages: [
        {
          id: 'm1',
          role: 'agent',
          blocks: [{ type: 'text', text: 'Deploy finished cleanly.' }],
          streaming: false,
          timestamp: NOW - 60_000
        }
      ]
    })

    requestOfflineCachedChatOpen('host-off', 'chat-deep')

    render(
      <TooltipProvider>
        <OfflineHostScreen
          hostId="host-off"
          hostsStore={hostsStore}
          chatCache={chatCache}
          onReconnect={vi.fn()}
          now={NOW}
        />
      </TooltipProvider>
    )

    const backButton = await screen.findByRole('button', { name: 'Back' })
    expect(screen.getByText('Deploy finished cleanly.')).toBeInTheDocument()
    expect(screen.getByText('Cached deploy check')).toBeInTheDocument()
    await waitFor(() => {
      expect(getPendingOfflineCachedChat()).toBeNull()
    })

    fireEvent.click(backButton)
    expect(await screen.findByRole('list', { name: 'Cached chats' })).toBeInTheDocument()
  })

  describe('a computer that refused this device key (#2983)', () => {
    async function seed(): Promise<{
      hostsStore: ReturnType<typeof createSavedHostStore>
      chatCache: ReturnType<typeof createOfflineChatCache>
    }> {
      const hostsStore = createSavedHostStore(memoryHostsBackend())
      await hostsStore.upsertHost(
        { id: 'host-off', displayName: 'Office Mini', publicSpki: 'spki-off', generation: 1 },
        [{ url: 'https://office.example.com', kind: 'tunnel', source: 'advertised' }],
        NOW - 600_000
      )
      const chatCache = createOfflineChatCache(async () => memoryChatBackend())
      // The transport halts on the refusal: nothing is reconnecting.
      useShownConnectionStore.setState({
        controlChannel: 'disconnected',
        terminalChannel: 'disconnected'
      })
      markHostNeedsPairing('host-off')
      return { hostsStore, chatCache }
    }

    it('reads Needs you and opens the pairing sheet for a host off Connect', async () => {
      const { hostsStore, chatCache } = await seed()
      const onReconnect = vi.fn()
      render(
        <TooltipProvider>
          <OfflineHostScreen
            hostId="host-off"
            hostsStore={hostsStore}
            chatCache={chatCache}
            onReconnect={onReconnect}
            now={NOW}
          />
        </TooltipProvider>
      )

      const root = screen.getByTestId('offline-host-screen')
      expect(
        await within(root).findByText(
          "Office Mini no longer accepts this device's key. Pair again to connect with a new one."
        )
      ).toBeInTheDocument()
      fireEvent.click(within(root).getByRole('button', { name: 'Pair again' }))
      expect(onReconnect).not.toHaveBeenCalled()
      const sheet = await screen.findByRole('dialog', { name: 'Add a computer' })
      expect(within(sheet).getByRole('tab', { name: 'I have a link' })).toHaveAttribute(
        'aria-selected',
        'true'
      )
      expect(
        within(sheet).getByLabelText(
          'Someone gave you a pairing link, or a computer runs without Troupe Connect? Paste its link.'
        )
      ).toBeInTheDocument()
      fireEvent.keyDown(sheet, { key: 'Escape' })
      await waitFor(() =>
        expect(screen.queryByRole('dialog', { name: 'Add a computer' })).toBeNull()
      )

      fireEvent.click(within(root).getByRole('button', { name: /^Switch host: / }))
      const list = await screen.findByRole('list', { name: 'Saved hosts' })
      expect(within(list).getByRole('button', { name: /^Office Mini/ })).toHaveTextContent(
        'Needs you'
      )
    })

    it('pairs a computer on the Connect account again through Connect', async () => {
      const { hostsStore, chatCache } = await seed()
      useTroupeConnectStore.setState({
        session: { accessToken: 'a' } as never,
        fleetHosts: [{ hostId: 'host-off', displayName: 'Office Mini', online: true }] as never
      })
      const onPairAgainWithConnect = vi.fn()
      const onReconnect = vi.fn()
      render(
        <TooltipProvider>
          <OfflineHostScreen
            hostId="host-off"
            hostsStore={hostsStore}
            chatCache={chatCache}
            onReconnect={onReconnect}
            onPairAgainWithConnect={onPairAgainWithConnect}
            now={NOW}
          />
        </TooltipProvider>
      )

      fireEvent.click(await screen.findByRole('button', { name: 'Pair again' }))
      expect(onPairAgainWithConnect).toHaveBeenCalledWith('host-off')
      expect(onReconnect).not.toHaveBeenCalled()
      expect(screen.queryByRole('dialog', { name: 'Add a computer' })).toBeNull()
    })
  })
})
