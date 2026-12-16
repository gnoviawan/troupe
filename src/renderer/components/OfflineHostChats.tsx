import { useEffect, useState } from 'react'
import {
  Archive,
  ArchiveRestore,
  ArrowLeft,
  KeyRound,
  RefreshCw,
  WifiOff
} from '@/components/icons'
import {
  fillCopy,
  REMOTE_ACCESS_COPY
} from '@/components/settings/remote-access/remote-access-copy'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { OFFLINE_SAVED_CHATS_LABEL, type OfflineCachedChatSummary } from '@/lib/host-management'
import { formatRelativeTimeFromMs } from '@/lib/relative-time'
import { cn } from '@/lib/utils'

export interface OfflineHostChatsProps {
  hostName: string
  chats: readonly OfflineCachedChatSummary[]
  loading?: boolean
  reconnecting?: boolean
  /** The host refused this device's key and it is gone: the action pairs again (#2983). */
  needsPairing?: boolean
  archived?: boolean
  onReconnect?: () => void
  onToggleArchive?: () => void
  onSelectChat?: (chat: OfflineCachedChatSummary) => void
  /** Pre-select a cached chat (for example from a cold push deep link) once it loads. */
  requestedChatId?: string | null
  onRequestedChatConsumed?: () => void
  now?: number
  className?: string
}

/**
 * Read-only cached chat list shown when a saved host cannot be reached.
 * Archive is strictly local to this device and never mutates the remote host.
 */
