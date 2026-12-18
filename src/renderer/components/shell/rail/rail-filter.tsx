import type { SidebarLayoutRecord } from '@shared/types/sidebar-layout.types'
import { createContext, useContext, useMemo } from 'react'
import { create } from 'zustand'
import { Search, X } from '@/components/icons'
import { RailTooltip } from '@/components/shell/rail-button'
import { FIELD_FOCUS_CLASS } from '@/components/ui/panel-styles'
import {
  inHeldFolder,
  matchRailFilter,
  normalizeRailFilter,
  ownEntry,
  type RailFilterHit,
  sortByKey
} from '@/lib/sidebar-layout'
import { cn } from '@/lib/utils'
import { useAcpStore } from '@/stores/acp-store'
import { useShellLayoutStore } from '@/stores/shell-layout-store'
import { useSidebarLayout } from '@/stores/sidebar-layout-store'
import type { Project, ProjectGroup } from '@/types/project'
import { buildChatCards } from '../chat-cards'
import { logRailEvent } from '../shell-log'
import { orderChatCards } from './rail-chat-arrange'

/**
 * The Rail's inline filter (issue #2957): a field under the Projects header
 * that narrows the project list to the projects, groups, folders and chats
 * whose name matches. While it filters, the matching projects and folders
 * show their matching chats unfolded and in full; the saved folds are left
 * as they are. Escape clears and closes it.
 */

interface RailFilterState {
  open: boolean
  query: string
  setQuery: (query: string) => void
  toggle: () => void
  close: () => void
}

export const useRailFilterStore = create<RailFilterState>((set, get) => ({
  open: false,
  query: '',
  setQuery: (query) => set({ query }),
  toggle: () => {
    const open = !get().open
    logRailEvent(`filter ${open ? 'open' : 'closed'}`)
    set({ open, query: '' })
  },
  close: () => {
    logRailEvent('filter closed')
    set({ open: false, query: '' })
  }
}))

/**
 * What the filter keeps, by project id: `null` while it is off (closed, or an
 * empty query). Each project is read as the Rail lists it: its worktree pick,
 * its group's name and its chats' folders.
 */
export function railFilterHits(
  query: string,
  projects: readonly Project[],
  groups: readonly ProjectGroup[],
  sessionIndex: Parameters<typeof buildChatCards>[0]['sessionIndex'],
  picks: Record<string, string | null | undefined>,
  layout: SidebarLayoutRecord | null
): Map<string, RailFilterHit> | null {
  const needle = normalizeRailFilter(query)
  if (!needle) return null
  const hits = new Map<string, RailFilterHit>()
  const agentNames = new Map<string, string>()
  for (const project of projects) {
    if (project.isArchived) continue
    const cards = orderChatCards(
      buildChatCards({ sessionIndex, project, pick: picks[project.id], agentNames }),
      layout,
      project.id
    )
    const chats = cards.flatMap((card) => {
      const entry = layout ? ownEntry(layout.chats, card.entry.id) : undefined
      if (entry?.archivedAt !== undefined) return []
      const folder =
        layout && entry?.folderId !== undefined && inHeldFolder(layout, entry)
          ? ownEntry(layout.folders, entry.folderId)
          : undefined
      return [
        {
          id: card.entry.id,
          title: card.entry.title,
          folderName: folder?.projectId === project.id ? folder.name : null
        }
      ]
    })
    const groupName = groups.find((g) => g.projectIds.includes(project.id))?.name ?? null
    const folders = layout
      ? sortByKey(layout.folders, (folder) => folder.projectId === project.id).map(
          ([id, folder]) => ({ id, name: folder.name })
        )
      : []
    const hit = matchRailFilter(needle, { name: project.name, groupName, chats, folders })
    if (hit) hits.set(project.id, hit)
  }
  return hits
}

/** {@link railFilterHits} for the open filter, from the stores. */
export function useRailFilterHits(
  projects: readonly Project[],
  groups: readonly ProjectGroup[],
  enabled: boolean
): Map<string, RailFilterHit> | null {
  const { open, query } = useRailFilterStore()
  const sessionIndex = useAcpStore((s) => s.sessionIndex)
  const picks = useShellLayoutStore((s) => s.worktreePickByProject)
  const layout = useSidebarLayout()
  return useMemo(
    () =>
      enabled && open ? railFilterHits(query, projects, groups, sessionIndex, picks, layout) : null,
    [enabled, open, query, projects, groups, sessionIndex, picks, layout]
  )
}

const RailFilterHitsContext = createContext<Map<string, RailFilterHit> | null>(null)

export const RailFilterHitsProvider = RailFilterHitsContext.Provider

/**
 * The filter's hit on a project: `undefined` while the filter is off (or the
 * project is not listed, so not drawn).
 */
export function useRailFilterHit(projectId: string): RailFilterHit | undefined {
  return useContext(RailFilterHitsContext)?.get(projectId)
}

/**
 * Close the filter from its field (Escape, or its close button) and put focus
 * back on the toggle: the field unmounts, and focus would fall to the page.
 */
function closeToToggle(): void {
  useRailFilterStore.getState().close()
  document.querySelector<HTMLElement>('[data-testid="rail-filter-toggle"]')?.focus()
}

/** The Projects header's filter toggle. */
export function RailFilterButton({ className }: { className: string }): React.JSX.Element {
  const { open, toggle } = useRailFilterStore()
  return (
    <RailTooltip label="Filter projects and chats">
      <button
        type="button"
        onClick={toggle}
        aria-pressed={open}
        aria-label="Filter projects and chats"
        className={cn(className, open && 'text-foreground')}
        data-testid="rail-filter-toggle"
      >
        <Search size={14} />
      </button>
    </RailTooltip>
  )
}

/**
 * The filter field, under the Projects header while the filter is open, and
 * "No matches" when the query keeps nothing. Escape clears and closes it.
 */
export function RailFilterField({ matches }: { matches: number | null }): React.JSX.Element {
  const { query, setQuery } = useRailFilterStore()
  return (
    <div className="flex flex-col gap-1 px-1 pt-1 pb-1.5" data-testid="rail-filter">
      <div className="relative flex items-center">
        <Search
          size={12}
          aria-hidden="true"
          className="pointer-events-none absolute left-2.5 text-muted-foreground"
        />
        <input
          type="search"
          aria-label="Filter projects and chats"
          placeholder="Filter projects and chats"
          data-testid="rail-filter-field"
          className={cn(
            'h-7.5 w-full min-w-0 rounded-md border border-border bg-background pr-7 pl-7 text-xs text-foreground placeholder:text-muted-foreground pointer-coarse:text-base [&::-webkit-search-cancel-button]:hidden',
            FIELD_FOCUS_CLASS
          )}
          value={query}
          ref={(node) => {
            if (node && !node.dataset.focused) {
              node.dataset.focused = 'true'
              node.focus()
            }
          }}
          onChange={(event) => setQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key !== 'Escape') return
            event.preventDefault()
            event.stopPropagation()
            closeToToggle()
          }}
        />
        <button
          type="button"
          aria-label="Close the filter"
          onClick={closeToToggle}
          className="absolute right-1.5 flex size-5 items-center justify-center rounded text-muted-foreground hover:text-foreground"
        >
          <X size={12} />
        </button>
      </div>
      {matches === 0 && (
        <p className="px-2 pt-1 text-xs text-muted-foreground" role="status">
          No matches
        </p>
      )}
    </div>
  )
}
