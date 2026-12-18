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
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { type HostPickerOptions, useHostPicker } from '@/components/use-host-picker'
import { openConnectLink } from '@/lib/connect-link'
import { switchHost } from '@/lib/host-context'
import {
  DESKTOP_LOCAL_ONLY_NOTE,
  LOCAL_HOST_ID,
  loadOfflineHostChats,
  type OfflineCachedChatSummary,
  removeSavedHostData
} from '@/lib/host-management'
import { logFrontendError } from '@/lib/log-api'
import { offlineChatCache } from '@/lib/offline-chat-cache'
import type { SavedHost } from '@/lib/saved-hosts'
import { cn } from '@/lib/utils'
import { retryHostOffline } from '@/stores/connection-status-store'
import { useSettingsModalStore } from '@/stores/settings-modal-store'

export type { HostReachability }

export interface HostSwitcherProps extends HostPickerOptions {
  /** Controlled open state. */
  open?: boolean
  onOpenChange?: (open: boolean) => void
  chatCache?: Pick<typeof offlineChatCache, 'listHost' | 'deleteHost'>
  clearCredential?: (hostId: string) => Promise<void>
  onAddHost?: () => void
  onReconnect?: (hostId: string) => void
  /** Each new value opens the picker on its add-computer form (Pair again for a host off Connect). */
  pairingRequest?: number
  onOpenCachedChat?: (hostId: string, chat: OfflineCachedChatSummary) => void
  className?: string
}

/**
 * The host picker on the phone drawer and the offline screen: a labeled row
 * that opens the saved computers (with "This computer" first on desktop),
 * marks the active one, surfaces offline cached chats with reconnect
 * controls, and supports local-only archive, rename, and confirmed removal
 * without touching live PTYs. The desktop tool strip lists the same
 * computers in the Remote popover (`RemoteAccessPopover`).
 */
export function HostSwitcher({
  open: controlledOpen,
  onOpenChange,
  chatCache: injectedChatCache,
  clearCredential,
  onAddHost,
  onReconnect,
  pairingRequest,
  onOpenCachedChat,
  className,
  ...pickerOptions
}: HostSwitcherProps): React.JSX.Element {
  const { onSwitchHost, now } = pickerOptions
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

  const picker = useHostPicker(open, pickerOptions)
  const {
    desktop,
    activeId,
    store,
    hosts,
    refreshHosts,
    visibleHosts,
    archivedHosts,
    allDisplayHosts,
    activeHost,
    activeHostLabel,
    actionError,
    setActionError,
    openingDesktopHostId
  } = picker

  const [renamingId, setRenamingId] = useState<string | null>(null)
  const [renameValue, setRenameValue] = useState('')
  const [renameError, setRenameError] = useState<string | null>(null)
  const [pendingRemove, setPendingRemove] = useState<SavedHost | null>(null)
  const [removeError, setRemoveError] = useState<string | null>(null)
  const [removing, setRemoving] = useState(false)
  const [inspectedOfflineHostId, setInspectedOfflineHostId] = useState<string | null>(null)

  const [addOpen, setAddOpen] = useState(false)
  const [connectUrl, setConnectUrl] = useState('')
  const [connectError, setConnectError] = useState<string | null>(null)

  const [offlineChats, setOfflineChats] = useState<OfflineCachedChatSummary[]>([])
  const [offlineChatsLoading, setOfflineChatsLoading] = useState(false)

  useEffect(() => {
    if (!open) {
      setRenamingId(null)
      setRenameError(null)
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

  const handleSelectHost = (host: DisplayHost): Promise<void> =>
    picker.selectHost(host, {
      close: () => setOpen(false),
      inspectOffline: setInspectedOfflineHostId
    })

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
    const error = openConnectLink(connectUrl, desktop)
    setConnectError(error)
    if (!error) setOpen(false)
  }

  const handleReconnect = (hostId: string): void => {
    if (onReconnect) onReconnect(hostId)
    else retryHostOffline()
  }

  const trigger = (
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
        <PopoverContent side="bottom" align="start" className="w-80 p-2">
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
