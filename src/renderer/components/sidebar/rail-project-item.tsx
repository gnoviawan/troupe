import { memo, useMemo } from 'react'
import { useAgentChatProjectSignals } from '@/hooks/use-agent-chat-attention'
import { chatOpenAsked } from '@/lib/chat-open-timing'
import { leaveQuickChatView } from '@/lib/no-project-chat'
import { openChatInOtherProject } from '@/lib/open-agent-chat'
import { useSidebarLayout } from '@/stores/sidebar-layout-store'
import { leaveSshWorkspaceIfOpen } from '@/stores/ssh-store'
import { useWorkspaceStore } from '@/stores/workspace-store'
import { useProjectDiffStat } from '../shell/ProjectDiffStat'
import { type RailChatListRow, railChatListRows } from '../shell/rail/rail-chat-arrange'
import { railShownChatIds, useRailChatListExpanded } from '../shell/rail/rail-chats'
import { useRailCollapsed } from '../shell/rail/rail-density'
import { useRailFilterHit } from '../shell/rail/rail-filter'
import {
  setProjectChatsExpanded,
  useArchivedShelfOpen,
  useProjectChatsExpanded
} from '../shell/rail/rail-folds'
import { useHeldRows } from '../shell/rail/rail-held-rows'
import { useRailView } from '../shell/rail/rail-view'
import {
  RailWorktreeBranch,
  RailWorktreeSwitcher,
  usePickedWorktree
} from '../shell/rail/worktree-switcher'
import { railChatsListId } from '../shell/rail-layout'
import { logRailEvent } from '../shell/shell-log'
import { useProjectChats, useProjectHasChats } from '../shell/use-project-chats'
import { ProjectIconItem, type ProjectIconItemProps } from './project-icon-item'
import { ProjectItem, type ProjectItemProps } from './project-item'

/**
 * Project row of the shell Rail. The expanded row shows no diff stat (the
 * Changes panel has it); the collapsed Rail's icon-only row keeps it on its
 * hover card, so the row watches its working copy only while collapsed. A
 * picked worktree shows inline after the name (a mark on the icon when
 * collapsed); the row anchors the worktree switcher.
 */
export const RailProjectItem = memo(function RailProjectItem(
  props: Omit<ProjectItemProps, 'diffStat' | 'worktree'>
): React.JSX.Element {
  const collapsed = useRailCollapsed()
  const diffStat = useProjectDiffStat(props.project, collapsed)
  const picked = usePickedWorktree(props.project)
  return (
    <RailWorktreeSwitcher project={props.project} side={collapsed ? 'right' : 'bottom'}>
      {collapsed ? (
        <CollapsedRailProjectItem
          project={props.project}
          isActive={props.isActive}
          crashed={props.status.crashed}
          worktree={Boolean(picked)}
          onClick={props.onClick}
          onContextMenu={props.onContextMenu}
          renderContextMenu={props.renderContextMenu}
          diffStat={diffStat}
        />
      ) : (
        <ChatsToggleRailProjectItem
          {...props}
          worktree={picked ? <RailWorktreeBranch project={props.project} /> : undefined}
        />
      )}
    </RailWorktreeSwitcher>
  )
})

/** The collapsed Rail's project icon, whose Left and Right fold its chats as the expanded row's do. */
function CollapsedRailProjectItem(props: ProjectIconItemProps): React.JSX.Element {
  const hasChats = useProjectHasChats(props.project)
  const hidden = !useProjectChatsExpanded(props.project.id)
  if (!hasChats) return <ProjectIconItem {...props} />
  return (
    <ProjectIconItem
      {...props}
      chatsExpanded={!hidden}
      onToggleChats={() => setProjectChatsExpanded(props.project.id, hidden)}
    />
  )
}

/**
 * Needs-you chats the open list does not draw. A row reads live state for
 * its own session only (`useChatLiveState`), so a folded chain member stays
 * in this count. `rows` is the list as the Rail draws it
 * ({@link railChatListRows}): the covered chats are those
 * {@link railShownChatIds} finds there, so a chat past the row limit (folder
 * rows count toward it) or in a folded folder stays in the count. A picked
 * worktree lists only that copy, so a request in another copy stays on the
 * project row. `shelfChatIds` are the chats an open Archived shelf shows.
 */
