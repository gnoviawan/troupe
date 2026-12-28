package dev.usetroupe.android.fakes

import dev.usetroupe.android.core.data.github.GithubApi
import dev.usetroupe.android.core.data.github.GithubAssignee
import dev.usetroupe.android.core.data.github.GithubAuth
import dev.usetroupe.android.core.data.github.GithubCheck
import dev.usetroupe.android.core.data.github.GithubCheckLog
import dev.usetroupe.android.core.data.github.GithubCheckRollup
import dev.usetroupe.android.core.data.github.GithubCheckStatus
import dev.usetroupe.android.core.data.github.GithubChecks
import dev.usetroupe.android.core.data.github.GithubComment
import dev.usetroupe.android.core.data.github.GithubContext
import dev.usetroupe.android.core.data.github.GithubItemDetail
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.data.github.GithubItemState
import dev.usetroupe.android.core.data.github.GithubKindFilter
import dev.usetroupe.android.core.data.github.GithubLabel
import dev.usetroupe.android.core.data.github.GithubList
import dev.usetroupe.android.core.data.github.GithubListFilter
import dev.usetroupe.android.core.data.github.GithubListItem
import dev.usetroupe.android.core.data.github.GithubMergeAction
import dev.usetroupe.android.core.data.github.GithubMergeable
import dev.usetroupe.android.core.data.github.GithubPull
import dev.usetroupe.android.core.data.github.GithubRepo
import dev.usetroupe.android.core.data.github.GithubRepoLabel
import dev.usetroupe.android.core.data.github.GithubRepoMeta
import dev.usetroupe.android.core.data.github.GithubRepoRef
import dev.usetroupe.android.core.data.github.GithubStateAction
import dev.usetroupe.android.core.data.github.GithubStateFilter
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import java.time.Instant
import kotlinx.coroutines.CompletableDeferred

/**
 * The computer's `gh` for one repository, in memory: the mockup's PRs and issues (`g-home`,
 * `g-issues`), with times relative to [now]. Writes change the items as GitHub would.
 */
class FakeGithubApi(private val now: Long = Fixtures.NOW) : GithubApi {
    val repo = GithubRepoRef("github.com", "gn", "troupe-web")
    var auth: GithubAuth = GithubAuth.Connected("github.com", "gn", emptyList(), emptyList(), tokenFromEnv = false)
    var resolution: GithubRepo = GithubRepo.Resolved(repo, null)

    /** Set to fail every list read with this code. */
    var failLists: String? = null

    /** Set to fail the first question, whether the computer has GitHub here, with this code. */
    var failContext: String? = null

    /** Set to refuse every write with this code. */
    var refuseWrites: String? = null

    /** Set to hold the answer to a comment until it completes. */
    var holdComment: CompletableDeferred<Unit>? = null

    /** Set to hold the answer to a merge and to a close or reopen until it completes. */
    var holdWrites: CompletableDeferred<Unit>? = null

    /** The computer does what it was asked, and its answers get lost on the way. */
    var loseAnswers = false
    val calls = mutableListOf<String>()
    val filters = mutableListOf<GithubListFilter>()
    val merges = mutableListOf<GithubMergeAction>()
    val states = mutableListOf<GithubStateAction>()

    private fun ago(minutes: Long) = Instant.ofEpochMilli(now - minutes * 60_000).toString()

    private fun item(
        kind: GithubItemKind,
        number: Long,
        title: String,
        state: GithubItemState,
        author: String,
        minutes: Long,
        comments: Long = 0,
        checks: GithubCheckRollup? = null,
        labels: List<String> = emptyList(),
        assignees: List<String> = emptyList(),
    ) = GithubListItem(
        kind, number, title, state, author, labels.map { GithubLabel(it, "d73a4a") }, assignees, comments, ago(minutes),
        "https://github.com/gn/troupe-web/${if (kind == GithubItemKind.Pr) "pull" else "issues"}/$number", checks,
    )

