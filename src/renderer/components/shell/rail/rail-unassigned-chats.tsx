import { useCallback, useMemo, useState } from 'react'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import { openNewQuickChat } from '@/components/chat/new-chat/open-new-chat'
import { Chat, ChevronDown, ChevronRight, Plus } from '@/components/icons'
import { RailTooltip } from '@/components/shell/rail-button'
import {
  CHAT_LIVE_STATE_WORD,
  ChatRowTrail,
  type ProjectChatEntry
} from '@/components/sidebar/project-chat-row'
import {
  RAIL_SECTION_BUTTON_CLASS,
  RailSectionHeader
} from '@/components/sidebar/rail-section-header'
import { FOCUS_RING_CLASS } from '@/components/ui/panel-styles'
import type { SessionIndexEntry } from '@/lib/acp-history-persistence'
import { olderChats, quickSessions, UNTITLED_HOST_TITLE } from '@/lib/acp-history-persistence'
import { isContextMenuKey, openContextMenuFrom } from '@/lib/context-menu-key'
import { leaveQuickChatView, openNoProjectHistoryChat } from '@/lib/no-project-chat'
import { formatRailRelativeTime } from '@/lib/relative-time'
import { cn } from '@/lib/utils'
import { useAcpStore } from '@/stores/acp-store'
import { useQuickChatStore } from '@/stores/quick-chat-store'
import { useQuickChatsCollapsed, useShellLayoutStore } from '@/stores/shell-layout-store'
import { RAIL_ICON_BOX_CLASS } from '../rail-layout'
import { logRailEvent } from '../shell-log'
import { type ChatRowMenuActions, useChatRowMenuActions } from '../use-chat-row-menu-actions'
import { useChatLiveState } from '../use-project-chats'
import { RailChatMenu } from './rail-chat-menu'
import {
  isRenameKey,
  RAIL_CHAT_ROW_ATTR,
  type RailChatRename,
  RailChatRenameField,
  useRailChatRename
} from './rail-chat-rename'
import {
  RailChatCollapse,
  RailChatGroup,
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
  RailShowMore
} from './rail-chats'
import { RailDensityProvider, useRailCollapsed } from './rail-density'
import {
  RailHoverPanel,
  RailHoverPanelContent,
  RailHoverPanelProjectRow,
  RailHoverPanelTrigger
} from './rail-hover-panel'
import {
  RAIL_BLOCK_FADE_CLASS,
  RAIL_COLLAPSED_ROW_CLASS,
  RAIL_LABEL_FADE_CLASS
} from './rail-motion'

/** Newest first. A missing time sorts last. */
function newestFirst(entries: SessionIndexEntry[]): SessionIndexEntry[] {
  return entries.slice().sort((a, b) => (b.createdAt ?? 0) - (a.createdAt ?? 0))
}

function toEntry(chat: SessionIndexEntry): ProjectChatEntry {
  return {
    id: chat.id,
    title: chat.title || UNTITLED_HOST_TITLE,
    messageCount: chat.messageCount,
    status: chat.status,
    discovered: chat.discovered === true,
    agentId: chat.agentId,
    agentConfigId: chat.agentConfigId,
    agents: chat.agents,
    cwd: chat.cwd,
    lastActivityAt: chat.lastActivityAt,
    createdAt: chat.createdAt,
    canOpen: true
  }
}

interface ChatListProps {
  chats: SessionIndexEntry[]
  label: string
  openId: string | null
  peek?: boolean
  /** The rename state; absent for a list that cannot rename (Older chats). */
  rename?: RailChatRename
  onOpen: (id: string) => void
  onRequestDelete: (entry: ProjectChatEntry) => void
}

