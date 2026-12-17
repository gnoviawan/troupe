import { useCallback, useMemo, useRef, useState } from 'react'
import { ChatDeleteConfirmDialog } from '@/components/chat/ChatHistoryTab'
import { Pin } from '@/components/icons'
import { ProjectIcon } from '@/components/ProjectIcon'
import {
  CHAT_LIVE_STATE_WORD,
  ChatRowTrail,
  type ProjectChatEntry
} from '@/components/sidebar/project-chat-row'
import { usePaneDnd } from '@/hooks/use-pane-dnd'
import { isContextMenuKey, openContextMenuFrom } from '@/lib/context-menu-key'
import { formatRailRelativeTime } from '@/lib/relative-time'
import { ownEntry } from '@/lib/sidebar-layout'
import { cn } from '@/lib/utils'
import { useAcpStore } from '@/stores/acp-store'
import { useSidebarLayout } from '@/stores/sidebar-layout-store'
import type { Project } from '@/types/project'
import type { ChatCardData } from '../chat-cards'
import {
  RAIL_HOVER_PANEL_PADDING,
  RAIL_PROJECT_ROW_HEIGHT,
  RAIL_ROW_GAP,
  railChatsListId
} from '../rail-layout'
import { logRailEvent } from '../shell-log'
import { useChatCardActions } from '../use-chat-card-actions'
import { type ChatRowMenuActions, useChatRowMenuActions } from '../use-chat-row-menu-actions'
import { isOpenChatCard, useChatLiveState, useProjectChats } from '../use-project-chats'
import { RailChatAgents, stackAgentIds } from './rail-agent-stack'
import { RailArchivedShelf } from './rail-archived-shelf'
import {
  type ChatArrange,
  type ChatDropEdge,
  chatDropEdge,
  chatMoveKey,
  railChatListRows,
  useChatArrange
} from './rail-chat-arrange'
import { RailChatFolderRow, useRailFolderRename } from './rail-chat-folders'
import { RailChatMenu } from './rail-chat-menu'
import {
  isRenameKey,
  RAIL_CHAT_ROW_ATTR,
  type RailChatRename,
  RailChatRenameField,
  useRailChatRename
} from './rail-chat-rename'
import {
  RailChatGroup,
  RailChatIcon,
  RailChatItem,
  RailChatList,
  RailChatRow,
  RailChatRowFrame,
  RailChatRowMore,
  RailChatRowPopout,
  RailChatStatusDot,
  RailChatTitle,
  RailChatTooltip,
  RailChatTrailSlot,
  RailShowMore,
  railOpenRowIndex
} from './rail-chats'
import { RailDensityProvider, useRailCollapsed } from './rail-density'
import { useRailFilterHit } from './rail-filter'
import { useProjectChatsExpanded } from './rail-folds'
import {
  RailHoverPanel,
  RailHoverPanelContent,
  RailHoverPanelProjectRow,
  RailHoverPanelTrigger
} from './rail-hover-panel'
import {
  focusRailNeighbour,
  focusRailProject,
  moveRailFocus,
  RAIL_ROW_ATTR,
  RAIL_ROW_PROJECT_ATTR,
  railRowKey
} from './rail-keys'
import { RailWorktreeBranch } from './worktree-switcher'

/**
 * The chat peek opens 4px above the project row that sits on top of the
 * chats, so its project row and chat rows line up with the Rail icons.
 */
const PEEK_ALIGN_OFFSET = -(RAIL_PROJECT_ROW_HEIGHT + RAIL_ROW_GAP + RAIL_HOVER_PANEL_PADDING)

/** A click this soon after a drag ends is the tail of the drag, not an open. */
const CLICK_AFTER_DRAG_MS = 250

