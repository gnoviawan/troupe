import { useCallback, useEffect, useMemo, useState } from 'react'
import {
  type DisplayHost,
  type HostReachability,
  HostSwitcherRow
} from '@/components/HostSwitcherRow'
import { ChevronDown, Monitor, Plus, Server, Settings } from '@/components/icons'
import { OfflineHostChats } from '@/components/OfflineHostChats'
import { AddComputerDialog } from '@/components/remote-access/AddComputerDialog'
import type { AddComputerTab } from '@/components/remote-access/AddComputerSteps'
import {
  REMOTE_ACCESS_COPY,
  REMOTE_ACCESS_PAGE_ID
} from '@/components/settings/remote-access/remote-access-copy'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { type HostPickerOptions, useHostPicker } from '@/components/use-host-picker'
import { useSavedHostActions } from '@/components/use-saved-host-actions'
import {
  DESKTOP_LOCAL_ONLY_NOTE,
  LOCAL_HOST_ID,
  loadOfflineHostChats,
  type OfflineCachedChatSummary
} from '@/lib/host-management'
import { logFrontendError } from '@/lib/log-api'
import { offlineChatCache } from '@/lib/offline-chat-cache'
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
  /** Each new value opens Add a computer on I have a link (Pair again for a host off Connect). */
  pairingRequest?: number
  onOpenCachedChat?: (hostId: string, chat: OfflineCachedChatSummary) => void
  className?: string
}

/**
 * The host picker on the phone drawer and the offline screen: a labeled row
 * that opens the saved computers (with "This computer" first on desktop),
 * marks the active one, surfaces offline cached chats with reconnect
 * controls, and supports local-only archive, rename, and confirmed removal
 * without touching live PTYs (`useSavedHostActions`). Add a computer opens
 * its steps in a sheet. The desktop tool strip lists the same computers in
 * the Remote popover (`RemoteAccessPopover`).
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
    hosts,
    visibleHosts,
    archivedHosts,
    allDisplayHosts,
    activeHost,
    activeHostLabel,
    actionError,
    setActionError,
    openingDesktopHostId
  } = picker

  const actions = useSavedHostActions(open, picker, {
    chatCache: cache,
    clearCredential,
    onSwitchHost,
    now
  })
  const [inspectedOfflineHostId, setInspectedOfflineHostId] = useState<string | null>(null)
  // Add a computer's sheet, on the tab it opens on.
  const [addTab, setAddTab] = useState<AddComputerTab | null>(null)

  const [offlineChats, setOfflineChats] = useState<OfflineCachedChatSummary[]>([])
  const [offlineChatsLoading, setOfflineChatsLoading] = useState(false)

  useEffect(() => {
    if (!open) setInspectedOfflineHostId(null)
  }, [open])

  useEffect(() => {
    if (pairingRequest) setAddTab('link')
  }, [pairingRequest])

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

  const handleAddComputer = (): void => {
    setActionError(null)
    setOpen(false)
    if (onAddHost) onAddHost()
    else setAddTab('screen')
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
        isRenaming={actions.rename.id === host.id}
        isOpening={openingDesktopHostId === host.id}
        desktopRemoteBrowserAction={desktop && !host.isLocal && !onSwitchHost}
        renameValue={actions.rename.value}
        renameError={actions.rename.error}
        now={now}
        onRenameValueChange={actions.rename.setValue}
        onSaveRename={(event, hostId) => void actions.rename.save(event, hostId)}
        onCancelRename={actions.rename.cancel}
        onSelect={(selected) => void handleSelectHost(selected)}
        onStartRename={actions.startRename}
        onToggleArchive={(hostId, archived) => void actions.toggleArchive(hostId, archived)}
        onRequestRemove={actions.requestRemove}
      />
    )
  }

  return (
    <>
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger asChild>{trigger}</PopoverTrigger>
        <PopoverContent
          side="bottom"
          align="start"
          className="w-80 p-2"
          onEscapeKeyDown={(event) => {
            // Escape in a rename cancels it and keeps the list open.
            if (!actions.rename.id) return
            event.preventDefault()
            actions.rename.cancel()
          }}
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
                    void actions.toggleArchive(offlinePanelHost.id, offlinePanelHost.archived)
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
                onClick={handleAddComputer}
                className="flex h-8 w-full items-center gap-2 rounded-lg px-2 text-xs font-medium text-foreground transition-colors hover:bg-foreground/[0.06] focus-visible:bg-foreground/[0.06] focus-visible:outline-none pointer-coarse:h-11"
              >
                <Plus size={14} aria-hidden className="text-muted-foreground" />
                {REMOTE_ACCESS_COPY['addComputer.title']}
              </button>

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

      {actions.removeConfirm}
      <AddComputerDialog
        open={addTab !== null}
        onOpenChange={(next) => {
          if (!next) setAddTab(null)
        }}
        initialTab={addTab ?? undefined}
      />
    </>
  )
}
