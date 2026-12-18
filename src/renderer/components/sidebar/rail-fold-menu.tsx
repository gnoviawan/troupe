import { ChevronsDownUp, Eye, MoreHorizontal } from '@/components/icons'
import { RailTooltip } from '@/components/shell/rail-button'
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger
} from '@/components/ui/dropdown-menu'
import { useProjectStore } from '@/stores/project-store'
import { useSidebarLayout } from '@/stores/sidebar-layout-store'
import { foldAllProjects, setFocusMode } from '../shell/rail/rail-folds'

/**
 * The Projects header's `⋯`: Collapse all, Expand all and Focus mode (only
 * the open project shows its chats). They act on the shared sidebar layout,
 * so the menu shows only once that record is read.
 */
export function RailFoldMenu({
  buttonClassName
}: {
  buttonClassName: string
}): React.JSX.Element | null {
  const layout = useSidebarLayout()
  if (!layout) return null
  const projectIds = (): string[] => useProjectStore.getState().projects.map((p) => p.id)
  return (
    <DropdownMenu>
      <RailTooltip label="Fold project chats">
        <DropdownMenuTrigger asChild>
          <button
            type="button"
            className={buttonClassName}
            aria-label="Fold project chats"
            data-testid="header-fold-menu"
          >
            <MoreHorizontal size={14} />
          </button>
        </DropdownMenuTrigger>
      </RailTooltip>
      <DropdownMenuContent align="end">
        <DropdownMenuItem
          onSelect={() => foldAllProjects(projectIds(), true)}
          data-testid="header-collapse-all"
        >
          <ChevronsDownUp size={14} aria-hidden="true" className="text-muted-foreground" />
          Collapse all
        </DropdownMenuItem>
        <DropdownMenuItem
          onSelect={() => foldAllProjects(projectIds(), false)}
          data-testid="header-expand-all"
        >
          <Eye size={14} aria-hidden="true" className="text-muted-foreground" />
          Expand all
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuCheckboxItem
          checked={layout.focusMode}
          onCheckedChange={(on) => setFocusMode(on === true)}
          data-testid="header-focus-mode"
        >
          Focus mode
        </DropdownMenuCheckboxItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
