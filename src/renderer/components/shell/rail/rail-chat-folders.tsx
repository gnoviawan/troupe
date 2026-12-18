import type { SidebarLayoutRecord } from '@shared/types/sidebar-layout.types'
import { forwardRef, useRef, useState } from 'react'
import { create } from 'zustand'
import { ChevronRight, Edit, Folder, Trash2 } from '@/components/icons'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger
} from '@/components/ui/context-menu'
import { FIELD_FOCUS_CLASS, FOCUS_RING_CLASS } from '@/components/ui/panel-styles'
import { isContextMenuKey, openContextMenuFrom } from '@/lib/context-menu-key'
import { sortByKey } from '@/lib/sidebar-layout'
import { cn } from '@/lib/utils'
import { randomUUID } from '@/lib/uuid'
import { useShellLayoutStore } from '@/stores/shell-layout-store'
import { dispatchSidebarOp } from '@/stores/sidebar-layout-store'
import { setSidebarVisible } from '@/stores/sidebar-store'
import { logRailEvent } from '../shell-log'
import { isRenameKey } from './rail-chat-rename'
import { RailChatRowFrame, RailChatRowMore } from './rail-chats'
import { moveRailFocus, RAIL_ROW_ATTR, railRowKey } from './rail-keys'

/**
 * Chat folders in a project's chat list (issue #2957): a folder row that
 * folds its chats, renames in place and takes a dragged chat, between the
 * Pinned block and the rest. Folders live in the shared sidebar layout.
 */

/** The name a new folder gets until it is renamed. */
export const NEW_FOLDER_NAME = 'New folder'

const ICON = 'size-3.5'

/** The folder whose row shows the rename field (one at a time, over the whole Rail). */
export const useRailFolderRename = create<{
  editingId: string | null
  start: (id: string) => void
  stop: () => void
}>((set) => ({
  editingId: null,
  start: (id) => set({ editingId: id }),
  stop: () => set({ editingId: null })
}))

/**
 * Add a folder after the project's last one and open its rename field;
 * `chatId` is filed into it in the same step ("Move to folder → New folder").
 * `null` when there is no shared layout to hold it.
 */
export function createChatFolder(
  layout: SidebarLayoutRecord | null,
  projectId: string,
  chatId?: string
): string | null {
  if (!layout) return null
  const last = sortByKey(layout.folders, (folder) => folder.projectId === projectId).at(-1)
  const id = randomUUID()
  const added = dispatchSidebarOp({
    op: 'addFolder',
    id,
    projectId,
    name: NEW_FOLDER_NAME,
    before: null,
    after: last?.[0] ?? null
  })
  if (!added) return null
  logRailEvent('add chat folder')
  if (chatId !== undefined) dispatchSidebarOp({ op: 'fileChat', id: chatId, folderId: id })
  useRailFolderRename.getState().start(id)
  // The collapsed Rail draws no folder rows, so its name field could not show:
  // expand the Rail to name the folder there.
  if (!useShellLayoutStore.getState().railExpanded) {
    logRailEvent('expand the rail to name the new chat folder')
    setSidebarVisible(true)
  }
  return id
}

/** Fold or unfold a folder's chats, on every device. */
export function setChatFolderCollapsed(folderId: string, collapsed: boolean): void {
  logRailEvent(`${collapsed ? 'collapse' : 'expand'} chat folder`)
  dispatchSidebarOp({ op: 'setCollapsed', target: 'folder', id: folderId, collapsed })
}

/** Delete a folder: its chats go back to the project's list, where they were. */
export function removeChatFolder(folderId: string): void {
  logRailEvent('remove chat folder')
  dispatchSidebarOp({ op: 'removeFolder', id: folderId })
}

/** Rename a folder; a blank or unchanged name keeps the one it has. */
export function renameChatFolder(folderId: string, current: string, draft: string): void {
  const name = draft.trim()
  if (!name || name === current) return
  logRailEvent('rename chat folder')
  dispatchSidebarOp({ op: 'updateFolder', id: folderId, name })
}

