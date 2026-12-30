import {
  type RemoteAccessLamp,
  remoteAccessStatusLamp,
  remoteAccessStatusWord
} from '@shared/remote-access/status'
import type { FormEvent } from 'react'
import {
  Archive,
  ArchiveRestore,
  Edit,
  ExternalLink,
  Lock,
  Monitor,
  Server,
  Trash2
} from '@/components/icons'
import { Lamp, Tag } from '@/components/settings/remote-access/parts'
import {
  fillCopy,
  REMOTE_ACCESS_COPY
} from '@/components/settings/remote-access/remote-access-copy'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { formatRelativeTimeFromMs } from '@/lib/relative-time'
import type { SavedHost } from '@/lib/saved-hosts'
import { cn } from '@/lib/utils'

/**
 * `needs-pairing`: the computer refused this device's key for good and the key
 * is gone; nothing retries until the user pairs again (#2983).
 */
export type HostReachability = 'online' | 'reconnecting' | 'offline' | 'needs-pairing' | 'unknown'

export interface DisplayHost {
  id: string
  displayName: string
  isLocal: boolean
  archived: boolean
  lastSeenAt: number | null
  status: HostReachability
  /** "This computer" (desktop local row) or "This window" (the host serving a web page). */
  tag?: 'this-computer' | 'this-window' | null
  /** The host is end-to-end encrypted only (lock icon, spec section 6). */
  e2eeOnly?: boolean
}

/**
 * The status word and lamp for a picker row, from the one vocabulary (#2840
 * spec section 5.2). The route ("Cloud", "Encrypted relay") is never part of
 * it. A saved host nothing has checked yet shows only when it was last seen.
 */
export function statusMeta(
  status: HostReachability,
  lastSeenAt: number | null,
  now?: number
): { lamp: RemoteAccessLamp; label: string } {
  const seen = lastSeenAt !== null ? formatRelativeTimeFromMs(lastSeenAt, now) : ''
  switch (status) {
    case 'online':
      return { lamp: remoteAccessStatusLamp('online'), label: remoteAccessStatusWord('online') }
    case 'reconnecting':
      return {
        lamp: remoteAccessStatusLamp('connecting'),
        label: remoteAccessStatusWord('connecting')
      }
    case 'offline': {
      const word = remoteAccessStatusWord('offline')
      return {
        lamp: remoteAccessStatusLamp('offline'),
        label: seen ? `${word} · ${fillCopy('devices.lastSeen', { rel: seen })}` : word
      }
    }
    case 'needs-pairing':
      return {
        lamp: remoteAccessStatusLamp('needs_you'),
        label: remoteAccessStatusWord('needs_you')
      }
    case 'unknown':
      return {
        lamp: 'muted',
        label: seen ? fillCopy('devices.lastSeen', { rel: seen }) : 'Saved'
      }
  }
}

export interface HostRenameFormProps {
  hostName: string
  value: string
  error: string | null
  onValueChange: (value: string) => void
  onSave: (event: FormEvent) => void
  onCancel: () => void
}

/**
 * A saved computer's name as a field with Cancel and Save, in place of its
 * row: Enter saves, Escape cancels. The host picker and the Remote popover
 * rename with it.
 */