/** The chat rows, shared by the Rail and its collapsed hover peek. */
function ChatList({
  chats,
  label,
  openId,
  peek = false,
  rename,
  onOpen,
  onRequestDelete
}: ChatListProps): React.JSX.Element {
  const collapsed = useRailCollapsed()
  const { onDelete: _deleteAfterConfirm, ...menuActions } = useChatRowMenuActions('')
  const entries = useMemo(() => chats.map(toEntry), [chats])
  const openIndex = entries.findIndex((entry) => entry.id === openId)
  const showRenameField = (id: string): boolean => rename?.editingId === id && (!collapsed || peek)

  return (
    <RailChatGroup
      total={entries.length}
      pinnedIndex={openIndex === -1 ? undefined : openIndex}
      data-testid={peek ? undefined : 'rail-unassigned-chats'}
    >
      <RailChatList aria-label={label}>
        {entries.map((entry, index) => (
          <RailChatItem
            key={entry.id}
            index={index}
            keepShown={rename !== undefined && showRenameField(entry.id)}
          >
            {rename && showRenameField(entry.id) ? (
              <RailChatRenameField id={entry.id} title={entry.title} rename={rename} />
            ) : (
              <UnassignedChatRow
                entry={entry}
                open={entry.id === openId}
                collapsed={collapsed}
                menuActions={menuActions}
                onOpen={onOpen}
                onRenameStart={rename?.onStart}
                onRequestDelete={onRequestDelete}
              />
            )}
          </RailChatItem>
        ))}
      </RailChatList>
      <RailShowMore className={collapsed ? undefined : 'pl-9'} />
    </RailChatGroup>
  )
}

function UnassignedChatRow({
  entry,
  open,
  collapsed,
  menuActions,
  onOpen,
  onRenameStart,
  onRequestDelete
}: {
  entry: ProjectChatEntry
  open: boolean
  collapsed: boolean
  menuActions: Omit<ChatRowMenuActions, 'onDelete'>
  onOpen: (id: string) => void
  /** Opens the inline rename field; absent when the chat cannot be renamed. */
  onRenameStart?: (entry: ProjectChatEntry) => void
  onRequestDelete: (entry: ProjectChatEntry) => void
}): React.JSX.Element {
  const { liveState } = useChatLiveState(entry.id)
  const statusWord = CHAT_LIVE_STATE_WORD[liveState]
  const time = formatRailRelativeTime(entry.lastActivityAt)
  return (
    <RailChatMenu
      entry={entry}
      actions={menuActions}
      onRename={onRenameStart}
      onRequestDelete={onRequestDelete}
      noProject
    >
      <RailChatRowFrame>
        <RailChatTooltip
          title={entry.title}
          state={liveState}
          detail={time === 'now' || !time ? time : `${time} ago`}
        >
          <RailChatRow
            open={open}
            aria-label={statusWord ? `${entry.title}, ${statusWord}` : entry.title}
            onClick={() => onOpen(entry.id)}
            {...{ [RAIL_CHAT_ROW_ATTR]: entry.id }}
            onKeyDown={(event) => {
              if (onRenameStart && isRenameKey(event)) {
                event.preventDefault()
                onRenameStart(entry)
                return
              }
              if (!isContextMenuKey(event)) return
              event.preventDefault()
              openContextMenuFrom(event.currentTarget)
            }}
          >
            <span
              data-rail-icon-column
              aria-hidden="true"
              className={cn(RAIL_ICON_BOX_CLASS, 'relative text-muted-foreground')}
            >
              <Chat size={14} />
              {collapsed && <RailChatStatusDot state={liveState} />}
            </span>
            <RailChatTitle>{entry.title}</RailChatTitle>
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
        <RailChatRowPopout sessionId={entry.id} title={entry.title} source="rail-quick-chat-row" />
        <RailChatRowMore
          aria-label={`More actions for ${entry.title}`}
          onClick={(event) => openContextMenuFrom(event.currentTarget)}
        />
      </RailChatRowFrame>
    </RailChatMenu>
  )
}

interface SectionProps {
  label: string
  chats: SessionIndexEntry[]
  /** Older chats start closed. Quick chats stay listed unless `open` says otherwise. */
  startClosed?: boolean
  /** Controlled fold state; with `onToggle`, it replaces the local `startClosed` state. */
  open?: boolean
  /** Folds or unfolds the controlled section. */
  onToggle?: () => void
  readOnly?: boolean
  rename?: boolean
  testId: string
  /**
   * The section sits outside the project list's 8px inset. Add that inset
   * here so the row's `px-3` icon lands on the same column as a project row.
   */
  edgeInset?: boolean
  deleteTitle: string
  deleteMessage: (title: string) => string
  /** A `+` on the header that starts a new chat. The section then shows when it is empty. */
  onNew?: { label: string; run: () => void }
}

