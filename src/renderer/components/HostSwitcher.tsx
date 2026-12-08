import { type FormEvent, useCallback, useEffect, useMemo, useState } from 'react'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import {
  Archive,
  ArchiveRestore,
  ChevronDown,
  Edit,
  Monitor,
  Plus,
  Server,
  Trash2
} from '@/components/icons'
import { OfflineHostChats } from '@/components/OfflineHostChats'
import { ToolStrip } from '@/components/shell/tool-strip/ToolStrip'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { getActiveHostId, switchHost } from '@/lib/host-context'
import {
  LOCAL_HOST_ID,
  LOCAL_HOST_LABEL,
  loadOfflineHostChats,
  type OfflineCachedChatSummary,
  parseConnectHostUrl,
  removeSavedHostData
} from '@/lib/host-management'
import { logFrontendError } from '@/lib/log-api'
import { offlineChatCache } from '@/lib/offline-chat-cache'
import { formatRelativeTimeFromMs } from '@/lib/relative-time'
import {
  type SavedHost,
  type SavedHostsStore,
  savedHostLastSeenAt,
  savedHostsStore
} from '@/lib/saved-hosts'
import { openerApi } from '@/lib/tauri-opener-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import { cn } from '@/lib/utils'
import {
  type ConnectionChannelState,
  retryHostOffline,
  useShownConnectionStore
} from '@/stores/connection-status-store'
import { useSettingsModalStore } from '@/stores/settings-modal-store'

export type HostReachability = 'online' | 'reconnecting' | 'offline' | 'unknown'

export interface HostSwitcherProps {
  /** Trigger layout: right tool strip icon (default) or labeled row (drawer / offline header). */
  variant?: 'tool-strip' | 'row'
  /** Controlled open state. */
  open?: boolean
  onOpenChange?: (open: boolean) => void
  /** Injectable store and cache seams for tests; production defaults to singletons. */
  hostsStore?: SavedHostsStore
  chatCache?: Pick<typeof offlineChatCache, 'listHost' | 'deleteHost'>
  clearCredential?: (hostId: string) => Promise<void>
  activeHostId?: string
  isDesktop?: boolean
  hostStatuses?: Readonly<Record<string, HostReachability>>
  onSwitchHost?: (hostId: string) => void
  onAddHost?: () => void
  onReconnect?: (hostId: string) => void
  onOpenCachedChat?: (hostId: string, chat: OfflineCachedChatSummary) => void
  now?: number
  className?: string
}

interface DisplayHost {
  id: string
  displayName: string
  isLocal: boolean
  archived: boolean
  lastSeenAt: number | null
  status: HostReachability
}

function channelToReachability(channel: ConnectionChannelState): HostReachability {
  switch (channel) {
    case 'connected':
      return 'online'
    case 'connecting':
    case 'reconnecting':
      return 'reconnecting'
    case 'host-offline':
    case 'disconnected':
      return 'offline'
  }
}

function statusMeta(
  status: HostReachability,
  lastSeenAt: number | null,
  now?: number
): { dotClass: string; label: string } {
  const seen = lastSeenAt !== null ? formatRelativeTimeFromMs(lastSeenAt, now) : ''
  switch (status) {
    case 'online':
      return { dotClass: 'bg-connection', label: 'Online' }
    case 'reconnecting':
      return { dotClass: 'bg-warning', label: 'Reconnecting…' }
    case 'offline':
      return {
        dotClass: 'bg-muted-foreground',
        label: seen ? `Offline · Last seen ${seen}` : 'Offline'
      }
    case 'unknown':
      return {
        dotClass: 'bg-muted-foreground/60',
        label: seen ? `Last seen ${seen}` : 'Saved'
      }
  }
}

function currentOriginLabel(): string {
  try {
    return typeof window !== 'undefined' && window.location.host
      ? window.location.host
      : 'Current server'
  } catch {
    return 'Current server'
  }
}

/**
 * Host switcher popover mounted in both renderer roots.
 * Lists saved hosts (with "This computer" first on desktop), marks the active
 * host, surfaces offline cached chats with reconnect controls, and supports
 * local-only archive, rename, and confirmed removal without touching live PTYs.
 */