const FOLDER_ROW_ATTR = 'data-rail-chat-folder'

/** Put focus back on a folder row once its rename field has closed. */
function focusFolderRow(field: HTMLElement, id: string): void {
  const scope = field.closest('ul') ?? document
  requestAnimationFrame(() => {
    const row = Array.from(scope.querySelectorAll<HTMLElement>(`[${FOLDER_ROW_ATTR}]`)).find(
      (element) => element.getAttribute(FOLDER_ROW_ATTR) === id
    )
    row?.focus()
  })
}

/** The folder rename field, as tall as a row, in place of the folder row. */
function RailChatFolderRenameField({ id, name }: { id: string; name: string }): React.JSX.Element {
  const [draft, setDraft] = useState(name)
  // Enter or Escape closes the field; the blur that follows must not save again.
  const done = useRef(false)
  const close = (save: boolean): void => {
    if (done.current) return
    done.current = true
    if (save) renameChatFolder(id, name, draft)
    useRailFolderRename.getState().stop()
  }
  return (
    <input
      aria-label={`Rename folder ${name}`}
      data-testid="rail-chat-folder-rename-field"
      className={cn(
        'mr-2 ml-[22px] h-7.5 w-[calc(100%-30px)] min-w-0 rounded-md border border-border bg-background px-2 text-xs text-foreground pointer-coarse:text-base',
        FIELD_FOCUS_CLASS
      )}
      value={draft}
      ref={(node) => {
        if (node && document.activeElement !== node) {
          node.focus()
          node.select()
        }
      }}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={() => close(true)}
      onKeyDown={(event) => {
        // Enter that confirms an IME composition is not a commit.
        if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
          event.preventDefault()
          focusFolderRow(event.currentTarget, id)
          close(true)
        } else if (event.key === 'Escape') {
          event.preventDefault()
          event.stopPropagation()
          focusFolderRow(event.currentTarget, id)
          close(false)
        }
      }}
    />
  )
}

interface RailChatFolderRowProps {
  id: string
  name: string
  /** Its chats (archived ones left out). */
  count: number
  collapsed: boolean
  /** The chat being dragged, when it is one of the project's: the row takes it. */
  draggedChatId?: string | null
  /** File the dragged chat into this folder. */
  onFileChat?: (chatId: string) => void
  /** Peek: the row folds, but has no menu, rename or drop. */
  readOnly?: boolean
  /**
   * The Rail filter holds the folder open: a click folds nothing, as the
   * saved fold would show only once the filter clears.
   */
  forcedOpen?: boolean
}

/**
 * A folder in a project's chat list: chevron, folder icon, name and how many
 * chats it holds. A click (or Enter) folds or unfolds its chats; right-click,
 * Shift+F10 or "…" opens Rename and Delete folder; F2 renames in place. A
 * chat of the project dropped on the row is filed into the folder.
 */
