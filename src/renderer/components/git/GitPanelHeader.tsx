import { BranchSection } from '@/components/git/BranchSection'
import { ChangesFilter } from '@/components/git/rows'
import { Archive } from '@/components/icons'
import { QUIET_ICON_BUTTON_CLASS } from '@/components/ui/panel-styles'
import { WriteGate } from '@/components/ui/write-gate'
import { useServerAdmitsRemoteWrites } from '@/hooks/use-server-admits-remote-writes'
import { cn } from '@/lib/utils'

interface GitPanelHeaderProps {
  variant: 'desktop' | 'mobile'
  branches: string[]
  currentBranch: string | null | undefined
  /** Commits ahead of upstream; shown next to the branch when > 0. */
  ahead?: number
  hasUncommittedChanges: boolean
  isGenerating: boolean
  searchQuery: string
  onSearchQueryChange: (value: string) => void
  onCreateBranch: () => void
  onSwitchBranch: (name: string) => void
  onOpenStash: () => void
}

/**
 * Story 10: the mobile web shell (≤767px) grows the controls to the touch
 * floor. Mobile `pr-14` reserves the sheet close target so it does not overlap
 * the Stash changes button at the right edge of the branch row.
 */
const HEADER_CHROME = {
  desktop: { row: 'h-10 pl-2 pr-1.5', stashButton: 'size-7', stashIcon: 14 },
  // MobileSheetContent owns the grab handle + title above GitPanel (no top-right X),
  // so the branch row aligns cleanly to both edges.
  mobile: { row: 'min-h-12 px-2', stashButton: 'size-11', stashIcon: 16 }
} as const

/**
 * "Stash changes" icon button, gated on a read-only server. Shared by the Git
 * tab header and the right panel Changes header.
 */
export function StashChangesButton({
  size = 'desktop',
  disabled,
  onClick
}: {
  size?: 'desktop' | 'mobile'
  disabled: boolean
  onClick: () => void
}) {
  const admitted = useServerAdmitsRemoteWrites()
  const chrome = HEADER_CHROME[size]
  return (
    <WriteGate gated={!admitted} className="shrink-0">
      <button
        type="button"
        className={cn(
          QUIET_ICON_BUTTON_CLASS,
          'flex shrink-0 disabled:cursor-not-allowed disabled:opacity-40',
          chrome.stashButton
        )}
        title="Stash changes"
        aria-label="Stash changes"
        onClick={onClick}
        disabled={disabled || !admitted}
      >
        <Archive size={chrome.stashIcon} />
      </button>
    </WriteGate>
  )
}

/** Branch picker + ahead count + Stash button + "Filter changes" field. */
export function GitPanelHeader({
  variant,
  branches,
  currentBranch,
  ahead = 0,
  hasUncommittedChanges,
  isGenerating,
  searchQuery,
  onSearchQueryChange,
  onCreateBranch,
  onSwitchBranch,
  onOpenStash
}: GitPanelHeaderProps) {
  const chrome = HEADER_CHROME[variant]
  const isMobile = variant === 'mobile'

  return (
    <>
      <div className={cn('flex min-w-0 shrink-0 items-center gap-1.5', chrome.row)}>
        {/* BranchSection's trigger carries its own px-2, so pl-2 here puts
            the branch icon on the 16px panel inset. */}
        <BranchSection
          variant={isMobile ? 'mobile' : undefined}
          branches={branches}
          currentBranch={currentBranch}
          onCreateBranch={onCreateBranch}
          onSwitchBranch={onSwitchBranch}
        />
        {ahead > 0 && (
          <span
            className={cn(
              'shrink-0 tabular-nums text-muted-foreground',
              isMobile ? 'rounded-full bg-secondary px-2 py-0.5 text-xs font-medium' : 'text-2xs'
            )}
            title={`${ahead} commit${ahead === 1 ? '' : 's'} ahead of upstream`}
          >
            ↑{ahead}
          </span>
        )}
        <span className="flex-1" />
        <StashChangesButton
          size={variant}
          disabled={!hasUncommittedChanges || isGenerating}
          onClick={onOpenStash}
        />
      </div>

      <div className={cn('shrink-0 pb-2', isMobile ? 'px-3' : 'px-2')}>
        <ChangesFilter
          value={searchQuery}
          onChange={onSearchQueryChange}
          variant={isMobile ? 'mobile' : undefined}
        />
      </div>
    </>
  )
}