interface RailProjectChatRowProps extends React.ComponentPropsWithoutRef<'button'> {
  card: ChatCardData
  open: boolean
  dragging: boolean
  /**
   * Only the open project's chats drag into a pane: a pane takes no chat of
   * another project, so its drop zones must not light up for one.
   */
  canDrag: boolean
  onOpenChat: (entry: ProjectChatEntry) => void
  onDragChat: (entry: ProjectChatEntry, event: React.DragEvent) => void
  onDragChatEnd: () => void
  menuActions: Omit<ChatRowMenuActions, 'onDelete'>
  onRequestDelete: (entry: ProjectChatEntry) => void
  /**
   * Opens the row's inline rename field (menu "Rename" or F2). Absent on an
   * archived row: the Archived shelf has no rename field, so it offers none.
   */
  onRequestRename?: (entry: ProjectChatEntry) => void
  onMenuOpenChange: (open: boolean) => void
  /** Pin and move this chat (shared sidebar layout); absent on the peek or before it is read. */
  arrange?: ChatArrange
  /**
   * The project of a Rail row (not the peek's): the row takes Up, Down and
   * Left (to this project) whether or not the shared layout is read yet.
   */
  railProjectId?: string
  /** The chat being dragged, when it is one this row could take (see `ChatArrange.takes`). */
  reorderDraggedId?: string | null
  /** Where the dragged chat would land on this row: the insertion line shows there. */
  dropEdge?: ChatDropEdge
  /** The dragged chat is over this row's `edge` (`null`: it left the row). */
  onDropMark?: (edge: ChatDropEdge | null) => void
}

/**
 * One chat of the project: agent icon, title and the live trail. On the
 * collapsed Rail the trail gives way to a status dot on the icon; the status
 * stays in the accessible name. Drag the row onto a pane edge to split, or
 * into a pane to open the chat there. Right-click, Shift+F10 or the "…"
 * button (shown on hover, in place of the trail) opens the chat row menu; the
 * pop out button beside it opens the chat in a window of its own (#2476).
 * "Rename" in the menu, or F2 on the focused row, renames the chat in place.
 */