export function OfflineHostChats({
  hostName,
  chats,
  loading = false,
  reconnecting = false,
  needsPairing = false,
  archived,
  onReconnect,
  onToggleArchive,
  onSelectChat,
  requestedChatId,
  onRequestedChatConsumed,
  now,
  className
}: OfflineHostChatsProps): React.JSX.Element {
  const [selectedChatId, setSelectedChatId] = useState<string | null>(null)
  const matchingRequestedChatId =
    requestedChatId && chats.some((chat) => chat.chatId === requestedChatId)
      ? requestedChatId
      : null
  const activeChatId = selectedChatId ?? matchingRequestedChatId
  const selectedChat = activeChatId
    ? (chats.find((chat) => chat.chatId === activeChatId) ?? null)
    : null

  useEffect(() => {
    if (!matchingRequestedChatId) return
    if (selectedChatId !== matchingRequestedChatId) {
      setSelectedChatId(matchingRequestedChatId)
      return
    }
    onRequestedChatConsumed?.()
  }, [matchingRequestedChatId, selectedChatId, onRequestedChatConsumed])

  return (
    <section
      aria-label={`Saved chats for ${hostName}`}
      data-testid="offline-host-chats"
      className={cn('space-y-2', className)}
    >
      <div
        role="status"
        className="flex items-start justify-between gap-2 rounded-lg border border-warning/30 bg-warning/10 px-2.5 py-2 text-xs text-warning"
      >
        <div className="flex min-w-0 items-start gap-2">
          {needsPairing ? (
            <KeyRound size={14} aria-hidden className="mt-0.5 shrink-0" />
          ) : (
            <WifiOff size={14} aria-hidden className="mt-0.5 shrink-0" />
          )}
          <div className="min-w-0 space-y-0.5">
            <div className="font-medium text-foreground">{OFFLINE_SAVED_CHATS_LABEL}</div>
            <div className="text-muted-foreground">
              {reconnecting
                ? 'Reconnecting…'
                : needsPairing
                  ? fillCopy('hosts.needsPairing', { host: hostName })
                  : `${hostName} is currently unreachable.`}
            </div>
          </div>
        </div>
        {onReconnect && (
          <Button
            type="button"
            variant="secondary"
            size="xs"
            disabled={reconnecting}
            onClick={onReconnect}
            className="shrink-0"
          >
            {reconnecting ? (
              <Spinner size={12} decorative className="mr-1" />
            ) : needsPairing ? (
              <KeyRound size={12} aria-hidden className="mr-1" />
            ) : (
              <RefreshCw size={12} aria-hidden className="mr-1" />
            )}
            {reconnecting
              ? 'Reconnecting…'
              : needsPairing
                ? REMOTE_ACCESS_COPY['devices.legacy.pairAgain']
                : 'Reconnect'}
          </Button>
        )}
      </div>

      {selectedChat ? (
        <div className="space-y-2 rounded-lg border border-border bg-card p-2">
          <div className="flex items-center justify-between gap-2 border-b-[0.5px] border-border pb-1.5">
            <Button
              type="button"
              variant="ghost"
              size="xs"
              onClick={() => setSelectedChatId(null)}
              className="gap-1 px-1.5"
            >
              <ArrowLeft size={12} aria-hidden />
              Back
            </Button>
            <span className="min-w-0 flex-1 truncate text-xs font-medium text-foreground">
              {selectedChat.title}
            </span>
          </div>
          {selectedChat.messages.length === 0 ? (
            <p className="px-1 py-2 text-xs text-muted-foreground">No saved messages.</p>
          ) : (
            <ol className="max-h-48 space-y-1.5 overflow-y-auto pr-1 text-xs">
              {selectedChat.messages.map((message, index) => (
                <li
                  key={`${selectedChat.chatId}-${index}`}
                  className={cn(
                    'rounded-md px-2 py-1.5',
                    message.role === 'user'
                      ? 'bg-foreground/[0.06] text-foreground'
                      : 'bg-background text-secondary-foreground'
                  )}
                >
                  <div className="mb-0.5 text-2xs font-medium text-muted-foreground">
                    {message.role === 'user' ? 'You' : 'Agent'}
                  </div>
                  <p className="whitespace-pre-wrap break-words">{message.content}</p>
                </li>
              ))}
            </ol>
          )}
        </div>
      ) : loading ? (
        <div className="flex items-center gap-2 px-2 py-3 text-xs text-muted-foreground">
          <Spinner size={12} decorative />
          Loading saved chats…
        </div>
      ) : chats.length === 0 ? (
        <p className="px-2 py-2 text-xs text-muted-foreground">
          No saved chats cached on this device.
        </p>
      ) : (
        <ul aria-label="Cached chats" className="max-h-48 space-y-0.5 overflow-y-auto">
          {chats.map((chat) => {
            const age = chat.updatedAt !== null ? formatRelativeTimeFromMs(chat.updatedAt, now) : ''
            return (
              <li key={chat.chatId}>
                <button
                  type="button"
                  onClick={() => {
                    if (onSelectChat) onSelectChat(chat)
                    else setSelectedChatId(chat.chatId)
                  }}
                  className="flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-xs transition-colors hover:bg-foreground/[0.06] focus-visible:bg-foreground/[0.06] focus-visible:outline-none"
                >
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-medium text-foreground">{chat.title}</span>
                    {chat.preview && (
                      <span className="block truncate text-muted-foreground">{chat.preview}</span>
                    )}
                  </span>
                  {age && (
                    <span className="shrink-0 tabular-nums text-muted-foreground">{age}</span>
                  )}
                </button>
              </li>
            )
          })}
        </ul>
      )}

      {onToggleArchive && archived !== undefined && (
        <div className="flex items-center justify-between gap-2 border-t-[0.5px] border-border pt-2">
          <span className="text-xs text-muted-foreground">
            Archive is local to this device only.
          </span>
          <Button type="button" variant="ghost" size="xs" onClick={onToggleArchive}>
            {archived ? (
              <ArchiveRestore size={12} aria-hidden className="mr-1" />
            ) : (
              <Archive size={12} aria-hidden className="mr-1" />
            )}
            {archived ? 'Unarchive' : 'Archive'}
          </Button>
        </div>
      )}
    </section>
  )
}
