import type { GitDiffStat } from '@shared/types/ipc.types'
import { type KeyboardEvent, memo, useEffect, useRef } from 'react'
import { ChevronRight, MoreHorizontal, Plus, Settings } from '@/components/icons'
import { ProjectIcon } from '@/components/ProjectIcon'
import {
  moveRailFocus,
  RAIL_ROW_ATTR,
  RAIL_ROW_PROJECT_ATTR,
  railRowKey
} from '@/components/shell/rail/rail-keys'
import { RAIL_LABEL_FADE_CLASS } from '@/components/shell/rail/rail-motion'
import { RailTooltip } from '@/components/shell/rail-button'
import { RAIL_ICON_BOX_CLASS, RAIL_ROW_INSET_CLASS } from '@/components/shell/rail-layout'
import { ContextMenu, ContextMenuTrigger } from '@/components/ui/context-menu'
import { FIELD_FOCUS_CLASS, FOCUS_RING_CLASS } from '@/components/ui/panel-styles'
import { useOverflowFade } from '@/hooks/use-overflow-fade'
import { isContextMenuKey, openContextMenuFrom } from '@/lib/context-menu-key'
import { cn } from '@/lib/utils'
import type { Project } from '@/types/project'
import { ProjectDiffStat } from '../shell/ProjectDiffStat'
import { type ProjectRowStatus, ProjectStatusMarks } from './indicators'

/**
 * A 20px icon action at the end of the row (More, Settings, "+", the chevron).
 * Its `after:` hit area reaches 2px to each side (meeting the next action
 * across their 4px gap without overlapping it) and 4px above and below: 24 x 28
 * inside the 30px row, with no change to the layout.
 */
const ROW_ACTION_CLASS =
  "relative inline-flex size-5 shrink-0 items-center justify-center rounded text-muted-foreground transition-colors duration-150 ease-out after:absolute after:-inset-x-0.5 after:-inset-y-1 after:content-[''] hover:bg-foreground/[0.03] hover:text-foreground"

export interface ProjectItemProps {
  project: Project
  isActive: boolean
  isEditing: boolean
  editName: string
  status: ProjectRowStatus
  onOpenNeedsYou: () => void
  onClick: () => void
  /** Starts a new chat in this project (the row's "+"). */
  onNewChat: () => void
  onContextMenu: (e: React.MouseEvent) => void
  onEditNameChange: (name: string) => void
  onSaveRename: () => void
  onCancelRename: () => void
  onSettingsClick: () => void
  renderContextMenu?: (project: Project) => React.ReactNode
  /** Uncommitted line stat for the row (see `RailProjectItem`); nothing when null. */
  diffStat?: GitDiffStat | null
  /**
   * The project's chat list under the row is shown. With `onToggleChats`, a
   * chevron at the row's end (always visible) folds or unfolds it.
   */
  chatsExpanded?: boolean
  onToggleChats?: () => void
  /** The chevron shows the list's state but cannot fold it (the Rail filter holds it open). */
  chatsToggleDisabled?: boolean
  /** Chats the folded list holds, shown before the chevron while it is folded. */
  chatCount?: number
  /** Id of the chat list, for the chevron's `aria-controls`. */
  chatsListId?: string
  /**
   * The picked worktree, drawn inline after the name (`RailWorktreeBranch`).
   * Pass it only when a worktree is picked.
   */
  worktree?: React.ReactNode
}

