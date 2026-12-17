import { type FormEvent, useCallback, useEffect, useMemo, useState } from 'react'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import {
  type DisplayHost,
  type HostReachability,
  HostSwitcherRow
} from '@/components/HostSwitcherRow'
import { ChevronDown, Monitor, Plus, Server, Settings } from '@/components/icons'
import { OfflineHostChats } from '@/components/OfflineHostChats'
import {
  REMOTE_ACCESS_COPY,
  REMOTE_ACCESS_PAGE_ID
} from '@/components/settings/remote-access/remote-access-copy'
import { ToolStrip } from '@/components/shell/tool-strip/ToolStrip'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { getActiveHostId, switchHost } from '@/lib/host-context'
import {
  DESKTOP_LOCAL_ONLY_NOTE,
  LOCAL_HOST_ID,
  LOCAL_HOST_LABEL,
  loadOfflineHostChats,
  type OfflineCachedChatSummary,
  parseConnectHostUrl,
  removeSavedHostData,
  selectBestRouteForDesktopBrowser
} from '@/lib/host-management'
import { useHostsNeedingPairing } from '@/lib/host-pairing-needed'
import { logFrontendError } from '@/lib/log-api'
import { offlineChatCache } from '@/lib/offline-chat-cache'
import {
  type SavedHost,
  type SavedHostsStore,
  savedHostLastSeenAt,
  savedHostsStore
} from '@/lib/saved-hosts'
import { openerApi } from '@/lib/tauri-opener-api'
import { isTauriContext } from '@/lib/tauri-runtime'
import type { FleetHostRecord } from '@/lib/troupe-connect/client'
import { useTroupeConnectStore } from '@/lib/troupe-connect/store'
import { cn } from '@/lib/utils'
import {
  type ConnectionChannelState,
  retryHostOffline,
  useShownConnectionStore
} from '@/stores/connection-status-store'
import { useSettingsModalStore } from '@/stores/settings-modal-store'

export type { HostReachability }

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
  selectDesktopRoute?: (host: SavedHost) => Promise<string | null>
  activeHostId?: string
  isDesktop?: boolean
  /** This computer's host id (Troupe Connect link status); a saved host with it is hidden on desktop. */
  thisHostId?: string | null
  hostStatuses?: Readonly<Record<string, HostReachability>>
  onSwitchHost?: (hostId: string) => void
  onAddHost?: () => void
  onReconnect?: (hostId: string) => void
  /** Each new value opens the picker on its add-computer form (Pair again for a host off Connect). */
  pairingRequest?: number
  onOpenCachedChat?: (hostId: string, chat: OfflineCachedChatSummary) => void
  now?: number
  className?: string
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

function currentOriginLabel(): string {
  try {
    return typeof window !== 'undefined' && window.location.host
      ? window.location.host
      : 'Current server'
  } catch {
    return 'Current server'
  }
}

/** How often an open picker re-reads the Troupe Connect fleet. */
export const PICKER_FLEET_REFRESH_MS = 30_000

/** Online and connecting computers sort before offline ones (spec section 6). */
function reachabilityRank(status: HostReachability): number {
  return status === 'online' || status === 'reconnecting' ? 0 : 1
}

/** Picker order: online A–Z, then offline A–Z. The local row stays first. */
export function sortPickerHosts(hosts: readonly DisplayHost[]): DisplayHost[] {
  return [...hosts].sort(
    (a, b) =>
      reachabilityRank(a.status) - reachabilityRank(b.status) ||
      a.displayName.localeCompare(b.displayName, undefined, { sensitivity: 'base' })
  )
}

/**
 * Drop saved copies of this computer (#2840 spec section 6, D11): delete them
 * from the saved hosts so they stop routing this PC to itself, and return the
 * rest.
 */