export function RailChatFolderRow({
  id,
  name,
  count,
  collapsed,
  draggedChatId = null,
  onFileChat,
  readOnly = false,
  forcedOpen = false
}: RailChatFolderRowProps): React.JSX.Element {
  const editing = useRailFolderRename((state) => state.editingId === id)
  const [dropOver, setDropOver] = useState(false)
  if (editing && !readOnly) return <RailChatFolderRenameField id={id} name={name} />
  const takes = !readOnly && draggedChatId !== null && onFileChat !== undefined
  const row = (
    <RailChatFolderFrame
      dropOver={dropOver && takes}
      onDragOver={
        takes
          ? (event) => {
              event.preventDefault()
              event.dataTransfer.dropEffect = 'move'
              setDropOver(true)
            }
          : undefined
      }
      onDragLeave={(event) => {
        if (event.currentTarget.contains(event.relatedTarget as Node | null)) return
        setDropOver(false)
      }}
      onDrop={
        takes
          ? (event) => {
              event.preventDefault()
              setDropOver(false)
              if (draggedChatId) onFileChat?.(draggedChatId)
            }
          : undefined
      }
    >
      <button
        type="button"
        aria-expanded={!collapsed}
        aria-label={`${name}, folder, ${count} ${count === 1 ? 'chat' : 'chats'}`}
        data-testid="rail-chat-folder"
        {...{ [FOLDER_ROW_ATTR]: id, [RAIL_ROW_ATTR]: 'folder' }}
        onClick={() => {
          if (!forcedOpen) setChatFolderCollapsed(id, !collapsed)
        }}
        onKeyDown={(event) => {
          if (readOnly) return
          const key = railRowKey(event)
          if (key === 'up' || key === 'down') {
            if (moveRailFocus(event.currentTarget, key === 'up' ? -1 : 1)) event.preventDefault()
            return
          }
          if ((key === 'fold' && !collapsed) || (key === 'unfold' && collapsed)) {
            event.preventDefault()
            // Held open by the filter: a fold would show only once the filter clears.
            if (!forcedOpen) setChatFolderCollapsed(id, key === 'fold')
            return
          }
          if (isRenameKey(event)) {
            event.preventDefault()
            useRailFolderRename.getState().start(id)
            return
          }
          // WebKit sends no contextmenu event for Shift+F10.
          if (!isContextMenuKey(event)) return
          event.preventDefault()
          openContextMenuFrom(event.currentTarget)
        }}
        className={cn(
          'ml-[22px] flex h-7.5 w-[calc(100%-22px)] min-w-0 items-center gap-1.5 rounded-lg pr-4 pl-3 text-left text-xs whitespace-nowrap text-muted-foreground',
          'transition-colors duration-150 ease-out hover:bg-row-hover hover:text-foreground group-data-[state=open]/rail-chat:bg-row-hover focus-visible:ring-inset',
          FOCUS_RING_CLASS
        )}
      >
        <ChevronRight
          aria-hidden="true"
          className={cn(
            'size-3 shrink-0 transition-transform duration-150 ease-out motion-reduce:transition-none',
            !collapsed && 'rotate-90'
          )}
        />
        <Folder aria-hidden="true" className="size-3.5 shrink-0" />
        <span className="min-w-0 flex-1 truncate fade-before-chat-row-actions">{name}</span>
        <span className="shrink-0 tabular-nums group-hover/rail-chat:invisible">{count}</span>
      </button>
      {!readOnly && (
        <RailChatRowMore
          aria-label={`More actions for folder ${name}`}
          onClick={(event) => openContextMenuFrom(event.currentTarget)}
        />
      )}
    </RailChatFolderFrame>
  )
  if (readOnly) return row
  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>{row}</ContextMenuTrigger>
      <ContextMenuContent className="w-48" data-testid="rail-chat-folder-menu">
        <ContextMenuItem onSelect={() => useRailFolderRename.getState().start(id)}>
          <Edit className={ICON} /> Rename
        </ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem
          variant="destructive"
          onSelect={() => removeChatFolder(id)}
          data-testid="rail-chat-folder-delete"
        >
          <Trash2 className={ICON} /> Delete folder
        </ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  )
}

/** The folder row's frame: the menu trigger, and a ring while a chat is held over it. */
const RailChatFolderFrame = forwardRef<
  HTMLDivElement,
  React.ComponentPropsWithoutRef<'div'> & { dropOver: boolean }
>(function RailChatFolderFrame({ dropOver, className, ...props }, ref) {
  return (
    <RailChatRowFrame
      ref={ref}
      data-drop-into={dropOver || undefined}
      className={cn(
        dropOver &&
          'before:pointer-events-none before:absolute before:inset-y-0 before:right-0 before:left-[22px] before:z-10 before:rounded-lg before:ring-2 before:ring-primary before:ring-inset',
        className
      )}
      {...props}
    />
  )
})
