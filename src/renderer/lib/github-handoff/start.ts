import type { GithubItemDetail } from '@shared/types/github.types'
import { itemReference, itemSummaryData } from './item-context'
import type { HandoffPrompt } from './untrusted'

/** The host's longest branch slug (`BRANCH_SLUG_MAX_LEN` in `worktree_branch.rs`). */
const BRANCH_SLUG_MAX = 48

/**
 * The Start working branch slug: `issue-<n>-<title words>`, lowercase
 * `a-z0-9` runs joined by `-`, cut at a word boundary to fit 48 characters,
 * so the worktree branch reads `chat/issue-15-fix-the-crash`.
 */
export function issueBranchSlug(number: number, title: string): string {
  const prefix = `issue-${number}`
  const words = title
    .normalize('NFKD')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, ' ')
    .trim()
    .split(/\s+/)
    .filter(Boolean)
  let slug = prefix
  for (const word of words) {
    const next = `${slug}-${word}`
    if (next.length > BRANCH_SLUG_MAX) break
    slug = next
  }
  return slug
}

/**
 * Ask's opening question, left as an unsent composer draft so the user can
 * send it or write their own. Troupe's own words only: the item itself
 * reaches the agent through the read-only guard and `gh`, never here.
 */
export function askDraft(kind: 'issue' | 'pr'): string {
  return kind === 'pr'
    ? 'Explain what this pull request changes, why, and anything risky in it.'
    : 'Summarize this issue and point me to the code it involves.'
}

/**
 * CAP-5 Start: the editable card an issue seeds into a new worktree chat. The
 * user sends it; nothing here is dispatched on its own.
 */
export function startIssuePrompt(detail: GithubItemDetail): HandoffPrompt {
  const ref = itemReference(detail.repo, detail.item.number)
  return {
    instructions: [
      `Work on GitHub issue ${ref} in this worktree.`,
      'Read the issue below, find the cause in the code, make the change, and add or update tests.',
      'Do not close the issue or post to GitHub.'
    ].join('\n'),
    data: `Issue ${ref}\n${itemSummaryData(detail)}`
  }
}