function RailProjectChatRow({
  card,
  open,
  dragging,
  canDrag,
  onOpenChat,
  onDragChat,
  onDragChatEnd,
  menuActions,
  onRequestDelete,
  onRequestRename,
  onMenuOpenChange,
  arrange,
  railProjectId,
  reorderDraggedId,
  dropEdge,
  onDropMark,
  ...props
}: RailProjectChatRowProps): React.JSX.Element {
  const { entry } = card
  const collapsed = useRailCollapsed()
  const { liveState } = useChatLiveState(entry.id)
  const statusWord = CHAT_LIVE_STATE_WORD[liveState]
  const dragEndedAt = useRef<number | null>(null)
  const time = formatRailRelativeTime(entry.lastActivityAt)
  const ago = time === 'now' || !time ? time : `${time} ago`
  const agentCount = stackAgentIds(entry.agents).length
  return (
    <RailChatMenu
      entry={entry}
      actions={menuActions}
      onRequestDelete={onRequestDelete}
      onRename={onRequestRename}
      onOpenChange={onMenuOpenChange}
      arrange={arrange}
    >
      <RailChatRowFrame
        data-drop-edge={dropEdge}
        className={cn(
          // The insertion line of a chat dropped here, between this row and its neighbour.
          dropEdge &&
            'before:pointer-events-none before:absolute before:inset-x-1 before:z-10 before:h-0.5 before:rounded-full before:bg-primary',
          dropEdge === 'before' && 'before:-top-px',
          dropEdge === 'after' && 'before:-bottom-px'
        )}
        onDragOver={
          reorderDraggedId && arrange?.takes(reorderDraggedId)
            ? (event) => {
                event.preventDefault()
                event.dataTransfer.dropEffect = 'move'
                const rect = event.currentTarget.getBoundingClientRect()
                onDropMark?.(chatDropEdge(event.clientY, rect))
              }
            : undefined
        }
        onDragLeave={
          dropEdge
            ? (event) => {
                // Moving onto a child of the row is still over the row.
                if (event.currentTarget.contains(event.relatedTarget as Node | null)) return
                onDropMark?.(null)
              }
            : undefined
        }
        onDrop={
          reorderDraggedId && arrange?.takes(reorderDraggedId)
            ? (event) => {
                event.preventDefault()
                const rect = event.currentTarget.getBoundingClientRect()
                arrange.drop(reorderDraggedId, chatDropEdge(event.clientY, rect))
                // The move can take the dragged row out of the list, and an unmounted
                // drag source gets no dragend: end the drag here, as a pane drop does.
                onDragChatEnd()
              }
            : undefined
        }
      >
        <RailChatTooltip
          title={entry.title}
          state={liveState}
          detail={[entry.startedByLabel, ago].filter(Boolean).join(' · ')}
        >
          <RailChatRow
            open={open}
            nested
            dragging={dragging}
            draggable={canDrag}
            onDragStart={
              canDrag
                ? (event) => {
                    dragEndedAt.current = null
                    onDragChat(entry, event)
                  }
                : undefined
            }
            onDragEnd={
              canDrag
                ? () => {
                    dragEndedAt.current = performance.now()
                    onDragChatEnd()
                  }
                : undefined
            }
            onClick={() => {
              const endedAt = dragEndedAt.current
              dragEndedAt.current = null
              if (endedAt !== null && performance.now() - endedAt < CLICK_AFTER_DRAG_MS) return
              onOpenChat(entry)
            }}
            {...{
              [RAIL_CHAT_ROW_ATTR]: entry.id,
              [RAIL_ROW_ATTR]: railProjectId === undefined ? undefined : 'chat',
              [RAIL_ROW_PROJECT_ATTR]: railProjectId
            }}
            onKeyDown={(event) => {
              // The Rail's rows (not the peek's): Up and Down move between them, Left goes to the
              // project, P pins or unpins and E archives (an archived row unarchives).
              const rowKey = railProjectId === undefined ? null : railRowKey(event)
              if (rowKey === 'up' || rowKey === 'down') {
                if (moveRailFocus(event.currentTarget, rowKey === 'up' ? -1 : 1)) {
                  event.preventDefault()
                }
                return
              }
              if (rowKey === 'fold' && railProjectId !== undefined) {
                if (focusRailProject(event.currentTarget, railProjectId)) event.preventDefault()
                return
              }
              if (rowKey === 'pin' && arrange && !arrange.archived) {
                event.preventDefault()
                arrange.pin(!arrange.pinned)
                return
              }
              if (rowKey === 'archive' && arrange && railProjectId !== undefined) {
                event.preventDefault()
                // The row leaves its list (to the shelf, or back from it): hand focus on first.
                focusRailNeighbour(event.currentTarget, railProjectId)
                arrange.archive(!arrange.archived)
                return
              }
              if (onRequestRename && isRenameKey(event)) {
                event.preventDefault()
                onRequestRename(entry)
                return
              }
              const step = arrange ? chatMoveKey(event) : null
              if (step !== null) {
                event.preventDefault()
                arrange?.move(step)
                return
              }
              // WebKit sends no contextmenu event for Shift+F10.
              if (!isContextMenuKey(event)) return
              event.preventDefault()
              openContextMenuFrom(event.currentTarget)
            }}
            aria-label={[
              entry.title,
              arrange?.pinned ? 'pinned' : null,
              agentCount >= 2 ? `${agentCount} agents` : null,
              entry.startedByLabel,
              statusWord
            ]
              .filter(Boolean)
              .join(', ')}
            {...props}
          >
            <RailChatIcon>
              <RailChatAgents
                agentId={entry.agentId}
                agentConfigId={entry.agentConfigId}
                agents={entry.agents}
              />
              {collapsed && <RailChatStatusDot state={liveState} />}
            </RailChatIcon>
            <RailChatTitle>{entry.title}</RailChatTitle>
            {arrange?.pinned && !collapsed && (
              <Pin
                size={10}
                aria-hidden="true"
                className="shrink-0 text-muted-foreground"
                data-testid="rail-chat-pinned"
              />
            )}
            {!collapsed && (
              <RailChatTrailSlot>
                <ChatRowTrail
                  variant="rail"
                  liveState={liveState}
                  lastActivityAt={entry.lastActivityAt}
                />
              </RailChatTrailSlot>
            )}
          </RailChatRow>
        </RailChatTooltip>
        <RailChatRowPopout
          sessionId={entry.id}
          title={entry.title}
          source="rail-project-chat-row"
        />
        <RailChatRowMore
          aria-label={`More actions for ${entry.title}`}
          onClick={(event) => openContextMenuFrom(event.currentTarget)}
        />
      </RailChatRowFrame>
    </RailChatMenu>
  )
}