    val items = mutableListOf(
        item(GithubItemKind.Pr, 128, "Fix the flaky login test", GithubItemState.Open, "gn", 4, 1, GithubCheckRollup.Pending, listOf("bug"), listOf("gn")),
        item(GithubItemKind.Pr, 125, "Rate limit the upload route", GithubItemState.Open, "dana", 60, 2, GithubCheckRollup.Success),
        item(GithubItemKind.Pr, 127, "Add dark mode to settings", GithubItemState.Draft, "gn", 24 * 60),
        item(GithubItemKind.Pr, 126, "Write the release notes", GithubItemState.Merged, "gn", 2 * 24 * 60),
        item(GithubItemKind.Issue, 131, "Login test fails one run in five", GithubItemState.Open, "gn", 2 * 24 * 60, 3, labels = listOf("bug"), assignees = listOf("gn")),
        item(GithubItemKind.Issue, 129, "Dark mode for settings", GithubItemState.Open, "dana", 5 * 24 * 60, 1, labels = listOf("enhancement", "ui"), assignees = listOf("gn", "dk")),
        item(GithubItemKind.Issue, 120, "Upload button stays disabled", GithubItemState.Closed, "gn", 3 * 24 * 60),
    )
    private val reviewRequested = setOf(125L)
    val comments = mutableMapOf(
        128L to mutableListOf(GithubComment("c1", "gn", false, "The test waited 500 ms for the session cookie. It now waits for the cookie itself.", ago(4), "")),
        131L to mutableListOf(GithubComment("c2", "dana", false, "Seen it twice on CI today. Always the redirect step.", ago(24 * 60), "")),
    )
    var mergeState = "UNSTABLE"
    var autoMerge = false
    var checks = mutableListOf(
        GithubCheck("lint", "CI", GithubCheckStatus.Success, null, 1),
        GithubCheck("unit", "CI", GithubCheckStatus.Success, null, 2),
        GithubCheck("build", "CI", GithubCheckStatus.Success, null, 3),
        GithubCheck("e2e (chromium)", "CI", GithubCheckStatus.Pending, "https://github.com/gn/troupe-web/actions/runs/9/job/9001", 9001),
    )
    val logTail = listOf(
        "Running 42 tests using 4 workers",
        "✓ settings › saves theme (812ms)",
        "✘ login › redirects after sign-in (5.0s)",
        "  Error: expect(page).toHaveURL()",
        "1 failed, 41 passed (38.4s)",
        "error: \"test:e2e\" exited with code 1",
    ).joinToString("\n")

    private fun refused(): WorkspaceResult.Failed? = refuseWrites?.let { WorkspaceResult.Failed(it, "refused: $it") }

    override suspend fun context(cwd: String): WorkspaceResult<GithubContext> {
        calls += "context"
        failContext?.let { return WorkspaceResult.Failed(it, "context failed: $it") }
        return WorkspaceResult.Ok(GithubContext(auth, resolution))
    }

    override suspend fun items(cwd: String, filter: GithubListFilter, refresh: Boolean): WorkspaceResult<GithubList> {
        calls += "items"
        filters += filter
        failLists?.let { return WorkspaceResult.Failed(it, "lists failed: $it") }
        val matched = items.filter { item ->
            val kind = when (filter.kind) {
                GithubKindFilter.All -> true
                GithubKindFilter.Pr -> item.kind == GithubItemKind.Pr
                GithubKindFilter.Issue -> item.kind == GithubItemKind.Issue
            }
            val state = when (filter.state) {
                GithubStateFilter.All -> true
                GithubStateFilter.Open -> item.state == GithubItemState.Open || item.state == GithubItemState.Draft
                GithubStateFilter.Closed -> item.state == GithubItemState.Closed
                GithubStateFilter.Merged -> item.state == GithubItemState.Merged
                GithubStateFilter.Draft -> item.state == GithubItemState.Draft
            }
            val assignee = when (val a = filter.assignee) {
                GithubAssignee.Anyone -> true
                GithubAssignee.Me -> "gn" in item.assignees
                GithubAssignee.Unassigned -> item.assignees.isEmpty()
                is GithubAssignee.User -> a.login in item.assignees
            }
            val labels = filter.labels.isEmpty() || item.labels.any { it.name in filter.labels }
            val review = !filter.reviewRequested || item.number in reviewRequested
            val search = filter.search.isBlank() || item.title.contains(filter.search, ignoreCase = true)
            kind && state && assignee && labels && review && search
        }
        return WorkspaceResult.Ok(GithubList(repo, matched, ago(0)))
    }