/**
 * A Rail section of chats that have no project. Rows are the project chat
 * rows (fade, keycap, "…", show 5 then "Show N more"). Collapsed Rail: the
 * same icons, with a hover peek for the titles.
 */
function UnassignedSection({
  label,
  chats,
  startClosed = false,
  open: controlledOpen,
  onToggle,
  readOnly = false,
  rename = false,
  testId,
  edgeInset = false,
  deleteTitle,
  deleteMessage,
  onNew
}: SectionProps): React.JSX.Element | null {
  const collapsed = useRailCollapsed()
  const [localOpen, setLocalOpen] = useState(!startClosed)
  const open = controlledOpen ?? localOpen
  const toggleOpen = onToggle ?? (() => setLocalOpen((value) => !value))
  const [peekOpen, setPeekOpen] = useState(false)
  const storedTitleOf = useCallback(
    (id: string) => {
      const chat = chats.find((entry) => entry.id === id)
      return chat ? (chat.title ?? '') : undefined
    },
    [chats]
  )
  const renameState = useRailChatRename(storedTitleOf)
  const [deleteId, setDeleteId] = useState<string | null>(null)
  const openId = useQuickChatStore((state) => {
    if (state.view.mode !== 'chat') return null
    const older = state.view.readOnly === true
    if (readOnly !== older) return null
    return state.view.sessionId
  })
  const deleteTarget = chats.find((chat) => chat.id === deleteId) ?? null
  const listId = `${testId}-list`

  // With a `+`, the header stays so a first quick chat can start. The
  // collapsed Rail has no header button, so an empty section stays hidden.
  if (chats.length === 0 && (!onNew || collapsed)) return null

  const onOpen = (id: string): void => {
    logRailEvent(`open ${readOnly ? 'older' : 'quick'} chat ${id}`)
    openNoProjectHistoryChat(id, readOnly ? 'older' : 'quick', 'rail.no-project-chats')
  }

  const listProps = {
    chats,
    label,
    openId,
    rename: rename ? renameState : undefined,
    onOpen,
    onRequestDelete: (entry: ProjectChatEntry) => setDeleteId(entry.id)
  }

  const chatList = chats.length > 0 ? <ChatList {...listProps} /> : null
  const rows = open ? chatList : null
  // A controlled section (Quick chats) uses the project chat fold motion; the
  // legacy local fold keeps unmounting its closed rows as it already did.
  const animated = controlledOpen !== undefined
  // A rename started from a collapsed icon has to stay in the expanded peek.
  const peek = open ? (
    <RailHoverPanel open={peekOpen || renameState.editingId !== null} onOpenChange={setPeekOpen}>
      <RailHoverPanelTrigger asChild>
        <div id={listId}>{rows}</div>
      </RailHoverPanelTrigger>
      <RailHoverPanelContent data-testid={`${testId}-peek`}>
        <RailDensityProvider density="expanded">
          <RailHoverPanelProjectRow icon={<Chat size={14} />} name={label} />
          <ChatList {...listProps} peek />
        </RailDensityProvider>
      </RailHoverPanelContent>
    </RailHoverPanel>
  ) : null

  return (
    <div className={cn('flex shrink-0 flex-col', edgeInset && 'px-2')} data-testid={testId}>
      {startClosed ? (
        <button
          type="button"
          className={cn(
            'flex h-10 items-center gap-1 text-left whitespace-nowrap',
            // 12px start, as the section headers: the chevron starts on x 20,
            // in line with the row icons.
            collapsed ? cn(RAIL_COLLAPSED_ROW_CLASS, 'pt-3') : 'w-full pt-3 pr-1.5 pl-3',
            RAIL_BLOCK_FADE_CLASS,
            FOCUS_RING_CLASS
          )}
          aria-expanded={open}
          aria-controls={listId}
          aria-label={collapsed ? label : undefined}
          onClick={toggleOpen}
        >
          {collapsed ? (
            <span aria-hidden="true" data-rail-section-divider className="h-px w-5 bg-border" />
          ) : (
            <span className={cn('flex min-w-0 items-center gap-1', RAIL_LABEL_FADE_CLASS)}>
              {open ? (
                <ChevronDown size={14} aria-hidden="true" />
              ) : (
                <ChevronRight size={14} aria-hidden="true" />
              )}
              <span className="label-panel min-w-0 truncate">{label}</span>
            </span>
          )}
        </button>
      ) : (
        <RailSectionHeader
          label={label}
          expanded={open}
          onToggle={controlledOpen !== undefined && chats.length > 0 ? toggleOpen : undefined}
          foldedCount={chats.length}
          controlsId={listId}
          toggleTestId={`${testId}-toggle`}
        >
          {onNew && (
            <RailTooltip label={onNew.label}>
              <button
                type="button"
                onClick={onNew.run}
                className={RAIL_SECTION_BUTTON_CLASS}
                aria-label={onNew.label}
                data-testid={`${testId}-new`}
              >
                <Plus size={14} />
              </button>
            </RailTooltip>
          )}
        </RailSectionHeader>
      )}
      {/* A long "Show more" list scrolls inside the section, so the Rail keeps its rows. */}
      {collapsed ? (
        peek
      ) : (
        <div id={listId} className="min-h-0 overflow-y-auto max-h-80">
          {animated ? <RailChatCollapse hidden={!open}>{chatList}</RailChatCollapse> : rows}
        </div>
      )}
      <ConfirmDialog
        isOpen={deleteTarget !== null}
        title={deleteTitle}
        message={deleteTarget ? deleteMessage(deleteTarget.title || UNTITLED_HOST_TITLE) : ''}
        confirmLabel="Delete"
        variant="danger"
        onConfirm={() => {
          if (!deleteTarget) return
          const id = deleteTarget.id
          setDeleteId(null)
          void useAcpStore.getState().deleteHistorySession(id)
          const view = useQuickChatStore.getState().view
          if (view.mode === 'chat' && view.sessionId === id) {
            leaveQuickChatView('rail.no-project-chats.delete')
          }
        }}
        onCancel={() => setDeleteId(null)}
      />
    </div>
  )
}