export const ProjectItem = memo(function ProjectItem({
  project,
  isActive,
  isEditing,
  editName,
  status,
  onOpenNeedsYou,
  onClick,
  onNewChat,
  onContextMenu,
  onEditNameChange,
  onSaveRename,
  onCancelRename,
  onSettingsClick,
  renderContextMenu,
  diffStat: watchedDiffStat = null,
  chatsExpanded = true,
  onToggleChats,
  chatsToggleDisabled = false,
  chatsListId,
  chatCount,
  worktree
}: ProjectItemProps): React.JSX.Element {
  const inputRef = useRef<HTMLInputElement>(null)
  const nameRef = useRef<HTMLSpanElement>(null)
  // `isEditing` rebinds the observer: cancel keeps the name, but React mounts a new span.
  useOverflowFade(nameRef, project.name, isEditing)
  // The active project keeps its "+" at rest; the others show it on hover.
  const showNewChatAtRest = isActive || isEditing
  // At rest the stat holds the right slot; hover or focus swaps it for the
  // settings gear. It yields to the rename input.
  const diffStat = isEditing ? null : watchedDiffStat

  // Focus input when editing starts
  useEffect(() => {
    if (isEditing && inputRef.current) {
      inputRef.current.focus()
      inputRef.current.select()
    }
  }, [isEditing])

  const handleKeyDown = (e: KeyboardEvent<HTMLInputElement>): void => {
    if (e.key === 'Enter') {
      e.preventDefault()
      onSaveRename()
    } else if (e.key === 'Escape') {
      e.preventDefault()
      onCancelRename()
    }
  }

  return (
    <div data-testid={`project-item-${project.id}`}>
      <ContextMenu>
        <ContextMenuTrigger asChild>
          <div
            onContextMenu={onContextMenu}
            data-project-row
            className={cn(
              'group relative flex h-7.5 w-full cursor-pointer select-none items-center text-left text-xs',
              // Paper 10X5: the open project is a plain row (only the open
              // chat under it is raised), radius 8 like every Rail row.
              'rounded-lg',
              RAIL_ROW_INSET_CLASS,
              'transition-colors duration-150 ease-out',
              'hover:bg-row-hover focus-within:bg-row-hover'
            )}
          >
            {/* The row's own control fills it (under its content, which lets
                pointer events through), so the row actions are its siblings,
                not nested controls. */}
            <button
              type="button"
              onClick={isEditing ? undefined : onClick}
              {...{ [RAIL_ROW_ATTR]: 'project', [RAIL_ROW_PROJECT_ATTR]: project.id }}
              onKeyDown={(e) => {
                // Up and Down move between the Rail's rows; Left and Right fold the chats.
                const key = railRowKey(e)
                if (key === 'up' || key === 'down') {
                  if (moveRailFocus(e.currentTarget, key === 'up' ? -1 : 1)) e.preventDefault()
                  return
                }
                if ((key === 'fold' && chatsExpanded) || (key === 'unfold' && !chatsExpanded)) {
                  if (!onToggleChats) return
                  e.preventDefault()
                  onToggleChats()
                  return
                }
                if (!isContextMenuKey(e)) return
                e.preventDefault()
                openContextMenuFrom(e.currentTarget)
              }}
              tabIndex={isEditing ? -1 : undefined}
              className={cn(
                'absolute inset-0 rounded-lg focus-visible:ring-inset',
                FOCUS_RING_CLASS
              )}
              aria-current={isActive ? 'page' : undefined}
              aria-label={`Project: ${project.name}${isActive ? ' (active)' : ''}${status.crashed ? ', terminal crashed' : ''}`}
            />
            <span
              data-rail-icon-column
              className={cn(RAIL_ICON_BOX_CLASS, 'pointer-events-none relative')}
            >
              <ProjectIcon project={project} size={16} />
            </span>

            {isEditing ? (
              <input
                ref={inputRef}
                type="text"
                value={editName}
                onChange={(e) => onEditNameChange(e.target.value)}
                onKeyDown={handleKeyDown}
                onBlur={onSaveRename}
                className={`relative h-6 min-w-0 flex-1 rounded border border-border bg-card px-1.5 text-xs text-foreground ${FIELD_FOCUS_CLASS}`}
                onClick={(e) => e.stopPropagation()}
              />
            ) : (
              // Name and diff stat share one box whose width never changes on
              // hover: the actions sit on top of its end, over a fade, so
              // nothing reflows and the name is not cut again.
              <span
                className={cn(
                  'pointer-events-none relative flex min-w-0 flex-1 items-center gap-2',
                  RAIL_LABEL_FADE_CLASS
                )}
              >
                {/* Fills the row and fades its last 24px instead of an ellipsis.
                    Without a diff stat, the actions cover its end on hover and
                    focus, so it fades out before them. With a worktree branch
                    after it, the name hugs its text (fading only if it
                    overflows) and the branch takes the room that is left. */}
                <span
                  ref={nameRef}
                  className={cn(
                    'min-w-0 font-medium text-secondary-foreground transition-colors duration-150 ease-out group-hover:text-foreground',
                    worktree
                      ? 'fade-end-overflow shrink'
                      : cn(
                          'fade-end flex-1',
                          !diffStat &&
                            'group-hover:fade-before-row-actions group-focus-within:fade-before-row-actions'
                        )
                  )}
                  title={project.name}
                >
                  {project.name}
                </span>
                {worktree && (
                  <span className="flex min-w-0 flex-1 group-hover:fade-before-row-actions group-focus-within:fade-before-row-actions">
                    {worktree}
                  </span>
                )}
                {/* At least as wide as the actions (44px), so they take its
                    place on hover and never cover the name. */}
                {diffStat && (
                  <span className="flex min-w-11 shrink-0 justify-end group-hover:invisible group-focus-within:invisible">
                    <ProjectDiffStat stat={diffStat} />
                  </span>
                )}
                {/* The row surface shows behind them (the name fades out
                    first), so a translucent Rail gets no solid patch. They
                    show with the wash: hover and focus-within. */}
                <span
                  className="pointer-events-none absolute inset-y-0 right-0 hidden items-center gap-1 group-hover:flex group-focus-within:flex [&>*]:pointer-events-auto"
                  data-testid="project-row-actions"
                >
                  <RailTooltip label="More actions">
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation()
                        openContextMenuFrom(e.currentTarget)
                      }}
                      className={`${ROW_ACTION_CLASS} ${FOCUS_RING_CLASS}`}
                      aria-label={`More actions for ${project.name}`}
                      aria-haspopup="menu"
                    >
                      <MoreHorizontal size={12} />
                    </button>
                  </RailTooltip>
                  <RailTooltip label="Project settings">
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation()
                        onSettingsClick()
                      }}
                      className={`${ROW_ACTION_CLASS} ${FOCUS_RING_CLASS}`}
                      aria-label={`Settings for ${project.name}`}
                    >
                      <Settings size={12} />
                    </button>
                  </RailTooltip>
                </span>
              </span>
            )}
            {/* Status marks stay outside the name box: always visible, and the
                needs-you pill stays clickable. The activity spinner yields to
                the rename input. */}
            <span
              className={cn(
                'pointer-events-none relative flex shrink-0 items-center gap-2 empty:hidden [&_button]:pointer-events-auto',
                RAIL_LABEL_FADE_CLASS
              )}
            >
              <ProjectStatusMarks
                status={
                  isEditing && status.live === 'activity' ? { ...status, live: null } : status
                }
                onOpenNeedsYou={onOpenNeedsYou}
              />
            </span>
            {/* Always shown on the active project; on the others it shows with
                the hover actions (hover and keyboard focus), so the Rail does
                not repeat "+" on every row. Its room stays at rest, so nothing
                moves when it shows. `relative` keeps it above the row's
                absolute button, or that button takes the click. */}
            {!isEditing && (
              <span
                className={cn(
                  'relative flex shrink-0',
                  !showNewChatAtRest &&
                    'opacity-0 group-hover:opacity-100 group-focus-within:opacity-100',
                  RAIL_LABEL_FADE_CLASS
                )}
              >
                <RailTooltip label={`New chat in ${project.name}`}>
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation()
                      onNewChat()
                    }}
                    className={cn(ROW_ACTION_CLASS, FOCUS_RING_CLASS)}
                    aria-label={`New chat in ${project.name}`}
                    data-testid="project-row-new-chat"
                  >
                    <Plus size={12} aria-hidden="true" />
                  </button>
                </RailTooltip>
              </span>
            )}
            {/* The fold chevron sits at the row's end, always visible: right when
                folded (with the count of chats it hides), down when open. */}
            {onToggleChats && !isEditing && (
              <span
                className={cn('relative flex shrink-0 items-center gap-1', RAIL_LABEL_FADE_CLASS)}
              >
                {!chatsExpanded && chatCount !== undefined && chatCount > 0 && (
                  <span
                    className="text-2xs tabular-nums text-muted-foreground"
                    data-testid="project-chats-count"
                  >
                    {chatCount}
                  </span>
                )}
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation()
                    onToggleChats()
                  }}
                  disabled={chatsToggleDisabled}
                  aria-expanded={chatsExpanded}
                  aria-controls={chatsExpanded ? chatsListId : undefined}
                  aria-label={`${chatsExpanded ? 'Hide' : 'Show'} chats in ${project.name}`}
                  data-testid="project-chats-toggle"
                  className={cn(
                    ROW_ACTION_CLASS,
                    'text-muted-foreground hover:text-foreground',
                    FOCUS_RING_CLASS
                  )}
                >
                  <ChevronRight
                    size={12}
                    aria-hidden="true"
                    className={cn(
                      'transition-transform duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] motion-reduce:transition-none',
                      chatsExpanded && 'rotate-90'
                    )}
                  />
                </button>
              </span>
            )}
          </div>
        </ContextMenuTrigger>
        {renderContextMenu?.(project)}
      </ContextMenu>
    </div>
  )
})