export function HostSwitcher({
  variant = 'tool-strip',
  open: controlledOpen,
  onOpenChange,
  hostsStore: injectedHostsStore,
  chatCache: injectedChatCache,
  clearCredential,
  activeHostId: injectedActiveHostId,
  isDesktop: injectedIsDesktop,
  hostStatuses,
  onSwitchHost,
  onAddHost,
  onReconnect,
  onOpenCachedChat,
  now,
  className
}: HostSwitcherProps): React.JSX.Element {
  const desktop = injectedIsDesktop ?? isTauriContext()
  const activeId = injectedActiveHostId ?? getActiveHostId()
  const controlChannel = useShownConnectionStore((state) => state.controlChannel)
  const store = injectedHostsStore ?? savedHostsStore()
  const cache = injectedChatCache ?? offlineChatCache

  const [internalOpen, setInternalOpen] = useState(false)
  const open = controlledOpen ?? internalOpen
  const setOpen = useCallback(
    (next: boolean) => {
      setInternalOpen(next)
      onOpenChange?.(next)
    },
    [onOpenChange]
  )

  const [hosts, setHosts] = useState<SavedHost[]>([])
  const [renamingId, setRenamingId] = useState<string | null>(null)
  const [renameValue, setRenameValue] = useState('')
  const [renameError, setRenameError] = useState<string | null>(null)
  const [pendingRemove, setPendingRemove] = useState<SavedHost | null>(null)
  const [removing, setRemoving] = useState(false)

  const [addOpen, setAddOpen] = useState(false)
  const [connectUrl, setConnectUrl] = useState('')
  const [connectError, setConnectError] = useState<string | null>(null)

  const [offlineChats, setOfflineChats] = useState<OfflineCachedChatSummary[]>([])
  const [offlineChatsLoading, setOfflineChatsLoading] = useState(false)

  const refreshHosts = useCallback(async () => {
    try {
      const list = await store.listHosts(now)
      setHosts(list)
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'HostSwitcher',
        message: `Failed to load saved hosts: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
    }
  }, [store, now])

  useEffect(() => {
    if (!open && activeId === LOCAL_HOST_ID) return
    let cancelled = false
    void store
      .listHosts(now)
      .then((list) => {
        if (!cancelled) setHosts(list)
      })
      .catch((error) => {
        if (cancelled) return
        void logFrontendError({
          level: 'warn',
          source: 'HostSwitcher',
          message: `Failed to load saved hosts: ${
            error instanceof Error ? error.message : String(error)
          }`
        })
      })
    return () => {
      cancelled = true
    }
  }, [open, activeId, store, now])

  useEffect(() => {
    if (!open) {
      setRenamingId(null)
      setRenameError(null)
      setAddOpen(false)
      setConnectError(null)
    }
  }, [open])

  const resolveStatus = useCallback(
    (hostId: string, isLocal: boolean): HostReachability => {
      if (hostStatuses && hostId in hostStatuses) return hostStatuses[hostId]
      if (isLocal && desktop) return 'online'
      if (hostId === activeId) return channelToReachability(controlChannel)
      return 'unknown'
    },
    [hostStatuses, desktop, activeId, controlChannel]
  )

  const { visibleHosts, archivedHosts } = useMemo(() => {
    const visible: DisplayHost[] = []
    const archived: DisplayHost[] = []

    if (desktop) {
      visible.push({
        id: LOCAL_HOST_ID,
        displayName: LOCAL_HOST_LABEL,
        isLocal: true,
        archived: false,
        lastSeenAt: null,
        status: resolveStatus(LOCAL_HOST_ID, true)
      })
    }

    for (const host of hosts) {
      const item: DisplayHost = {
        id: host.id,
        displayName: host.displayName,
        isLocal: false,
        archived: host.archived,
        lastSeenAt: savedHostLastSeenAt(host),
        status: resolveStatus(host.id, false)
      }
      if (host.archived) archived.push(item)
      else visible.push(item)
    }

    if (!desktop && visible.length === 0 && activeId === LOCAL_HOST_ID) {
      visible.push({
        id: LOCAL_HOST_ID,
        displayName: currentOriginLabel(),
        isLocal: true,
        archived: false,
        lastSeenAt: null,
        status: resolveStatus(LOCAL_HOST_ID, false)
      })
    }

    return { visibleHosts: visible, archivedHosts: archived }
  }, [desktop, hosts, activeId, resolveStatus])

  const allDisplayHosts = useMemo(
    () => [...visibleHosts, ...archivedHosts],
    [visibleHosts, archivedHosts]
  )

  const activeHost = useMemo(
    () => allDisplayHosts.find((host) => host.id === activeId) ?? visibleHosts[0] ?? null,
    [allDisplayHosts, activeId, visibleHosts]
  )

  const activeHostLabel =
    activeHost?.displayName ?? (desktop ? LOCAL_HOST_LABEL : currentOriginLabel())
  const showActiveOfflineChats =
    open && activeHost !== null && !activeHost.isLocal && activeHost.status === 'offline'

  useEffect(() => {
    if (!showActiveOfflineChats || !activeHost) {
      setOfflineChats([])
      setOfflineChatsLoading(false)
      return
    }
    let cancelled = false
    setOfflineChatsLoading(true)
    void loadOfflineHostChats(activeHost.id, cache)
      .then((chats) => {
        if (cancelled) return
        setOfflineChats(chats)
        setOfflineChatsLoading(false)
      })
      .catch((error) => {
        if (cancelled) return
        void logFrontendError({
          level: 'warn',
          source: 'HostSwitcher',
          message: `Failed to load cached chats for offline host: ${
            error instanceof Error ? error.message : String(error)
          }`
        })
        setOfflineChats([])
        setOfflineChatsLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [showActiveOfflineChats, activeHost, cache])

  const handleSelectHost = (host: DisplayHost): void => {
    if (host.id === activeId) {
      if (host.status !== 'offline') setOpen(false)
      return
    }
    if (onSwitchHost) {
      setOpen(false)
      onSwitchHost(host.id)
      return
    }
    if (desktop && !host.isLocal) {
      // Desktop Tauri windows stay bound to local IPC ('local'); open saved
      // remote hosts in the system browser instead of reloading back to local.
      const routeUrl = hosts.find((entry) => entry.id === host.id)?.routes[0]?.url
      if (!routeUrl) return
      setOpen(false)
      void openerApi.openUrlWithSystemBrowser(routeUrl)
      return
    }
    setOpen(false)
    switchHost(host.id)
  }

  const handleStartRename = (host: DisplayHost): void => {
    setRenamingId(host.id)
    setRenameValue(host.displayName)
    setRenameError(null)
  }

  const handleSaveRename = async (event: FormEvent, hostId: string): Promise<void> => {
    event.preventDefault()
    const trimmed = renameValue.trim()
    if (!trimmed) {
      setRenameError('Enter a host name.')
      return
    }
    const updated = await store.renameHost(hostId, trimmed)
    if (!updated) {
      setRenameError('Could not rename this host.')
      return
    }
    setRenamingId(null)
    setRenameError(null)
    await refreshHosts()
  }

  const handleToggleArchive = async (hostId: string, currentlyArchived: boolean): Promise<void> => {
    await store.setArchived(hostId, !currentlyArchived)
    await refreshHosts()
  }

  const handleConfirmRemove = async (): Promise<void> => {
    if (!pendingRemove) return
    const target = pendingRemove
    setRemoving(true)
    try {
      await removeSavedHostData(target.id, {
        hostsStore: store,
        chatCache: cache,
        clearCredential
      })
      setPendingRemove(null)
      await refreshHosts()
      if (target.id === activeId) {
        const remaining = await store.listHosts(now)
        const nextId = desktop ? LOCAL_HOST_ID : (remaining[0]?.id ?? LOCAL_HOST_ID)
        if (onSwitchHost) onSwitchHost(nextId)
        else switchHost(nextId)
      }
    } catch (error) {
      void logFrontendError({
        level: 'error',
        source: 'HostSwitcher',
        message: `Failed to remove saved host: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
    } finally {
      setRemoving(false)
    }
  }

  const handleAddHostClick = (): void => {
    if (onAddHost) {
      setOpen(false)
      onAddHost()
      return
    }
    setAddOpen((prev) => !prev)
    setConnectError(null)
  }

  const handleConnectSubmit = (event: FormEvent): void => {
    event.preventDefault()
    const parsed = parseConnectHostUrl(connectUrl)
    if (!parsed) {
      setConnectError('Enter a valid http:// or https:// host or pairing link.')
      return
    }
    setConnectError(null)
    setOpen(false)
    if (desktop) {
      void openerApi.openUrlWithSystemBrowser(parsed)
    } else if (typeof window !== 'undefined') {
      window.location.assign(parsed)
    }
  }

  const handleReconnect = (hostId: string): void => {
    if (onReconnect) onReconnect(hostId)
    else retryHostOffline()
  }

  const trigger =
    variant === 'row' ? (
      <Button
        type="button"
        variant="ghost"
        aria-label={`Switch host: ${activeHostLabel}`}
        aria-expanded={open}
        className={cn('h-auto min-h-10 w-full justify-between gap-2 px-3 py-1.5', className)}
      >
        <span className="flex min-w-0 items-center gap-2">
          {desktop && activeId === LOCAL_HOST_ID ? (
            <Monitor size={16} aria-hidden className="shrink-0 text-muted-foreground" />
          ) : (
            <Server size={16} aria-hidden className="shrink-0 text-muted-foreground" />
          )}
          <span className="truncate text-sm font-medium text-foreground">{activeHostLabel}</span>
        </span>
        <ChevronDown size={14} aria-hidden className="shrink-0 text-muted-foreground" />
      </Button>
    ) : (
      <ToolStrip.Button
        label="Switch host"
        hint={activeHostLabel}
        aria-label="Switch host"
        aria-pressed={open}
        className={cn(
          'data-[state=open]:bg-foreground/[0.06] data-[state=open]:text-foreground',
          className
        )}
        icon={
          desktop && activeId === LOCAL_HOST_ID ? (
            <Monitor size={14} aria-hidden />
          ) : (
            <Server size={14} aria-hidden />
          )
        }
      />
    )

  const renderHostRow = (host: DisplayHost): React.JSX.Element => {
    const isActive = host.id === activeId
    const isRenaming = renamingId === host.id
    const meta = statusMeta(host.status, host.lastSeenAt, now)
    const savedRecord = hosts.find((entry) => entry.id === host.id) ?? null

    if (isRenaming) {
      return (
        <li key={host.id} className="rounded-lg bg-foreground/[0.06] p-2">
          <form
            onSubmit={(event) => void handleSaveRename(event, host.id)}
            className="space-y-1.5"
            aria-label={`Rename ${host.displayName}`}
          >
            <Input
              value={renameValue}
              onChange={(event) => setRenameValue(event.target.value)}
              aria-label="Host name"
              autoFocus
              className="h-8 text-xs"
              onKeyDown={(event) => {
                if (event.key === 'Escape') {
                  event.stopPropagation()
                  setRenamingId(null)
                  setRenameError(null)
                }
              }}
            />
            {renameError && (
              <p role="alert" className="text-xs text-destructive">
                {renameError}
              </p>
            )}
            <div className="flex justify-end gap-1.5">
              <Button
                type="button"
                variant="ghost"
                size="xs"
                onClick={() => {
                  setRenamingId(null)
                  setRenameError(null)
                }}
              >
                Cancel
              </Button>
              <Button type="submit" size="xs">
                Save
              </Button>
            </div>
          </form>
        </li>
      )
    }

    return (
      <li
        key={host.id}
        data-host-id={host.id}
        data-active={isActive ? 'true' : undefined}
        className={cn(
          'group flex items-center gap-1 rounded-lg px-1.5 py-1 transition-colors',
          isActive ? 'bg-foreground/10' : 'hover:bg-foreground/[0.06]'
        )}
      >
        <button
          type="button"
          aria-current={isActive ? 'true' : undefined}
          disabled={desktop && !host.isLocal && !onSwitchHost && !savedRecord?.routes[0]?.url}
          onClick={() => handleSelectHost(host)}
          className="flex min-w-0 flex-1 items-center gap-2 rounded-md px-1 py-1 text-left disabled:cursor-not-allowed disabled:opacity-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-focus-ring"
        >
          {host.isLocal ? (
            <Monitor size={14} aria-hidden className="shrink-0 text-muted-foreground" />
          ) : (
            <Server size={14} aria-hidden className="shrink-0 text-muted-foreground" />
          )}
          <span className="min-w-0 flex-1">
            <span className="flex items-center gap-1.5">
              <span className="truncate text-xs font-medium text-foreground">
                {host.displayName}
              </span>
              {isActive && (
                <span className="shrink-0 rounded bg-foreground/10 px-1 py-0.5 text-4xs font-medium text-foreground">
                  Active
                </span>
              )}
            </span>
            <span className="mt-0.5 flex items-center gap-1.5 text-xs text-muted-foreground">
              <span aria-hidden className={cn('size-1.5 shrink-0 rounded-full', meta.dotClass)} />
              <span className="truncate">{meta.label}</span>
            </span>
          </span>
        </button>

        {!host.isLocal && savedRecord && (
          <div className="flex shrink-0 items-center gap-0.5">
            <button
              type="button"
              aria-label={`Rename ${host.displayName}`}
              onClick={() => handleStartRename(host)}
              className="flex size-6 items-center justify-center rounded-md text-muted-foreground hover:bg-foreground/[0.06] hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-focus-ring"
            >
              <Edit size={12} aria-hidden />
            </button>
            <button
              type="button"
              aria-label={
                host.archived ? `Unarchive ${host.displayName}` : `Archive ${host.displayName}`
              }
              onClick={() => void handleToggleArchive(host.id, host.archived)}
              className="flex size-6 items-center justify-center rounded-md text-muted-foreground hover:bg-foreground/[0.06] hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-focus-ring"
            >
              {host.archived ? (
                <ArchiveRestore size={12} aria-hidden />
              ) : (
                <Archive size={12} aria-hidden />
              )}
            </button>
            <button
              type="button"
              aria-label={`Remove ${host.displayName}`}
              onClick={() => setPendingRemove(savedRecord)}
              className="flex size-6 items-center justify-center rounded-md text-muted-foreground hover:bg-destructive/10 hover:text-destructive focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-focus-ring"
            >
              <Trash2 size={12} aria-hidden />
            </button>
          </div>
        )}
      </li>
    )
  }

  return (
    <>
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger asChild>{trigger}</PopoverTrigger>
        <PopoverContent
          side={variant === 'row' ? 'bottom' : 'left'}
          align={variant === 'row' ? 'start' : 'end'}
          className="w-80 p-2"
        >
          <div className="space-y-2">
            <div className="flex items-center justify-between px-1.5 pt-0.5">
              <h4 className="text-xs font-medium text-muted-foreground">Hosts</h4>
              <span className="truncate text-xs text-muted-foreground">{activeHostLabel}</span>
            </div>

            <ul aria-label="Saved hosts" className="space-y-0.5">
              {visibleHosts.map(renderHostRow)}
            </ul>

            {showActiveOfflineChats && activeHost && (
              <div className="border-t-[0.5px] border-border pt-2">
                <OfflineHostChats
                  hostName={activeHost.displayName}
                  chats={offlineChats}
                  loading={offlineChatsLoading}
                  archived={activeHost.archived}
                  onReconnect={() => handleReconnect(activeHost.id)}
                  onToggleArchive={() =>
                    void handleToggleArchive(activeHost.id, activeHost.archived)
                  }
                  onSelectChat={
                    onOpenCachedChat ? (chat) => onOpenCachedChat(activeHost.id, chat) : undefined
                  }
                  now={now}
                />
              </div>
            )}

            {archivedHosts.length > 0 && (
              <div className="space-y-1 border-t-[0.5px] border-border pt-2">
                <div className="px-1.5 text-xs font-medium text-muted-foreground">
                  Archived (local only)
                </div>
                <ul aria-label="Archived hosts" className="space-y-0.5">
                  {archivedHosts.map(renderHostRow)}
                </ul>
              </div>
            )}

            <div className="border-t-[0.5px] border-border pt-1.5">
              <button
                type="button"
                onClick={handleAddHostClick}
                className="flex h-8 w-full items-center gap-2 rounded-lg px-2 text-xs font-medium text-foreground transition-colors hover:bg-foreground/[0.06] focus-visible:bg-foreground/[0.06] focus-visible:outline-none"
              >
                <Plus size={14} aria-hidden className="text-muted-foreground" />
                Add host
              </button>

              {addOpen && (
                <form onSubmit={handleConnectSubmit} className="mt-2 space-y-2 px-1">
                  <p className="text-xs text-muted-foreground">
                    Paste a pairing link or server address from another Troupe host.
                  </p>
                  <Input
                    type="url"
                    value={connectUrl}
                    onChange={(event) => setConnectUrl(event.target.value)}
                    placeholder="https://host.example.com/#pair=…"
                    aria-label="Host pairing link or address"
                    className="h-8 text-xs"
                  />
                  {connectError && (
                    <p role="alert" className="text-xs text-destructive">
                      {connectError}
                    </p>
                  )}
                  <div className="flex items-center justify-between gap-2">
                    {!desktop ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="xs"
                        onClick={() => {
                          setOpen(false)
                          useSettingsModalStore.getState().openApp('about')
                        }}
                      >
                        Server QR & settings
                      </Button>
                    ) : (
                      <span />
                    )}
                    <Button type="submit" size="xs">
                      Connect
                    </Button>
                  </div>
                </form>
              )}
            </div>
          </div>
        </PopoverContent>
      </Popover>

      <ConfirmDialog
        isOpen={pendingRemove !== null}
        title="Remove host"
        message={
          pendingRemove
            ? `Remove "${pendingRemove.displayName}" from this device? This deletes its saved record, cached chats, and device credential on this device only. Other hosts are not affected.`
            : ''
        }
        confirmLabel="Remove"
        cancelLabel="Cancel"
        variant="danger"
        isLoading={removing}
        onConfirm={() => void handleConfirmRemove()}
        onCancel={() => {
          if (!removing) setPendingRemove(null)
        }}
      />
    </>
  )
}
