import type { GithubComment as GithubCommentData } from '@shared/types/github.types'
import { AgentProse } from '@/components/chat/chat-agent-prose'
import { GithubAuthorLink, GithubAvatar, relativeAgo } from './github-status'

/** GitHub markdown, rendered by the chat's hardened renderer (links confirm before opening). */
export function GithubMarkdown({
  text,
  scope
}: {
  text: string
  /** Stable key for the external-link confirm (the comment id). */
  scope: string
}): React.JSX.Element {
  return (
    <AgentProse
      text={text}
      streaming={false}
      reduced
      linkScope={scope}
      className="github-prose text-base leading-relaxed"
    />
  )
}

/** One conversation or review comment: author and time, then the markdown body. */
export function GithubComment({ comment }: { comment: GithubCommentData }): React.JSX.Element {
  return (
    <article className="min-w-0 overflow-hidden rounded-lg border border-border bg-card">
      <header className="flex min-h-9 min-w-0 items-center gap-1.5 border-b border-border bg-muted/50 px-3 py-1.5 text-xs">
        <GithubAvatar login={comment.author} size="xs" isBot={comment.isBot} />
        <GithubAuthorLink login={comment.author} isBot={comment.isBot} />
        <time
          dateTime={comment.createdAt}
          title={new Date(comment.createdAt).toLocaleString()}
          className="shrink-0 tabular-nums text-muted-foreground"
        >
          {relativeAgo(comment.createdAt)}
        </time>
      </header>
      <div className="min-w-0 px-3 py-2">
        {comment.body.trim() ? (
          <GithubMarkdown text={comment.body} scope={comment.id} />
        ) : (
          <p className="text-xs italic text-muted-foreground">No content.</p>
        )}
      </div>
    </article>
  )
}