    override suspend fun item(cwd: String, kind: GithubItemKind, number: Long, refresh: Boolean): WorkspaceResult<GithubItemDetail> {
        calls += "item:$number"
        val item = items.firstOrNull { it.number == number && it.kind == kind }
            ?: return WorkspaceResult.Failed("GH_NOT_FOUND", "No item #$number")
        val pr = if (kind == GithubItemKind.Pr) {
            GithubPull("fix-login", "abc123", "main", GithubMergeable.Mergeable, mergeState, autoMerge, 13, 1, 4, 0)
        } else {
            null
        }
        val body = when (number) {
            128L -> "Wait for the session cookie instead of a fixed 500 ms sleep."
            131L -> "The e2e login test fails about one run in five on CI. It always passes on my machine.\n\nSteps: run `bun run test:e2e login` ten times."
            else -> ""
        }
        return WorkspaceResult.Ok(
            GithubItemDetail(repo, item, body, item.updatedAt, comments[number].orEmpty().toList(), null, pr, ago(0)),
        )
    }

    override suspend fun checks(cwd: String, number: Long, refresh: Boolean): WorkspaceResult<GithubChecks> {
        calls += "checks:$number"
        val rollup = when {
            checks.any { it.status == GithubCheckStatus.Failure } -> GithubCheckRollup.Failure
            checks.any { it.status == GithubCheckStatus.Pending } -> GithubCheckRollup.Pending
            checks.isEmpty() -> null
            else -> GithubCheckRollup.Success
        }
        return WorkspaceResult.Ok(GithubChecks("abc123", rollup, checks.toList(), ago(0)))
    }

    override suspend fun checkLog(cwd: String, jobId: Long): WorkspaceResult<GithubCheckLog> {
        calls += "log:$jobId"
        return WorkspaceResult.Ok(GithubCheckLog(jobId, logTail, truncated = false))
    }

    override suspend fun repoMeta(cwd: String): WorkspaceResult<GithubRepoMeta> {
        calls += "meta"
        return WorkspaceResult.Ok(
            GithubRepoMeta(listOf("bug", "enhancement", "ui").map { GithubRepoLabel(it, "d73a4a", null) }, listOf("gn", "dana", "dk"), "gn"),
        )
    }

    override suspend fun merge(cwd: String, number: Long, action: GithubMergeAction): WorkspaceResult<Unit> {
        calls += "merge:$number"
        holdWrites?.await()
        refused()?.let { return it }
        merges += action
        when (action) {
            is GithubMergeAction.Merge -> replace(number) { it.copy(state = GithubItemState.Merged) }
            is GithubMergeAction.EnableAutoMerge -> autoMerge = true
            GithubMergeAction.DisableAutoMerge -> autoMerge = false
        }
        if (loseAnswers) return WorkspaceResult.Failed("UNREACHABLE", "The computer did not answer")
        return WorkspaceResult.Ok(Unit)
    }

    override suspend fun comment(cwd: String, kind: GithubItemKind, number: Long, body: String): WorkspaceResult<GithubComment> {
        calls += "comment:$number"
        holdComment?.await()
        refused()?.let { return it }
        val comment = GithubComment("new-${comments[number]?.size ?: 0}", "gn", false, body, ago(0), "")
        comments.getOrPut(number) { mutableListOf() } += comment
        return WorkspaceResult.Ok(comment)
    }

    override suspend fun setState(cwd: String, kind: GithubItemKind, number: Long, action: GithubStateAction): WorkspaceResult<Unit> {
        calls += "state:$number"
        holdWrites?.await()
        refused()?.let { return it }
        states += action
        replace(number) {
            it.copy(state = if (action is GithubStateAction.Close) GithubItemState.Closed else GithubItemState.Open)
        }
        return WorkspaceResult.Ok(Unit)
    }

    private fun replace(number: Long, change: (GithubListItem) -> GithubListItem) {
        val index = items.indexOfFirst { it.number == number }
        if (index >= 0) items[index] = change(items[index])
    }
}
