import type {
  SidebarChatSort,
  SidebarProjectSort,
  SidebarShow
} from '@shared/types/sidebar-layout.types'
import {
  CheckCircle2,
  ChevronsDownUp,
  Eye,
  Layers,
  ListChecks,
  MessageSquare,
  RotateCcw,
  SlidersHorizontal
} from '@/components/icons'
import {
  markAllChatsRead,
  railViewLabel,
  resetRailView,
  setRailView,
  useAnyUnreadChat,
  useRailView
} from '@/components/shell/rail/rail-view'
import { RailTooltip } from '@/components/shell/rail-button'
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuPickItem,
  DropdownMenuRadioGroup,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger
} from '@/components/ui/dropdown-menu'
import { isDefaultRailView } from '@/lib/sidebar-layout'
import { cn } from '@/lib/utils'
import { useProjectStore } from '@/stores/project-store'
import { useSidebarLayout } from '@/stores/sidebar-layout-store'
import { foldAllProjects, setFocusMode } from '../shell/rail/rail-folds'

export const PROJECT_SORTS: { value: SidebarProjectSort; label: string }[] = [
  { value: 'manual', label: 'Manual' },
  { value: 'activity', label: 'Recent activity' },
  { value: 'name', label: 'Name' }
]

export const CHAT_SORTS: { value: SidebarChatSort; label: string }[] = [
  { value: 'activity', label: 'Recent activity' },
  { value: 'created', label: 'Created' },
  { value: 'name', label: 'Name' }
]

export const SHOWS: { value: SidebarShow; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: 'needs-you', label: 'Needs you' },
  { value: 'running', label: 'Running' },
  { value: 'unread', label: 'Unread' }
]

const ICON = 'text-muted-foreground'
const HINT = 'px-2 pt-1 pb-1.5 text-xs text-muted-foreground'

const labelOf = <T extends string>(list: { value: T; label: string }[], value: T): string =>
  list.find((option) => option.value === value)?.label ?? value

/**
 * The Projects header's View options (sliders): Sort projects, Sort chats and
 * Show only (shared on every device through the sidebar layout), then the
 * folds (Collapse all, Expand all, Focus mode), Mark all as read and Reset to
 * defaults. Off its defaults, the button wears an accent dot and says so in
 * its name. It acts on the shared layout, so it shows only once that record
 * is read.
 */