/**
 * Collapses or expands the chat list under the project row. The grid row
 * goes 0fr ↔ 1fr (the rows below follow it), and the chats fade with a 4px
 * lift: 200ms open, 150ms close, on the strong ease-out. Transitions, so a
 * quick second toggle reverses from where it is. Nothing moves on first
 * paint, and nothing moves with reduced motion. A closed list is `inert`.
 */
function RailChatCollapse({
  hidden,
  children
}: {
  hidden: boolean
  children: React.ReactNode
}): React.JSX.Element {
  return (
    <div
      data-rail-chats-collapse={hidden ? 'closed' : 'open'}
      // React 18 has no boolean `inert`; an empty string sets the attribute.
      {...(hidden ? { inert: '' } : {})}
      className={cn(
        'grid transition-[grid-template-rows] ease-[cubic-bezier(0.23,1,0.32,1)] motion-reduce:transition-none',
        hidden ? 'grid-rows-[0fr] duration-150' : 'grid-rows-[1fr] duration-200'
      )}
    >
      <div className="min-h-0 overflow-hidden">
        <div
          className={cn(
            'transition-[opacity,translate] ease-[cubic-bezier(0.23,1,0.32,1)] motion-reduce:transition-none',
            hidden
              ? '-translate-y-1 opacity-0 duration-150'
              : 'translate-y-0 opacity-100 duration-200'
          )}
        >
          {children}
        </div>
      </div>
    </div>
  )
}

interface RailProjectChatsProps {
  project: Project
  /**
   * This is the open project: its list carries `data-open-project`, and only
   * its rows drag into a pane.
   */
  isOpenProject?: boolean
  /** Inside the chat peek: rows take the 6% hover fill of the hover panel. */
  peek?: boolean
  /** Peek only: the chat whose Rail icon the pointer is on (hover fill). */
  highlightedChatId?: string | null
  /** Runs after a row opens its chat. */
  onChatOpened?: (entry: ProjectChatEntry) => void
  /** Runs when a row starts a drag into a pane. */
  onChatDragStart?: () => void
  /** Runs when that drag ends (dropped or cancelled). */
  onChatDragEnd?: () => void
  /**
   * Peek only: the owner's delete request. The peek closes while the confirm
   * is open, so the confirm lives with the Rail list, not in the peek.
   */
  onRequestDelete?: (entry: ProjectChatEntry) => void
  /** Peek only: a row menu opened or closed (the peek stays open meanwhile). */
  onChatMenuOpenChange?: (open: boolean) => void
  /**
   * Peek only: the owner's rename state, so a rename started in the peek
   * keeps the peek open and outlives a peek re-render.
   */
  rename?: RailChatRename
}

/**
 * A project's chats in the Rail (Sidebar V2), under its row whether or not
 * it is the open project: the chat cards scoped
 * by the worktree pick, newest first; the first five, then
 * "Show N more". A click opens or focuses the chat (a chat of another
 * project switches to that project first); a drag onto a pane edge
 * splits the pane, a drag into a pane opens the chat there.
 *
 * Collapsed Rail: one agent icon per chat at the same y, "···" for "Show N
 * more", and a hover peek next to the Rail with the project row and these
 * rows drawn expanded.
 */
