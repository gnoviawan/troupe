import type {
  GithubComment,
  GithubItemDetail,
  GithubTimelineEvent
} from '@shared/types/github.types'
import { useState } from 'react'
import {
  ChevronRight,
  CircleCheck,
  CircleDot,
  GitMerge,
  Tag,
  type TermulIcon,
  User
} from '@/components/icons'
import { cn } from '@/lib/utils'
import { GithubMarkdown } from './GithubComment'
import { GithubAuthorLink, GithubAvatar, LabelChip, relativeAgo, STATE_FILL } from './github-status'
import { plainPreview } from './plain-preview'

type TimelineEntry =
  | { kind: 'comment'; at: string; comment: GithubComment }
  | { kind: 'event'; at: string; event: GithubTimelineEvent }

/** GitHub records a ClosedEvent about a second after a merge; the merge already says it. */
const MERGE_CLOSE_WINDOW_MS = 5_000

function withoutMergeCloses(events: GithubTimelineEvent[]): GithubTimelineEvent[] {
  const merges = events
    .filter((event) => event.kind === 'merged')
    .map((event) => Date.parse(event.createdAt))
  return events.filter((event) => {
    if (event.kind !== 'closed') return true
    const at = Date.parse(event.createdAt)
    return !merges.some((merged) => at >= merged && at - merged <= MERGE_CLOSE_WINDOW_MS)
  })
}

/** Comments and events, oldest first; equal times keep comments before events. */
function timelineEntries(detail: GithubItemDetail): TimelineEntry[] {
  const entries: TimelineEntry[] = [
    ...detail.comments.map((comment) => ({
      kind: 'comment' as const,
      at: comment.createdAt,
      comment
    })),
    ...withoutMergeCloses(detail.timeline).map((event) => ({
      kind: 'event' as const,
      at: event.createdAt,
      event
    }))
  ]
  return entries
    .map((entry, index) => ({ entry, index, time: Date.parse(entry.at) || 0 }))
    .sort((a, b) => a.time - b.time || a.index - b.index)
    .map(({ entry }) => entry)
}

/** Grey event badge (label and assignee changes). */
const QUIET_BADGE = 'border border-border bg-muted text-muted-foreground'

/** The time as github.com prints it ("3h ago"), the full date on hover. */
function When({ iso }: { iso: string }): React.JSX.Element {
  return (
    <time
      dateTime={iso}
      title={new Date(iso).toLocaleString()}
      className="shrink-0 tabular-nums text-muted-foreground"
    >
      {relativeAgo(iso)}
    </time>
  )
}

/**
 * The item's conversation laid out like github.com's: the description as the
 * opening comment box, then comment boxes and label / assignee / state events
 * in time order on one rail. Bot comments start folded to one line.
 */
export function GithubTimeline({
  detail,
  scope
}: {
  detail: GithubItemDetail
  /** Link-confirm scope prefix (the item key). */
  scope: string
}): React.JSX.Element {
  const { item } = detail
  const lastClosedId = [...detail.timeline].reverse().find((event) => event.kind === 'closed')?.id
  return (
    <ol aria-label="Conversation" className="flex min-w-0 flex-col">
      <TimelineRow rail={<GithubAvatar login={item.author} size="lg" />}>
        <CommentBox
          author={item.author}
          createdAt={detail.createdAt}
          isAuthor
          label="Description"
          owner
        >
          {detail.body.trim() ? (
            <GithubMarkdown text={detail.body} scope={`${scope}-body`} />
          ) : (
            <p className="text-sm italic text-muted-foreground">No description provided.</p>
          )}
        </CommentBox>
      </TimelineRow>
      {timelineEntries(detail).map((entry) =>
        entry.kind === 'comment' ? (
          entry.comment.isBot ? (
            <BotComment key={entry.comment.id} comment={entry.comment} />
          ) : (
            <TimelineRow
              key={entry.comment.id}
              rail={<GithubAvatar login={entry.comment.author} size="lg" />}
            >
              <CommentBox
                author={entry.comment.author}
                createdAt={entry.comment.createdAt}
                isAuthor={entry.comment.author === item.author}
                label={`Comment by ${entry.comment.author}`}
              >
                {entry.comment.body.trim() ? (
                  <GithubMarkdown text={entry.comment.body} scope={entry.comment.id} />
                ) : (
                  <p className="text-xs italic text-muted-foreground">No content.</p>
                )}
              </CommentBox>
            </TimelineRow>
          )
        ) : (
          <EventRow
            key={entry.event.id}
            event={entry.event}
            closedTone={
              item.kind === 'pr'
                ? STATE_FILL.closed
                : // Only the latest close can carry the item's current reason.
                  detail.stateReason === 'not_planned' && entry.event.id === lastClosedId
                  ? STATE_FILL.grey
                  : undefined
            }
          />
        )
      )}
    </ol>
  )
}

/**
 * github.com's comment box: a bordered card whose header bar names the
 * author, the time and their role, over the markdown body. The opening post
 * takes a blue edge, as github.com marks the author's own description.
 */