export function RailViewMenu({
  buttonClassName
}: {
  buttonClassName: string
}): React.JSX.Element | null {
  const layout = useSidebarLayout()
  const view = useRailView()
  const anyUnread = useAnyUnreadChat()
  if (!layout) return null
  const changed = !isDefaultRailView(view)
  const label = railViewLabel(view)
  const projectIds = (): string[] => useProjectStore.getState().projects.map((p) => p.id)
  return (
    <DropdownMenu>
      <RailTooltip label={label}>
        <DropdownMenuTrigger asChild>
          <button
            type="button"
            className={cn(buttonClassName, 'relative')}
            aria-label={label}
            data-testid="header-view-menu"
            data-changed={changed || undefined}
          >
            <SlidersHorizontal size={14} />
            <span
              aria-hidden="true"
              data-testid="header-view-dot"
              className={cn(
                'pointer-events-none absolute top-0.5 right-0.5 size-1.5 rounded-full bg-primary transition-opacity duration-150 ease-out motion-reduce:transition-none',
                changed ? 'opacity-100' : 'opacity-0'
              )}
            />
          </button>
        </DropdownMenuTrigger>
      </RailTooltip>
      {/* At least `w-52`, and as wide as its widest row: "Sort projects · Recent activity"
          never wraps (Rune's menu is sized the same way). */}
      <DropdownMenuContent align="end" className="min-w-52" data-testid="rail-view-menu">
        <DropdownMenuSub>
          <DropdownMenuSubTrigger
            trailing={labelOf(PROJECT_SORTS, view.projectSort)}
            data-testid="rail-view-project-sort"
          >
            <Layers size={14} aria-hidden="true" className={ICON} />
            Sort projects
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent className="w-52">
            <DropdownMenuRadioGroup
              value={view.projectSort}
              onValueChange={(value) => setRailView({ projectSort: value as SidebarProjectSort })}
            >
              {PROJECT_SORTS.map((option) => (
                <DropdownMenuPickItem
                  key={option.value}
                  value={option.value}
                  data-testid={`rail-view-project-sort-${option.value}`}
                >
                  {option.label}
                </DropdownMenuPickItem>
              ))}
            </DropdownMenuRadioGroup>
            {view.projectSort !== 'manual' && (
              <p className={HINT} data-testid="rail-view-project-sort-hint">
                Switch to Manual to reorder
              </p>
            )}
          </DropdownMenuSubContent>
        </DropdownMenuSub>
        <DropdownMenuSub>
          <DropdownMenuSubTrigger
            trailing={labelOf(CHAT_SORTS, view.chatSort)}
            data-testid="rail-view-chat-sort"
          >
            <MessageSquare size={14} aria-hidden="true" className={ICON} />
            Sort chats
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent className="w-52">
            <DropdownMenuRadioGroup
              value={view.chatSort}
              onValueChange={(value) => setRailView({ chatSort: value as SidebarChatSort })}
            >
              {CHAT_SORTS.map((option) => (
                <DropdownMenuPickItem
                  key={option.value}
                  value={option.value}
                  data-testid={`rail-view-chat-sort-${option.value}`}
                >
                  {option.label}
                </DropdownMenuPickItem>
              ))}
            </DropdownMenuRadioGroup>
            <p className={HINT}>Pinned chats stay on top</p>
          </DropdownMenuSubContent>
        </DropdownMenuSub>
        <DropdownMenuSub>
          <DropdownMenuSubTrigger trailing={labelOf(SHOWS, view.show)} data-testid="rail-view-show">
            <ListChecks size={14} aria-hidden="true" className={ICON} />
            Show only
          </DropdownMenuSubTrigger>
          <DropdownMenuSubContent className="w-44">
            <DropdownMenuRadioGroup
              value={view.show}
              onValueChange={(value) => setRailView({ show: value as SidebarShow })}
            >
              {SHOWS.map((option) => (
                <DropdownMenuPickItem
                  key={option.value}
                  value={option.value}
                  data-testid={`rail-view-show-${option.value}`}
                >
                  {option.label}
                </DropdownMenuPickItem>
              ))}
            </DropdownMenuRadioGroup>
          </DropdownMenuSubContent>
        </DropdownMenuSub>
        <DropdownMenuSeparator />
        <DropdownMenuItem
          onSelect={() => foldAllProjects(projectIds(), true)}
          data-testid="header-collapse-all"
        >
          <ChevronsDownUp size={14} aria-hidden="true" className={ICON} />
          Collapse all
        </DropdownMenuItem>
        <DropdownMenuItem
          onSelect={() => foldAllProjects(projectIds(), false)}
          data-testid="header-expand-all"
        >
          <Eye size={14} aria-hidden="true" className={ICON} />
          Expand all
        </DropdownMenuItem>
        <DropdownMenuCheckboxItem
          checked={layout.focusMode}
          onCheckedChange={(on) => setFocusMode(on === true)}
          data-testid="header-focus-mode"
        >
          Focus mode
        </DropdownMenuCheckboxItem>
        <DropdownMenuItem
          disabled={!anyUnread}
          onSelect={() => markAllChatsRead()}
          data-testid="header-mark-all-read"
        >
          <CheckCircle2 size={14} aria-hidden="true" className={ICON} />
          Mark all as read
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem
          disabled={!changed}
          onSelect={resetRailView}
          data-testid="rail-view-reset"
        >
          <RotateCcw size={14} aria-hidden="true" className={ICON} />
          Reset to defaults
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