export async function dropSavedSelf(
  hosts: readonly SavedHost[],
  thisHostId: string | null,
  store: Pick<SavedHostsStore, 'removeHost'>
): Promise<SavedHost[]> {
  if (!thisHostId) return [...hosts]
  for (const host of hosts) {
    if (host.id !== thisHostId) continue
    try {
      await store.removeHost(host.id)
      void logFrontendError({
        level: 'info',
        source: 'HostSwitcher',
        message: `[host-switcher] dropped saved host ${host.id}: it is this computer`
      })
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'HostSwitcher',
        message: `[host-switcher] could not drop saved host ${host.id}: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
    }
  }
  return hosts.filter((host) => host.id !== thisHostId)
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
  selectDesktopRoute,
  activeHostId: injectedActiveHostId,
  isDesktop: injectedIsDesktop,
  thisHostId: injectedThisHostId,
  hostStatuses,
  onSwitchHost,
  onAddHost,
  onReconnect,
  pairingRequest,
  onOpenCachedChat,
  now,
  className
}: HostSwitcherProps): React.JSX.Element {
  const desktop = injectedIsDesktop ?? isTauriContext()
  const activeId = injectedActiveHostId ?? getActiveHostId()
  const connectThisHostId = useTroupeConnectStore((state) => state.hostStatus?.hostId || null)
  const thisHostId = injectedThisHostId !== undefined ? injectedThisHostId : connectThisHostId
  // The one name (spec section 5.1) and the lock for this computer.
  const thisName = useTroupeConnectStore((state) => state.hostStatus?.displayName?.trim() || null)
  const thisE2eeOnly = useTroupeConnectStore((state) => Boolean(state.hostStatus?.e2eeOnly))
  const fleetHosts = useTroupeConnectStore((state) => state.fleetHosts)
  const controlChannel = useShownConnectionStore((state) => state.controlChannel)
  const hostsNeedingPairing = useHostsNeedingPairing()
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
  const [actionError, setActionError] = useState<string | null>(null)
  const [pendingRemove, setPendingRemove] = useState<SavedHost | null>(null)
  const [removeError, setRemoveError] = useState<string | null>(null)
  const [removing, setRemoving] = useState(false)
  const [openingDesktopHostId, setOpeningDesktopHostId] = useState<string | null>(null)
  const [inspectedOfflineHostId, setInspectedOfflineHostId] = useState<string | null>(null)

  const [addOpen, setAddOpen] = useState(false)
  const [connectUrl, setConnectUrl] = useState('')
  const [connectError, setConnectError] = useState<string | null>(null)

  const [offlineChats, setOfflineChats] = useState<OfflineCachedChatSummary[]>([])
  const [offlineChatsLoading, setOfflineChatsLoading] = useState(false)

  const refreshHosts = useCallback(async () => {
    try {
      const list = await store.listHosts(now)
      setHosts(desktop ? await dropSavedSelf(list, thisHostId, store) : list)
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'HostSwitcher',
        message: `Failed to load saved hosts: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
    }
  }, [store, now, desktop, thisHostId])

  useEffect(() => {
    if (!open && activeId === LOCAL_HOST_ID) return
    let cancelled = false
    void store
      .listHosts(now)
      .then((list) => (desktop ? dropSavedSelf(list, thisHostId, store) : list))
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
  }, [open, activeId, store, now, desktop, thisHostId])

  useEffect(() => {
    if (!open) {
      setRenamingId(null)
      setRenameError(null)
      setActionError(null)
      setAddOpen(false)
      setConnectError(null)
      setInspectedOfflineHostId(null)
    }
  }, [open])

  useEffect(() => {
    if (!pairingRequest) return
    setOpen(true)
    setAddOpen(true)
    setConnectError(null)
  }, [pairingRequest, setOpen])

  // Fleet status goes stale after boot: re-read it when the picker opens and
  // every 30 s while it stays open, so a stopped computer turns Offline.
  useEffect(() => {
    if (!open) return
    const refresh = (): void => {
      const connect = useTroupeConnectStore.getState()
      if (connect.session) void connect.refresh()
    }
    refresh()
    const id = window.setInterval(refresh, PICKER_FLEET_REFRESH_MS)
    return () => window.clearInterval(id)
  }, [open])

  const fleetById = useMemo(() => {
    const map = new Map<string, FleetHostRecord>()
    for (const record of fleetHosts) map.set(record.hostId, record)
    return map
  }, [fleetHosts])

  const resolveStatus = useCallback(
    (hostId: string, isLocal: boolean): HostReachability => {
      if (hostStatuses && hostId in hostStatuses) return hostStatuses[hostId]
      if (isLocal && desktop) return 'online'
      if (!isLocal && hostsNeedingPairing.includes(hostId)) return 'needs-pairing'
      if (hostId === activeId) return channelToReachability(controlChannel)
      // Troupe Connect knows whether the account's computers are online.
      const fleet = fleetById.get(hostId)
      if (fleet) return fleet.online ? 'online' : 'offline'
      return 'unknown'
    },
    [hostStatuses, desktop, activeId, controlChannel, fleetById, hostsNeedingPairing]
  )

  const { visibleHosts, archivedHosts } = useMemo(() => {
    const local: DisplayHost[] = []
    const visible: DisplayHost[] = []
    const archived: DisplayHost[] = []

    if (desktop) {
      // This computer, once, under its one name with a "This computer" tag.
      local.push({
        id: LOCAL_HOST_ID,
        displayName: thisName ?? LOCAL_HOST_LABEL,
        isLocal: true,
        archived: false,
        lastSeenAt: null,
        status: resolveStatus(LOCAL_HOST_ID, true),
        tag: thisName ? 'this-computer' : null,
        e2eeOnly: thisE2eeOnly
      })
    } else if (activeId === LOCAL_HOST_ID) {
      // Web: the host serving this page carries the "This window" tag.
      local.push({
        id: LOCAL_HOST_ID,
        displayName: thisName ?? currentOriginLabel(),
        isLocal: true,
        archived: false,
        lastSeenAt: null,
        status: resolveStatus(LOCAL_HOST_ID, false),
        tag: 'this-window',
        e2eeOnly: thisE2eeOnly
      })
    }

    for (const host of hosts) {
      // This PC is listed once: a saved copy of its own Connect record would
      // route it to itself through the relay (#2840). On web the same id is
      // the host serving the page, already listed as "This window".
      if (thisHostId && host.id === thisHostId && local.length > 0) continue
      const fleet = fleetById.get(host.id)
      const savedSeen = savedHostLastSeenAt(host)
      const item: DisplayHost = {
        id: host.id,
        displayName: host.displayName,
        isLocal: false,
        archived: host.archived,
        lastSeenAt:
          fleet && fleet.lastSeenAtMs > 0
            ? Math.max(savedSeen ?? 0, fleet.lastSeenAtMs)
            : savedSeen,
        status: resolveStatus(host.id, false),
        e2eeOnly: fleet?.e2eeOnly ?? false
      }
      if (host.archived) archived.push(item)
      else visible.push(item)
    }

    return { visibleHosts: [...local, ...sortPickerHosts(visible)], archivedHosts: archived }
  }, [desktop, hosts, activeId, resolveStatus, thisHostId, thisName, thisE2eeOnly, fleetById])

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

  const offlinePanelHost = useMemo(() => {
    if (!open) return null
    if (inspectedOfflineHostId) {
      return allDisplayHosts.find((host) => host.id === inspectedOfflineHostId) ?? null
    }
    if (activeHost && !activeHost.isLocal && activeHost.status === 'offline') {
      return activeHost
    }
    return null
  }, [open, inspectedOfflineHostId, allDisplayHosts, activeHost])

  useEffect(() => {
    if (!offlinePanelHost) {
      setOfflineChats([])
      setOfflineChatsLoading(false)
      return
    }
    let cancelled = false
    setOfflineChatsLoading(true)
    void loadOfflineHostChats(offlinePanelHost.id, cache)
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
  }, [offlinePanelHost, cache])

  const handleSelectHost = async (host: DisplayHost): Promise<void> => {
    setActionError(null)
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
      const savedRecord = hosts.find((entry) => entry.id === host.id)
      if (!savedRecord) return
      if (savedRecord.routes.length === 0) {
        setInspectedOfflineHostId(host.id)
        return
      }
      if (openingDesktopHostId) return
      setOpeningDesktopHostId(host.id)
      try {
        const pickRoute =
          selectDesktopRoute ??
          ((record: SavedHost) => selectBestRouteForDesktopBrowser(record, { hostsStore: store }))
        const bestUrl = await pickRoute(savedRecord)
        if (!bestUrl) {
          setInspectedOfflineHostId(host.id)
          return
        }
        const opened = await openerApi.openUrlWithSystemBrowser(bestUrl)
        if (!opened.success) {
          setActionError(opened.error || 'Could not open this host in your browser.')
          return
        }
        setOpen(false)
      } catch (error) {
        void logFrontendError({
          level: 'warn',
          source: 'HostSwitcher',
          message: `Failed to select route for desktop browser open: ${
            error instanceof Error ? error.message : String(error)
          }`
        })
        setActionError('Could not reach a saved address for this host.')
      } finally {
        setOpeningDesktopHostId(null)
      }
      return
    }
    setOpen(false)
    switchHost(host.id)
  }

  const handleStartRename = (host: DisplayHost): void => {
    setActionError(null)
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
    try {
      const updated = await store.renameHost(hostId, trimmed)
      if (!updated) {
        setRenameError('Could not rename this host.')
        return
      }
      setRenamingId(null)
      setRenameError(null)
      await refreshHosts()
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'HostSwitcher',
        message: `Failed to rename host: ${error instanceof Error ? error.message : String(error)}`
      })
      setRenameError('Could not rename this host.')
    }
  }

  const handleToggleArchive = async (hostId: string, currentlyArchived: boolean): Promise<void> => {
    setActionError(null)
    try {
      const updated = await store.setArchived(hostId, !currentlyArchived)
      if (!updated) {
        setActionError('Could not update archive state for this host.')
        return
      }
      await refreshHosts()
    } catch (error) {
      void logFrontendError({
        level: 'warn',
        source: 'HostSwitcher',
        message: `Failed to update host archive state: ${
          error instanceof Error ? error.message : String(error)
        }`
      })
      setActionError('Could not update archive state for this host.')
    }
  }

  const handleConfirmRemove = async (): Promise<void> => {
    if (!pendingRemove) return
    const target = pendingRemove
    setRemoving(true)
    setRemoveError(null)
    try {
      await removeSavedHostData(target.id, {
        hostsStore: store,
        chatCache: cache,
        clearCredential
      })
      setPendingRemove(null)
      setRemoveError(null)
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
      setRemoveError(
        error instanceof Error
          ? error.message
          : 'Could not remove this host. The host was kept so you can try again.'
      )
      await refreshHosts()
    } finally {
      setRemoving(false)
    }
  }

  const handleAddHostClick = (): void => {
    setActionError(null)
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
    const savedRecord = hosts.find((entry) => entry.id === host.id) ?? null
    return (
      <HostSwitcherRow
        key={host.id}
        host={host}
        savedRecord={savedRecord}
        isActive={host.id === activeId}
        isRenaming={renamingId === host.id}
        isOpening={openingDesktopHostId === host.id}
        desktopRemoteBrowserAction={desktop && !host.isLocal && !onSwitchHost}
        renameValue={renameValue}
        renameError={renameError}
        now={now}
        onRenameValueChange={setRenameValue}
        onSaveRename={(event, hostId) => void handleSaveRename(event, hostId)}
        onCancelRename={() => {
          setRenamingId(null)
          setRenameError(null)
        }}
        onSelect={(selected) => void handleSelectHost(selected)}
        onStartRename={handleStartRename}
        onToggleArchive={(hostId, archived) => void handleToggleArchive(hostId, archived)}
        onRequestRemove={(record) => {
          setRemoveError(null)
          setPendingRemove(record)
        }}
      />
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
              <h4 className="text-xs font-medium text-muted-foreground">
                {REMOTE_ACCESS_COPY['picker.title']}
              </h4>
              <span className="truncate text-xs text-muted-foreground">{activeHostLabel}</span>
            </div>

            {desktop && hosts.length > 0 && (
              <p className="px-1.5 text-xs text-muted-foreground">{DESKTOP_LOCAL_ONLY_NOTE}</p>
            )}

            {actionError && (
              <p
                role="alert"
                className="rounded-md border border-destructive/30 bg-destructive/10 px-2 py-1.5 text-xs text-destructive"
              >
                {actionError}
              </p>
            )}

            <ul aria-label="Saved hosts" className="space-y-0.5">
              {visibleHosts.map(renderHostRow)}
            </ul>

            {offlinePanelHost && (
              <div className="border-t-[0.5px] border-border pt-2">
                <OfflineHostChats
                  hostName={offlinePanelHost.displayName}
                  chats={offlineChats}
                  loading={offlineChatsLoading}
                  archived={offlinePanelHost.archived}
                  onReconnect={() => {
                    if (desktop && !offlinePanelHost.isLocal) {
                      void handleSelectHost(offlinePanelHost)
                    } else {
                      handleReconnect(offlinePanelHost.id)
                    }
                  }}
                  onToggleArchive={() =>
                    void handleToggleArchive(offlinePanelHost.id, offlinePanelHost.archived)
                  }
                  onSelectChat={
                    onOpenCachedChat
                      ? (chat) => onOpenCachedChat(offlinePanelHost.id, chat)
                      : undefined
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
                className="flex h-8 w-full items-center gap-2 rounded-lg px-2 text-xs font-medium text-foreground transition-colors hover:bg-foreground/[0.06] focus-visible:bg-foreground/[0.06] focus-visible:outline-none pointer-coarse:h-11"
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

              <button
                type="button"
                onClick={() => {
                  setOpen(false)
                  useSettingsModalStore.getState().openApp(REMOTE_ACCESS_PAGE_ID)
                }}
                className="flex h-8 w-full items-center gap-2 rounded-lg px-2 text-xs font-medium text-foreground transition-colors hover:bg-foreground/[0.06] focus-visible:bg-foreground/[0.06] focus-visible:outline-none pointer-coarse:h-11"
              >
                <Settings size={14} aria-hidden className="text-muted-foreground" />
                {REMOTE_ACCESS_COPY['popover.settings']}
              </button>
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
          if (!removing) {
            setPendingRemove(null)
            setRemoveError(null)
          }
        }}
      >
        {removeError && (
          <p
            role="alert"
            className="rounded-md border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive"
          >
            {removeError}
          </p>
        )}
      </ConfirmDialog>
    </>
  )
}
