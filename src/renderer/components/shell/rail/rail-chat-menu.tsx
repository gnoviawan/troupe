import type { ReactNode } from 'react'
import { ReloadChatMenuItem } from '@/components/chat/ReloadChatMenuItem'
import {
  Archive,
  ArchiveRestore,
  ArrowDown,
  ArrowUp,
  Columns2,
  Copy,
  Edit,
  Folder,
  FolderOpen,
  FolderPlus,
  Hash,
  Pin,
  PopOut,
  RotateCcw,
  Terminal,
  Trash2
} from '@/components/icons'
import type { ProjectChatEntry } from '@/components/sidebar/project-chat-row'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuRadioGroup,
  ContextMenuRadioItem,
  ContextMenuSeparator,
  ContextMenuSub,
  ContextMenuSubContent,
  ContextMenuSubTrigger,
  ContextMenuTrigger
} from '@/components/ui/context-menu'
import { isThreadWindowSupported, popOutThread } from '@/lib/thread-window'
import type { ChatRowMenuActions } from '../use-chat-row-menu-actions'
import type { ChatArrange } from './rail-chat-arrange'

const ICON = 'size-3.5'

interface RailChatMenuProps {
  entry: ProjectChatEntry
  actions: Omit<ChatRowMenuActions, 'onDelete'>
  /** Opens the delete confirm. The menu never deletes by itself. */
  onRequestDelete: (entry: ProjectChatEntry) => void
  /** Project and quick chats: rename in place (a host local alias). Older chats have none. */
  onRename?: (entry: ProjectChatEntry) => void
  /**
   * A quick or older chat. It has no project pane, so "Open in split" and
   * "Open terminal here" (both open in a project pane) are not shown.
   */
  noProject?: boolean
  onOpenChange?: (open: boolean) => void
  /** Pin and move a project chat (shared sidebar layout); absent: no such items. */
  arrange?: ChatArrange
  /** The row's `RailChatRowFrame` (`asChild` trigger). */
  children: ReactNode
}

/**
 * The right-click menu of a Rail chat row (Paper "Chat row menu"): reload,
 * split and open in a new window (browser clients only, #2476), then the
 * chat's folder (terminal, file manager, path), then its reference and id,
 * then Rename (project and quick chats) and Delete chat behind a confirm. A
 * chat with no cwd keeps the folder items, disabled.
 */
export function RailChatMenu({
  entry,
  actions,
  onRequestDelete,
  onRename,
  noProject = false,
  onOpenChange,
  arrange,
  children
}: RailChatMenuProps): React.JSX.Element {
  const { cwd } = entry
  return (
    <ContextMenu onOpenChange={onOpenChange}>
      <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
      <ContextMenuContent className="w-56" data-testid="rail-chat-menu">
        <ReloadChatMenuItem sessionId={entry.id} iconClassName="size-3.5" />
        {!noProject && (
          <ContextMenuItem onSelect={() => actions.onOpenInSplit(entry)}>
            <Columns2 className={ICON} /> Open in split
          </ContextMenuItem>
        )}
        {isThreadWindowSupported() && (
          <ContextMenuItem onSelect={() => popOutThread(entry.id, 'rail-chat-menu')}>
            <PopOut className={ICON} /> Open in new window
          </ContextMenuItem>
        )}
        {arrange?.archived && (
          <>
            <ContextMenuSeparator />
            <ContextMenuItem
              onSelect={() => arrange.archive(false)}
              data-testid="rail-chat-unarchive"
            >
              <ArchiveRestore className={ICON} /> Unarchive
            </ContextMenuItem>
          </>
        )}
        {arrange && !arrange.archived && (
          <>
            <ContextMenuSeparator />
            <ContextMenuItem
              onSelect={() => arrange.pin(!arrange.pinned)}
              data-testid="rail-chat-pin"
            >
              <Pin className={ICON} /> {arrange.pinned ? 'Unpin' : 'Pin'}
            </ContextMenuItem>
            <ContextMenuItem
              disabled={!arrange.canMoveUp}
              onSelect={() => arrange.move(-1)}
              data-testid="rail-chat-move-up"
            >
              <ArrowUp className={ICON} /> Move up
            </ContextMenuItem>
            <ContextMenuItem
              disabled={!arrange.canMoveDown}
              onSelect={() => arrange.move(1)}
              data-testid="rail-chat-move-down"
            >
              <ArrowDown className={ICON} /> Move down
            </ContextMenuItem>
            {arrange.placed && !arrange.pinned && (
              <ContextMenuItem
                disabled={arrange.sortLocked}
                onSelect={arrange.reset}
                data-testid="rail-chat-reset-position"
              >
                <RotateCcw className={ICON} /> Reset position
              </ContextMenuItem>
            )}
            {arrange.sortLocked && (
              <p
                className="px-2 pb-1.5 text-xs text-muted-foreground"
                data-testid="rail-chat-sort-hint"
              >
                Switch to Recent activity to reorder
              </p>
            )}
            <ContextMenuSub>
              <ContextMenuSubTrigger data-testid="rail-chat-move-to-folder">
                <Folder className={ICON} /> Move to folder
              </ContextMenuSubTrigger>
              <ContextMenuSubContent className="w-48">
                {arrange.folders.length > 0 && (
                  <>
                    <ContextMenuRadioGroup
                      value={arrange.folderId ?? ''}
                      onValueChange={(folderId: string) => arrange.file(folderId || null)}
                    >
                      <ContextMenuRadioItem value="">No folder</ContextMenuRadioItem>
                      {arrange.folders.map((folder) => (
                        <ContextMenuRadioItem key={folder.id} value={folder.id}>
                          {folder.name}
                        </ContextMenuRadioItem>
                      ))}
                    </ContextMenuRadioGroup>
                    <ContextMenuSeparator />
                  </>
                )}
                <ContextMenuItem onSelect={arrange.fileNew} data-testid="rail-chat-new-folder">
                  <FolderPlus className={ICON} /> New folder
                </ContextMenuItem>
              </ContextMenuSubContent>
            </ContextMenuSub>
            <ContextMenuItem onSelect={() => arrange.archive(true)} data-testid="rail-chat-archive">
              <Archive className={ICON} /> Archive
            </ContextMenuItem>
          </>
        )}
        <ContextMenuSeparator />
        {!noProject && (
          <ContextMenuItem disabled={!cwd} onSelect={() => void actions.onOpenTerminal(entry)}>
            <Terminal className={ICON} /> Open terminal here
          </ContextMenuItem>
        )}
        <ContextMenuItem
          disabled={!cwd}
          onSelect={() => {
            if (cwd) void actions.onOpenInFileExplorer(cwd)
          }}
        >
          <FolderOpen className={ICON} /> Open in file explorer
        </ContextMenuItem>
        <ContextMenuItem
          disabled={!cwd}
          onSelect={() => {
            if (cwd) void actions.onCopyPath(cwd)
          }}
        >
          <Copy className={ICON} /> Copy path
        </ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem onSelect={() => void actions.onCopyChatReference(entry)}>
          <Copy className={ICON} /> Copy chat reference
        </ContextMenuItem>
        <ContextMenuItem onSelect={() => void actions.onCopyChatId(entry)}>
          <Hash className={ICON} /> Copy chat ID
        </ContextMenuItem>
        <ContextMenuSeparator />
        {onRename && (
          <ContextMenuItem onSelect={() => onRename(entry)}>
            <Edit className={ICON} /> Rename
          </ContextMenuItem>
        )}
        <ContextMenuItem variant="destructive" onSelect={() => onRequestDelete(entry)}>
          <Trash2 className={ICON} /> Delete chat
        </ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  )
}