export function attentionOutsideRows(
  projectId: string,
  needsYouChats: ReadonlyMap<string, string>,
  rows: readonly RailChatListRow[],
  openChatId: string | null = null,
  listExpanded = false,
  shelfChatIds: readonly string[] = []
): { count: number; sessionId: string | undefined } {
  const covered = railShownChatIds(rows, openChatId, listExpanded)
  for (const id of shelfChatIds) covered.add(id)
  let count = 0
  let sessionId: string | undefined
  for (const [id, owner] of needsYouChats) {
    if (owner !== projectId || covered.has(id)) continue
    count += 1
    sessionId ??= id
  }
  return { count, sessionId }
}

/**
 * Opens a needs-you chat the list does not show. The active project gets a
 * tab. Another project opens with the chat on screen in one press
 * (`openChatInOtherProject` in `open-agent-chat.ts`).
 */
function openOutsideNeedsYou(
  projectId: string,
  sessionId: string,
  isActive: boolean,
  openProject: () => void
): void {
  logRailEvent(`open needs-you ${sessionId} outside visible chats`)
  if (isActive) {
    chatOpenAsked(sessionId)
    leaveSshWorkspaceIfOpen()
    leaveQuickChatView('project-rail.needs-you')
    useWorkspaceStore.getState().addAgentChatTab(sessionId)
    return
  }
  openChatInOtherProject(projectId, sessionId, 'project-rail.needs-you')
  openProject()
}

/**
 * A project's row with the chevron that collapses or expands its chat list
 * (only when it has chats, archived ones included, or a folder). The fold
 * lives in the shared sidebar layout: in focus mode only the open project's
 * list shows, unless the user folded or unfolded a project by hand
 * (`rail-folds.ts`). A click on the open
 * project's row also toggles it; a click on another project's row only opens
 * that project. While the chats show, each visible row carries its own
 * needs-you dot. The row count then keeps only requests those rows do not
 * show. A hidden list keeps the full project count.
 */
function ChatsToggleRailProjectItem(props: ProjectItemProps): React.JSX.Element {
  const { project, onClick, isActive, status, onOpenNeedsYou } = props
  const hasChats = useProjectHasChats(project)
  // The filter holds a project kept for some of its chats open: the chevron
  // shows it open and folds nothing (a saved fold would show only once the
  // filter clears).
  const filterHit = useRailFilterHit(project.id)
  const forcedOpen = filterHit !== undefined && !filterHit.all
  const hidden = !useProjectChatsExpanded(project.id) && !forcedOpen
  const { cards, archived, openChatId } = useProjectChats(project)
  const layout = useSidebarLayout()
  const { chatSort } = useRailView()
  // The rows `RailProjectChats` draws: the filter keeps only its matches, and
  // lists them all, with no Archived shelf.
  const sortedRows = useMemo(
    () =>
      forcedOpen
        ? railChatListRows(
            cards.filter((card) => filterHit.chatIds.includes(card.entry.id)),
            layout,
            project.id,
            false,
            filterHit.folderIds,
            null,
            chatSort
          )
        : railChatListRows(cards, layout, project.id, false, null, null, chatSort),
    [cards, layout, project.id, forcedOpen, filterHit, chatSort]
  )
  const rows = useHeldRows(sortedRows, [layout, chatSort])
  const showMoreOpen = useRailChatListExpanded(project.id)
  const [shelfOpen] = useArchivedShelfOpen(project.id)
  const shelfChatIds = shelfOpen && !forcedOpen ? archived.map((card) => card.entry.id) : []
  const needsYouChats = useAgentChatProjectSignals().needsYouChats
  // Archived chats (the shelf) count among `hasChats`; a folder shows a row with no chats.
  if (!hasChats && rows.length === 0) return <ProjectItem {...props} />
  const toggle = (): void => {
    if (!forcedOpen) setProjectChatsExpanded(project.id, hidden)
  }
  const outside = hidden
    ? null
    : attentionOutsideRows(
        project.id,
        needsYouChats,
        rows,
        openChatId,
        showMoreOpen || forcedOpen,
        shelfChatIds
      )
  const outsideSessionId = outside?.sessionId
  return (
    <ProjectItem
      {...props}
      status={outside === null ? status : { ...status, attentionCount: outside.count }}
      chatsExpanded={!hidden}
      chatCount={cards.length}
      chatsListId={railChatsListId(project.id)}
      onToggleChats={toggle}
      chatsToggleDisabled={forcedOpen}
      onOpenNeedsYou={
        outsideSessionId
          ? () => openOutsideNeedsYou(project.id, outsideSessionId, isActive, onClick)
          : onOpenNeedsYou
      }
      onClick={
        isActive
          ? () => {
              toggle()
              onClick()
            }
          : onClick
      }
    />
  )
}