function CommentBox({
  author,
  createdAt,
  isAuthor,
  owner = false,
  label,
  children
}: {
  author: string
  createdAt: string
  /** The comment is by the item's author: an "Author" badge. */
  isAuthor: boolean
  /** The opening post (the description). */
  owner?: boolean
  label: string
  children: React.ReactNode
}): React.JSX.Element {
  return (
    <article
      aria-label={label}
      className={cn(
        'min-w-0 overflow-hidden rounded-lg border bg-card',
        owner ? 'border-primary/40' : 'border-border'
      )}
    >
      <header
        className={cn(
          'flex min-h-10 min-w-0 items-center gap-1.5 border-b px-4 py-2 text-sm',
          owner ? 'border-primary/40 bg-primary/10' : 'border-border bg-muted/50'
        )}
      >
        <GithubAuthorLink login={author} className="min-w-[4rem]" />
        <span className="shrink-0 text-muted-foreground max-[480px]:hidden">commented</span>
        <When iso={createdAt} />
        {isAuthor && (
          <span className="ml-auto shrink-0 rounded-full border border-border px-2 py-px text-xs font-medium text-muted-foreground">
            Author
          </span>
        )}
      </header>
      <div className="min-w-0 px-4 py-3">{children}</div>
    </article>
  )
}

/** One timeline entry: a rail glyph on a vertical line, then the content. */
function TimelineRow({
  rail,
  compact = false,
  children
}: {
  rail: React.ReactNode
  /** Events sit closer together than posts, on a narrower glyph. */
  compact?: boolean
  children: React.ReactNode
}): React.JSX.Element {
  return (
    <li
      className={cn(
        'relative flex min-w-0 gap-3 before:absolute before:bottom-0 before:left-5 before:top-0 before:w-0.5 before:bg-border last:before:hidden',
        compact ? 'pb-4' : 'pb-6'
      )}
    >
      <span className="relative z-[1] flex w-10 shrink-0 justify-center">{rail}</span>
      <div className={cn('min-w-0 flex-1', compact && 'pt-1')}>{children}</div>
    </li>
  )
}

function BotComment({ comment }: { comment: GithubComment }): React.JSX.Element {
  const [open, setOpen] = useState(false)
  const preview = plainPreview(comment.body)
  return (
    <TimelineRow rail={<GithubAvatar login={comment.author} size="lg" isBot />}>
      <article
        aria-label={`Comment by ${comment.author} (bot)`}
        className="min-w-0 overflow-hidden rounded-lg border border-border bg-card"
      >
        <button
          type="button"
          aria-expanded={open}
          aria-label={`${open ? 'Hide' : 'Show'} comment by ${comment.author}`}
          onClick={() => setOpen(!open)}
          className={cn(
            'flex min-h-10 w-full min-w-0 items-center gap-2 px-4 py-2 text-left text-sm transition-colors duration-150 ease-out hover:bg-foreground/[0.03]',
            open && 'border-b border-border bg-muted/50',
            'focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-focus-ring'
          )}
        >
          <ChevronRight
            size={14}
            aria-hidden="true"
            className={cn(
              'shrink-0 text-muted-foreground transition-transform duration-150 ease-out motion-reduce:transition-none',
              open && 'rotate-90'
            )}
          />
          <span className="shrink-0 font-semibold text-foreground">
            {comment.author.replace(/\[bot\]$/i, '')}
          </span>
          <span className="shrink-0 rounded-full border border-border px-1.5 text-xs font-medium text-muted-foreground">
            bot
          </span>
          <span className="min-w-0 flex-1 truncate text-muted-foreground">
            {open ? <When iso={comment.createdAt} /> : preview}
          </span>
        </button>
        {open && (
          <div className="min-w-0 px-4 py-3">
            <GithubMarkdown text={comment.body} scope={comment.id} />
          </div>
        )}
      </article>
    </TimelineRow>
  )
}

/**
 * Event glyphs as github.com draws them: a grey badge for edits, and the
 * state colours for close, merge and reopen.
 */
const EVENT_LOOK: Record<
  GithubTimelineEvent['kind'],
  { Icon: TermulIcon; verb: string; badge: string }
> = {
  labeled: { Icon: Tag, verb: 'added', badge: QUIET_BADGE },
  unlabeled: { Icon: Tag, verb: 'removed', badge: QUIET_BADGE },
  assigned: { Icon: User, verb: 'assigned', badge: QUIET_BADGE },
  unassigned: { Icon: User, verb: 'unassigned', badge: QUIET_BADGE },
  closed: { Icon: CircleCheck, verb: 'closed this', badge: STATE_FILL.done },
  merged: { Icon: GitMerge, verb: 'merged this', badge: STATE_FILL.done },
  reopened: { Icon: CircleDot, verb: 'reopened this', badge: STATE_FILL.open }
}

function EventRow({
  event,
  closedTone
}: {
  event: GithubTimelineEvent
  /** A closed event's badge when not purple: red for a PR closed unmerged, grey for "not planned". */
  closedTone?: string
}): React.JSX.Element {
  const look = EVENT_LOOK[event.kind]
  const { Icon, verb } = look
  const badge = event.kind === 'closed' && closedTone ? closedTone : look.badge
  const self = event.assignee !== null && event.assignee === event.actor
  return (
    <TimelineRow
      compact
      rail={
        // The page-coloured ring cuts the rail line around the badge.
        <span
          className={cn(
            'flex size-8 items-center justify-center rounded-full ring-4 ring-background',
            badge
          )}
        >
          <Icon size={16} aria-hidden="true" />
        </span>
      }
    >
      <p className="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-1 text-sm text-muted-foreground">
        {event.actor && <GithubAvatar login={event.actor} size="sm" />}
        <GithubAuthorLink login={event.actor} />
        <span>
          {(event.kind === 'assigned' || event.kind === 'unassigned') && self
            ? event.kind === 'assigned'
              ? 'self-assigned this'
              : 'removed their assignment'
            : verb}
        </span>
        {event.label && <LabelChip label={event.label} size="md" />}
        {event.assignee && !self && <GithubAuthorLink login={event.assignee} />}
        <When iso={event.createdAt} />
      </p>
    </TimelineRow>
  )
}
