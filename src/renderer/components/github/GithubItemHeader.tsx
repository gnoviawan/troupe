import type { GithubItemDetail } from '@shared/types/github.types'
import { useState } from 'react'
import { toast } from 'sonner'
import { ConfirmedExternalLink } from '@/components/external-link/ExternalLinkConfirm'
import { Check, Copy, ExternalLink, RefreshCw } from '@/components/icons'
import { DiffStatCounts } from '@/components/ui/diff-stat-counts'
import { FOCUS_RING_CLASS, PANEL_ICON_BUTTON_CLASS } from '@/components/ui/panel-styles'
import { useMobileWebShell } from '@/hooks/use-mobile-web-shell'
import { copyText } from '@/lib/copy-text'
import { cn } from '@/lib/utils'
import type { GithubItemRef } from '@/stores/github-store'
import { GithubItemMenu, GithubStateButton } from './GithubItemMenu'
import { GithubAuthorLink, GithubAvatar, ItemStatePill, relativeAgo } from './github-status'

interface GithubItemHeaderProps {
  itemRef: GithubItemRef
  detail: GithubItemDetail
  refreshing: boolean
  onRefresh: () => void
  onEditLabels: () => void
  onEditAssignees: () => void
}

/**
 * The item page's header (mockups C and G): state, repository and actions;
 * the title; who opened it and when; for a PR its branches and size.
 */
export function GithubItemHeader({
  itemRef,
  detail,
  refreshing,
  onRefresh,
  onEditLabels,
  onEditAssignees
}: GithubItemHeaderProps): React.JSX.Element {
  const isMobile = useMobileWebShell()
  const { item, repo, pr } = detail
  // A merged PR's byline names who merged it, as github.com's does. A deleted
  // merger leaves an empty actor ("Someone"); without a merge event the author
  // leads and the wording says only that it was merged.
  const mergedEvent =
    item.state === 'merged'
      ? [...detail.timeline].reverse().find((event) => event.kind === 'merged')
      : undefined
  const byline = mergedEvent ? mergedEvent.actor : item.author
  return (
    <header className="flex min-w-0 flex-col gap-2.5">
      <div className="flex min-w-0 items-center gap-2">
        <ItemStatePill kind={item.kind} state={item.state} stateReason={detail.stateReason} />
        <ConfirmedExternalLink
          href={`https://${repo.host}/${repo.owner}/${repo.name}`}
          title={`Open ${repo.owner}/${repo.name} on ${repo.host === 'github.com' ? 'GitHub' : repo.host}`}
          className={cn(
            'min-w-0 truncate rounded-sm text-xs text-muted-foreground underline-offset-2 transition-colors duration-150 ease-out hover:text-primary hover:underline',
            FOCUS_RING_CLASS
          )}
        >
          {repo.owner}/{repo.name}
        </ConfirmedExternalLink>
        <span className="ml-auto flex shrink-0 items-center gap-1">
          <button
            type="button"
            onClick={onRefresh}
            disabled={refreshing}
            className={cn(PANEL_ICON_BUTTON_CLASS, 'pointer-coarse:size-11')}
            title="Refresh"
            aria-label="Refresh"
          >
            <RefreshCw size={14} aria-hidden="true" className={cn(refreshing && 'animate-spin')} />
          </button>
          {!isMobile && (
            <>
              <ConfirmedExternalLink
                href={item.url}
                className="inline-flex h-7 items-center gap-1 rounded-md px-2 text-xs text-muted-foreground hover:bg-foreground/[0.03] hover:text-foreground focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-focus-ring"
              >
                <ExternalLink size={14} aria-hidden="true" />
                <span className="hidden sm:inline">Open on GitHub</span>
                <span className="sr-only sm:hidden">Open on GitHub</span>
              </ConfirmedExternalLink>
              <GithubStateButton itemRef={itemRef} detail={detail} />
            </>
          )}
          <GithubItemMenu
            itemRef={itemRef}
            detail={detail}
            onEditLabels={onEditLabels}
            onEditAssignees={onEditAssignees}
          />
        </span>
      </div>
      <h1 className="break-words text-xl font-semibold leading-snug text-foreground sm:text-2xl">
        {item.title}{' '}
        <span className="font-normal tabular-nums text-muted-foreground">#{item.number}</span>
      </h1>
      {/* github.com's byline: "ana wants to merge into base from head", or who merged it. */}
      <p className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-1 text-sm text-muted-foreground">
        <GithubAvatar login={byline} size="sm" />
        <GithubAuthorLink login={byline} />
        {pr ? (
          <>
            <span>
              {item.state === 'merged'
                ? mergedEvent
                  ? 'merged into'
                  : 'was merged into'
                : 'wants to merge into'}
            </span>
            <BranchRef name={pr.baseRefName} />
            <span>from</span>
            <BranchRef name={pr.headRefName} copyable />
          </>
        ) : (
          <>
            <span>
              opened this issue{' '}
              <time dateTime={detail.createdAt}>{relativeAgo(detail.createdAt)}</time>
            </span>
            <span aria-hidden="true">·</span>
            <span>
              updated <time dateTime={item.updatedAt}>{relativeAgo(item.updatedAt)}</time>
            </span>
          </>
        )}
      </p>
      {pr && (
        <p className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-1 text-xs text-muted-foreground">
          {mergedEvent && byline !== item.author ? (
            <span>
              opened by <GithubAuthorLink login={item.author} />{' '}
              <time dateTime={detail.createdAt}>{relativeAgo(detail.createdAt)}</time>
            </span>
          ) : (
            <span>
              opened <time dateTime={detail.createdAt}>{relativeAgo(detail.createdAt)}</time>
            </span>
          )}
          <span aria-hidden="true">·</span>
          <span>
            updated <time dateTime={item.updatedAt}>{relativeAgo(item.updatedAt)}</time>
          </span>
          <span aria-hidden="true">·</span>
          <span className="tabular-nums">
            {pr.changedFiles} {pr.changedFiles === 1 ? 'file' : 'files'} changed
          </span>
          <span className="tabular-nums">
            <DiffStatCounts added={pr.additions} removed={pr.deletions} />
          </span>
        </p>
      )}
    </header>
  )
}

/**
 * A branch name as github.com prints it: monospace on a blue wash. The head
 * branch has a copy button beside it, like github.com's.
 */
function BranchRef({ name, copyable = false }: { name: string; copyable?: boolean }) {
  const [copied, setCopied] = useState(false)
  return (
    <span className="inline-flex min-w-0 max-w-full items-center gap-0.5">
      <code
        title={name}
        className="min-w-0 truncate rounded-md bg-primary/10 px-1.5 py-0.5 font-mono text-xs text-primary"
      >
        {name}
      </code>
      {copyable && (
        <button
          type="button"
          aria-label={copied ? 'Branch name copied' : `Copy branch name ${name}`}
          title={copied ? 'Copied' : 'Copy branch name'}
          onClick={() => {
            void copyText(name).then((ok) => {
              if (!ok) {
                toast.error("Couldn't copy the branch name")
                return
              }
              setCopied(true)
              window.setTimeout(() => setCopied(false), 1500)
            })
          }}
          className={cn(PANEL_ICON_BUTTON_CLASS, 'size-6 pointer-coarse:size-11')}
        >
          {copied ? (
            <Check size={14} aria-hidden="true" className="text-success" />
          ) : (
            <Copy size={14} aria-hidden="true" />
          )}
        </button>
      )}
    </span>
  )
}