/** Quick chats under Projects. The header `+` starts one, so the header shows with no chats. */
export function QuickChatsGroup(): React.JSX.Element | null {
  const sessionIndex = useAcpStore((state) => state.sessionIndex)
  const quickChatsCollapsed = useQuickChatsCollapsed()
  const toggleCollapsed = useCallback(() => {
    const layout = useShellLayoutStore.getState()
    const collapsed = !layout.quickChatsCollapsed
    logRailEvent(`${collapsed ? 'collapse' : 'expand'} quick chats`)
    layout.setQuickChatsCollapsed(collapsed)
  }, [])
  const chats = useMemo(() => newestFirst(quickSessions(sessionIndex)), [sessionIndex])
  return (
    <UnassignedSection
      label="Quick chats"
      chats={chats}
      open={!quickChatsCollapsed}
      onToggle={toggleCollapsed}
      rename
      testId="quick-chats-group"
      onNew={{
        label: 'New quick chat',
        run: () => void openNewQuickChat('quick-chats-header')
      }}
      deleteTitle="Delete quick chat"
      deleteMessage={(title) =>
        `Delete “${title}”? Files the agent created in this chat’s folder are deleted too.`
      }
    />
  )
}

/** Legacy no-project chats, at the bottom of the Rail. Closed until opened. */
export function OlderChatsGroup(): React.JSX.Element | null {
  const sessionIndex = useAcpStore((state) => state.sessionIndex)
  const chats = useMemo(() => newestFirst(olderChats(sessionIndex)), [sessionIndex])
  return (
    <UnassignedSection
      label="Older chats"
      chats={chats}
      startClosed
      readOnly
      edgeInset
      testId="older-chats-group"
      deleteTitle="Delete older chat"
      deleteMessage={(title) =>
        `Delete “${title}”? This removes the chat record. Files in the original folder are kept.`
      }
    />
  )
}
