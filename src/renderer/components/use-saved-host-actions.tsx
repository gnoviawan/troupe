import { type FormEvent, useEffect, useState } from 'react'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import type { DisplayHost } from '@/components/HostSwitcherRow'
import type { useHostPicker } from '@/components/use-host-picker'
import { switchHost } from '@/lib/host-context'
import { LOCAL_HOST_ID, removeSavedHostData } from '@/lib/host-management'
import { logFrontendError } from '@/lib/log-api'
import { offlineChatCache } from '@/lib/offline-chat-cache'
import type { SavedHost } from '@/lib/saved-hosts'

/** Injectable seams for tests; production defaults to the singletons. */
export interface SavedHostActionsOptions {
  chatCache?: Pick<typeof offlineChatCache, 'listHost' | 'deleteHost'>
  clearCredential?: (hostId: string) => Promise<void>
  onSwitchHost?: (hostId: string) => void
  now?: number
}

/** The rename a saved computer's row shows in place of its name. */
export interface HostRename {
  /** The computer being renamed, if any. */
  id: string | null
  value: string
  error: string | null
  setValue: (value: string) => void
  save: (event: FormEvent, hostId: string) => Promise<void>
  cancel: () => void
}

/**
 * Rename, Archive and Remove of a saved computer, all local to this device
 * and never touching live PTYs. The host picker and the Remote popover share
 * them. Remove asks first: render `removeConfirm`. A list that closes drops a
 * rename in progress.
 */
export function useSavedHostActions(
  open: boolean,
  picker: ReturnType<typeof useHostPicker>,
  options: SavedHostActionsOptions = {}
) {
  const { desktop, activeId, store, refreshHosts, setActionError } = picker
  const { clearCredential, onSwitchHost, now } = options
  const cache = options.chatCache ?? offlineChatCache

  const [renamingId, setRenamingId] = useState<string | null>(null)
  const [renameValue, setRenameValue] = useState('')
  const [renameError, setRenameError] = useState<string | null>(null)
  const [pendingRemove, setPendingRemove] = useState<SavedHost | null>(null)
  const [removeError, setRemoveError] = useState<string | null>(null)
  const [removing, setRemoving] = useState(false)

  useEffect(() => {
    if (!open) {
      setRenamingId(null)
      setRenameError(null)
    }
  }, [open])

  const startRename = (host: DisplayHost): void => {
    setActionError(null)
    setRenamingId(host.id)
    setRenameValue(host.displayName)
    setRenameError(null)
  }

  const cancelRename = (): void => {
    setRenamingId(null)
    setRenameError(null)
  }

  const saveRename = async (event: FormEvent, hostId: string): Promise<void> => {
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

  const toggleArchive = async (hostId: string, currentlyArchived: boolean): Promise<void> => {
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

  const requestRemove = (record: SavedHost): void => {
    setRemoveError(null)
    setPendingRemove(record)
  }

  const confirmRemove = async (): Promise<void> => {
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

  const rename: HostRename = {
    id: renamingId,
    value: renameValue,
    error: renameError,
    setValue: setRenameValue,
    save: saveRename,
    cancel: cancelRename
  }

  const removeConfirm = (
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
      onConfirm={() => void confirmRemove()}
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
  )

  return { rename, startRename, toggleArchive, requestRemove, removeConfirm }
}