export function HostRenameForm({
  hostName,
  value,
  error,
  onValueChange,
  onSave,
  onCancel
}: HostRenameFormProps): React.JSX.Element {
  return (
    <form onSubmit={onSave} className="space-y-1.5" aria-label={`Rename ${hostName}`}>
      <Input
        value={value}
        onChange={(event) => onValueChange(event.target.value)}
        aria-label="Host name"
        autoFocus
        className="h-8 text-xs"
        onKeyDown={(event) => {
          if (event.key === 'Escape') {
            event.stopPropagation()
            onCancel()
          }
        }}
      />
      {error && (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-1.5">
        <Button type="button" variant="ghost" size="xs" onClick={onCancel}>
          Cancel
        </Button>
        <Button type="submit" size="xs">
          Save
        </Button>
      </div>
    </form>
  )
}

export interface HostSwitcherRowProps {
  host: DisplayHost
  savedRecord: SavedHost | null
  isActive: boolean
  isRenaming: boolean
  isOpening: boolean
  desktopRemoteBrowserAction: boolean
  renameValue: string
  renameError: string | null
  now?: number
  onRenameValueChange: (value: string) => void
  onSaveRename: (event: FormEvent, hostId: string) => void
  onCancelRename: () => void
  onSelect: (host: DisplayHost) => void
  onStartRename: (host: DisplayHost) => void
  onToggleArchive: (hostId: string, archived: boolean) => void
  onRequestRemove: (host: SavedHost) => void
}

export function HostSwitcherRow({
  host,
  savedRecord,
  isActive,
  isRenaming,
  isOpening,
  desktopRemoteBrowserAction,
  renameValue,
  renameError,
  now,
  onRenameValueChange,
  onSaveRename,
  onCancelRename,
  onSelect,
  onStartRename,
  onToggleArchive,
  onRequestRemove
}: HostSwitcherRowProps): React.JSX.Element {
  const meta = statusMeta(host.status, host.lastSeenAt, now)

  if (isRenaming) {
    return (
      <li className="rounded-lg bg-foreground/[0.06] p-2">
        <HostRenameForm
          hostName={host.displayName}
          value={renameValue}
          error={renameError}
          onValueChange={onRenameValueChange}
          onSave={(event) => onSaveRename(event, host.id)}
          onCancel={onCancelRename}
        />
      </li>
    )
  }

  return (
    <li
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
        disabled={isOpening}
        onClick={() => onSelect(host)}
        className="flex min-w-0 flex-1 items-center gap-2 rounded-md px-1 py-1 text-left pointer-coarse:min-h-11 disabled:cursor-not-allowed disabled:opacity-50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-focus-ring"
      >
        {host.isLocal ? (
          <Monitor size={14} aria-hidden className="shrink-0 text-muted-foreground" />
        ) : (
          <Server size={14} aria-hidden className="shrink-0 text-muted-foreground" />
        )}
        <span className="min-w-0 flex-1">
          <span className="flex items-center gap-1.5">
            <span className="truncate text-xs font-medium text-foreground">{host.displayName}</span>
            {host.tag && (
              <Tag>
                {host.tag === 'this-computer'
                  ? REMOTE_ACCESS_COPY['thisComputer.tag']
                  : REMOTE_ACCESS_COPY['picker.thisWindow']}
              </Tag>
            )}
            {host.e2eeOnly && (
              <Lock
                size={10}
                aria-label={REMOTE_ACCESS_COPY['computers.lock']}
                className="shrink-0 text-muted-foreground"
              />
            )}
            {desktopRemoteBrowserAction && (savedRecord?.routes.length ?? 0) > 0 && (
              <ExternalLink size={10} aria-hidden className="shrink-0 text-muted-foreground" />
            )}
          </span>
          <span className="mt-0.5 flex items-center gap-1.5 text-xs text-muted-foreground">
            <Lamp lamp={meta.lamp} />
            <span className="truncate">
              {isOpening
                ? 'Checking routes…'
                : desktopRemoteBrowserAction
                  ? (savedRecord?.routes.length ?? 0) > 0
                    ? `${meta.label} · Open in browser`
                    : `${meta.label} · Saved chats`
                  : meta.label}
            </span>
          </span>
        </span>
      </button>

      {!host.isLocal && savedRecord && (
        <div className="flex shrink-0 items-center gap-0.5">
          <button
            type="button"
            aria-label={`Rename ${host.displayName}`}
            onClick={() => onStartRename(host)}
            className="flex size-6 items-center justify-center rounded-md text-muted-foreground hover:bg-foreground/[0.06] hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-focus-ring"
          >
            <Edit size={12} aria-hidden />
          </button>
          <button
            type="button"
            aria-label={
              host.archived ? `Unarchive ${host.displayName}` : `Archive ${host.displayName}`
            }
            onClick={() => onToggleArchive(host.id, host.archived)}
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
            onClick={() => onRequestRemove(savedRecord)}
            className="flex size-6 items-center justify-center rounded-md text-muted-foreground hover:bg-destructive/10 hover:text-destructive focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-focus-ring"
          >
            <Trash2 size={12} aria-hidden />
          </button>
        </div>
      )}
    </li>
  )
}