export function RailProjectChats({
  project,
  isOpenProject = false,
  peek = false,
  highlightedChatId = null,
  onChatOpened,
  onChatDragStart,
  onChatDragEnd,
  onRequestDelete,
  onChatMenuOpenChange,
  rename: renameProp
}: RailProjectChatsProps): React.JSX.Element | null {
  const collapsed = useRailCollapsed()
  const { cards: allCards, archived: allArchived, openChatId } = useProjectChats(project)
  // The Rail filter: a project kept for some of its chats lists only those,
  // unfolded and in full, with no Archived shelf. Kept by its own (or its
  // group's) name, it lists as it is. The peek is not filtered.
  const filterHit = useRailFilterHit(project.id)
  const narrowed = !peek && filterHit !== undefined && !filterHit.all
  const cards = useMemo(
    () =>
      narrowed ? allCards.filter((card) => filterHit.chatIds.includes(card.entry.id)) : allCards,
    [narrowed, allCards, filterHit]
  )
  const archived = narrowed ? [] : allArchived
  // Archived chats take Unarchive from the same arrange actions as the rest.
  const arrangeCards = useMemo(() => [...allCards, ...allArchived], [allCards, allArchived])
  const layout = useSidebarLayout()
  // A folder of this project being named keeps the list open, so its field shows.
  const namingFolderId = useRailFolderRename((state) =>
    state.editingId !== null &&
    ownEntry(layout?.folders ?? {}, state.editingId)?.projectId === project.id
      ? state.editingId
      : null
  )
  const namingFolder = namingFolderId !== null
  // The peek always lists the chats: it is how the collapsed Rail shows them.
  const hidden = !useProjectChatsExpanded(project.id) && !peek && !namingFolder && !narrowed
  // While the filter narrows the list, a folder shows when it holds a match, its
  // own name matched (empty or not), or it is being named (a new folder is empty).
  const keptFolders = useMemo(
    () =>
      narrowed
        ? namingFolderId === null
          ? filterHit.folderIds
          : [...filterHit.folderIds, namingFolderId]
        : null,
    [narrowed, filterHit, namingFolderId]
  )
  const { onOpen } = useChatCardActions()
  const { onDelete, ...menuActions } = useChatRowMenuActions(project.id)
  const arrangeFor = useChatArrange(project.id, arrangeCards)
  const [deleteTarget, setDeleteTarget] = useState<ProjectChatEntry | null>(null)
  const [chatMenuOpen, setChatMenuOpen] = useState(false)
  const groupRef = useRef<HTMLDivElement>(null)
  const requestDelete = onRequestDelete ?? setDeleteTarget
  const changeChatMenuOpen = onChatMenuOpenChange ?? setChatMenuOpen
  // A folded chain's card shows its root's title; a refused rename puts back
  // the title stored on the renamed (terminal) session itself.
  const storedTitleOf = useCallback(
    (id: string) => {
      if (!cards.some((card) => card.entry.id === id)) return undefined
      const stored = useAcpStore.getState().sessionIndex.find((entry) => entry.id === id)
      return stored?.title ?? ''
    },
    [cards]
  )
  const ownRename = useRailChatRename(storedTitleOf)
  const rename = renameProp ?? ownRename
  // The collapsed Rail draws no folder rows: its chats stand in a flat column.
  // The chat being renamed stays under a folded folder, so its field shows.
  const rows = useMemo(
    () =>
      railChatListRows(
        cards,
        layout,
        project.id,
        collapsed && !peek,
        keptFolders,
        rename.editingId
      ),
    [cards, layout, project.id, collapsed, peek, keptFolders, rename.editingId]
  )
  // The folder being named stays past the row limit, so its field shows.
  const editingFolderId = useRailFolderRename((state) => state.editingId)
  // A collapsed row is a bare icon: its rename field shows in the peek.
  const showRenameField = (id: string): boolean => rename.editingId === id && (!collapsed || peek)
  const { startChatDrag, endChatDrag, dragPayload } = usePaneDnd()
  const [hoveredChatId, setHoveredChatId] = useState<string | null>(null)
  const [peekOpen, setPeekOpen] = useState(false)
  // A drag from the peek keeps the peek mounted (hidden) until the drag
  // ends: an unmounted drag source gets no dragend, so the drop zones
  // would stay up after a cancelled drag.
  const [peekDragging, setPeekDragging] = useState(false)
  const draggedChatId = dragPayload?.type === 'chat' ? dragPayload.sessionId : null

  const openChat = useCallback(
    (entry: ProjectChatEntry) => {
      logRailEvent(`${peek ? 'peek ' : ''}open chat ${entry.id}`)
      onOpen(entry)
      onChatOpened?.(entry)
    },
    [onOpen, onChatOpened, peek]
  )
  const closePeek = useCallback(() => setPeekOpen(false), [])
  // Close on the next frame: the browser takes the drag image after
  // dragstart, so the source must still be visible then.
  const closePeekAfterDragStart = useCallback(() => {
    requestAnimationFrame(() => setPeekOpen(false))
  }, [])
  const startPeekDrag = useCallback(() => {
    setPeekDragging(true)
    closePeekAfterDragStart()
  }, [closePeekAfterDragStart])
  const endPeekDrag = useCallback(() => setPeekDragging(false), [])
  const dragChat = useCallback(
    (entry: ProjectChatEntry, event: React.DragEvent) => {
      logRailEvent(`${peek ? 'peek ' : ''}drag chat ${entry.id}`)
      startChatDrag(entry.id, event)
      if (collapsed) closePeekAfterDragStart()
      onChatDragStart?.()
    },
    [startChatDrag, peek, collapsed, closePeekAfterDragStart, onChatDragStart]
  )
  const [dropMark, setDropMark] = useState<{ id: string; edge: ChatDropEdge } | null>(null)
  const endDragChat = useCallback(() => {
    setDropMark(null)
    endChatDrag()
    onChatDragEnd?.()
  }, [endChatDrag, onChatDragEnd])
  // A chat of this list being dragged can be dropped between its rows to reorder them.
  const reorderDraggedId =
    !peek && draggedChatId && cards.some((card) => card.entry.id === draggedChatId)
      ? draggedChatId
      : null

  // The confirm outlives the row (a deleted chat's row goes away).
  const deleteConfirm = peek ? null : (
    <ChatDeleteConfirmDialog
      open={deleteTarget !== null}
      onOpenChange={(open) => {
        if (!open) setDeleteTarget(null)
      }}
      title={deleteTarget?.title ?? ''}
      onConfirm={() => {
        if (deleteTarget) {
          logRailEvent(`delete chat ${deleteTarget.id}`)
          onDelete(deleteTarget)
        }
      }}
      onClosed={() => groupRef.current?.querySelector<HTMLElement>('button')?.focus()}
    />
  )

  // The collapsed Rail has no chevron: a hidden list is simply not drawn.
  if ((rows.length === 0 && archived.length === 0) || (hidden && collapsed)) return deleteConfirm
  const group = (
    <RailChatGroup
      ref={groupRef}
      expandedKey={peek ? undefined : project.id}
      id={peek ? undefined : railChatsListId(project.id)}
      total={rows.length}
      pinnedIndex={railOpenRowIndex(rows, openChatId)}
      showAll={narrowed}
      data-testid={peek ? 'rail-chat-peek-chats' : 'rail-project-chats'}
      // Marks the open project's list (every project lists its chats).
      data-open-project={(isOpenProject && !peek) || undefined}
      // No block fade: each row and its icon travel to the collapsed square
      // with the width (`RailChatRow` `nested`); only titles and trails fade.
    >
      <RailChatList aria-label={`Chats in ${project.name}`}>
        {rows.map((row, index) => {
          if (row.kind === 'folder') {
            return (
              <RailChatItem
                key={`folder:${row.id}`}
                index={index}
                keepShown={editingFolderId === row.id}
              >
                <RailChatFolderRow
                  id={row.id}
                  name={row.name}
                  count={row.count}
                  collapsed={row.collapsed}
                  forcedOpen={narrowed}
                  readOnly={peek}
                  draggedChatId={reorderDraggedId}
                  onFileChat={(chatId) => {
                    arrangeFor(chatId)?.file(row.id)
                    // Filing into a folded folder takes the dragged row off the list, so the
                    // browser's dragend never reaches the document: end the drag here.
                    endChatDrag()
                  }}
                />
              </RailChatItem>
            )
          }
          const { card } = row
          const id = card.entry.id
          return (
            <RailChatItem key={id} index={index} keepShown={showRenameField(id)}>
              {showRenameField(id) ? (
                <RailChatRenameField id={id} title={card.entry.title} rename={rename} />
              ) : (
                <RailProjectChatRow
                  card={card}
                  open={isOpenChatCard(card, openChatId)}
                  dragging={id === draggedChatId}
                  canDrag={isOpenProject}
                  onOpenChat={openChat}
                  onDragChat={dragChat}
                  onDragChatEnd={endDragChat}
                  menuActions={menuActions}
                  onRequestDelete={requestDelete}
                  onRequestRename={rename.onStart}
                  onMenuOpenChange={changeChatMenuOpen}
                  arrange={peek ? undefined : arrangeFor(id)}
                  railProjectId={peek ? undefined : project.id}
                  reorderDraggedId={reorderDraggedId}
                  dropEdge={dropMark?.id === id && reorderDraggedId ? dropMark.edge : undefined}
                  onDropMark={(edge) =>
                    setDropMark((current) =>
                      edge
                        ? current?.id === id && current.edge === edge
                          ? current
                          : { id, edge }
                        : current?.id === id
                          ? null
                          : current
                    )
                  }
                  data-highlighted={(peek && id === highlightedChatId) || undefined}
                  className={cn(
                    peek &&
                      'hover:bg-foreground/[0.06] group-hover/rail-chat:bg-foreground/[0.06] group-data-[state=open]/rail-chat:bg-foreground/[0.06] data-[highlighted]:bg-foreground/[0.06]'
                  )}
                  onPointerEnter={collapsed ? () => setHoveredChatId(id) : undefined}
                  onPointerLeave={
                    collapsed
                      ? () => setHoveredChatId((current) => (current === id ? null : current))
                      : undefined
                  }
                />
              )}
            </RailChatItem>
          )
        })}
      </RailChatList>
      <RailShowMore nested />
      {!peek && !collapsed && (
        <RailArchivedShelf projectId={project.id} count={archived.length}>
          {archived.map((card) => (
            <li key={card.entry.id}>
              <RailProjectChatRow
                card={card}
                open={isOpenChatCard(card, openChatId)}
                dragging={false}
                canDrag={false}
                onOpenChat={openChat}
                onDragChat={dragChat}
                onDragChatEnd={endDragChat}
                menuActions={menuActions}
                onRequestDelete={requestDelete}
                onMenuOpenChange={changeChatMenuOpen}
                arrange={arrangeFor(card.entry.id)}
                railProjectId={project.id}
              />
            </li>
          ))}
        </RailArchivedShelf>
      )}
    </RailChatGroup>
  )
  if (!collapsed) {
    return (
      <>
        <RailChatCollapse hidden={hidden}>{group}</RailChatCollapse>
        {deleteConfirm}
      </>
    )
  }

  return (
    <>
      <RailHoverPanel
        open={peekOpen || chatMenuOpen || rename.editingId !== null}
        onOpenChange={setPeekOpen}
      >
        <RailHoverPanelTrigger asChild>{group}</RailHoverPanelTrigger>
        <RailHoverPanelContent
          alignOffset={PEEK_ALIGN_OFFSET}
          forceMount={peekDragging || undefined}
          className="data-[state=closed]:invisible"
          data-testid="rail-chat-peek"
        >
          <RailDensityProvider density="expanded">
            <RailHoverPanelProjectRow
              icon={<ProjectIcon project={project} size={16} />}
              name={project.name}
            >
              <RailWorktreeBranch project={project} interactive={false} />
            </RailHoverPanelProjectRow>
            <RailProjectChats
              project={project}
              isOpenProject={isOpenProject}
              peek
              highlightedChatId={hoveredChatId}
              onChatOpened={closePeek}
              onChatDragStart={startPeekDrag}
              onChatDragEnd={endPeekDrag}
              onRequestDelete={setDeleteTarget}
              onChatMenuOpenChange={setChatMenuOpen}
              rename={rename}
            />
          </RailDensityProvider>
        </RailHoverPanelContent>
      </RailHoverPanel>
      {deleteConfirm}
    </>
  )
}
