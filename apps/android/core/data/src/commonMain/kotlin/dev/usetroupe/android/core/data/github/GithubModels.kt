package dev.usetroupe.android.core.data.github

/*
 * The host's GitHub contract (`src-tauri/src/github/types.rs`, mirrored by
 * `src/shared/types/github.types.ts`), read into closed types. Times stay the host's ISO 8601
 * strings; the screens turn them into ages.
 */

/** Codes the GitHub routes answer (`src-tauri/src/github/error.rs:33-47`). */
object GithubCodes {
    const val CLI_MISSING = "GH_CLI_MISSING"
    const val UNAUTHENTICATED = "GH_UNAUTHENTICATED"
    const val NOT_GITHUB_REPO = "GH_NOT_GITHUB_REPO"
    const val RATE_LIMITED = "GH_RATE_LIMITED"
    const val NOT_FOUND = "GH_NOT_FOUND"
    const val NOT_MERGEABLE = "GH_NOT_MERGEABLE"
    const val EMPTY_COMMENT = "GH_EMPTY_COMMENT"
    const val TIMEOUT = "GH_TIMEOUT"
    const val FAILED = "GH_FAILED"
}

enum class GithubItemKind(val wire: String) {
    Issue("issue"),
    Pr("pr"),
}

enum class GithubItemState { Open, Closed, Merged, Draft }

enum class GithubCheckRollup { Success, Failure, Pending }

enum class GithubCheckStatus { Success, Failure, Pending, Skipped, Neutral, Cancelled }

enum class GithubMergeMethod(val wire: String) {
    Merge("merge"),
    Squash("squash"),
    Rebase("rebase"),
}

enum class GithubCloseReason(val wire: String) {
    Completed("completed"),
    NotPlanned("not_planned"),
}

enum class GithubMergeable { Mergeable, Conflicting, Unknown }

/** `GithubRepoRef`: `host` is `github.com` or an Enterprise host in gh's inventory. */
data class GithubRepoRef(val host: String, val owner: String, val name: String) {
    val slug: String get() = "$owner/$name"
    val webUrl: String get() = "https://$host/$owner/$name"
}

/** `GithubAuthStatus`, tagged by `state`. Troupe stores no token: this is the computer's `gh` login. */
sealed interface GithubAuth {
    data object CliMissing : GithubAuth

    /** [loginCommand] is what the host would run in a terminal to sign in (`gh auth login …`). */
    data class SignedOut(val host: String, val loginCommand: String) : GithubAuth

    data class Connected(
        val host: String,
        val account: String,
        val missingScopes: List<String>,
        val fixCommands: List<String>,
        /** `GH_TOKEN` or `GITHUB_TOKEN` overrides the login (`tokenSource: env`). */
        val tokenFromEnv: Boolean,
    ) : GithubAuth
}

/** `GithubRepoResolution`, tagged by `kind`. */
sealed interface GithubRepo {
    data object NotGithub : GithubRepo

    data class Resolved(val origin: GithubRepoRef, val upstream: GithubRepoRef?) : GithubRepo
}

/** `POST /github/context`. */
data class GithubContext(val auth: GithubAuth, val repo: GithubRepo)

data class GithubLabel(val name: String, val color: String)

/** One row of `/github/items` (`GithubListItem`). */
data class GithubListItem(
    val kind: GithubItemKind,
    val number: Long,
    val title: String,
    val state: GithubItemState,
    val author: String,
    val labels: List<GithubLabel>,
    val assignees: List<String>,
    val commentCount: Long,
    val updatedAt: String,
    val url: String,
    val checks: GithubCheckRollup?,
)

/** At most 50 items, newest first by [GithubListFilter.sort] (`src-tauri/src/github/items.rs:10`). */
data class GithubList(val repo: GithubRepoRef, val items: List<GithubListItem>, val fetchedAt: String)

enum class GithubKindFilter(val wire: String) {
    All("all"),
    Issue("issue"),
    Pr("pr"),
}

enum class GithubStateFilter(val wire: String) {
    All("all"),
    Open("open"),
    Closed("closed"),
    Merged("merged"),
    Draft("draft"),
}

/** `GithubAssigneeFilter`, tagged by `kind`. */
sealed interface GithubAssignee {
    data object Anyone : GithubAssignee

    data object Me : GithubAssignee

    data object Unassigned : GithubAssignee

    data class User(val login: String) : GithubAssignee
}

/** `GithubListFilter`; the repository slot is always `origin` on the phone. */
data class GithubListFilter(
    val kind: GithubKindFilter,
    val state: GithubStateFilter = GithubStateFilter.Open,
    val search: String = "",
    val labels: List<String> = emptyList(),
    val assignee: GithubAssignee = GithubAssignee.Anyone,
    val reviewRequested: Boolean = false,
)

data class GithubComment(
    val id: String,
    val author: String,
    val isBot: Boolean,
    val body: String,
    val createdAt: String,
    val url: String,
)

/** `GithubPullDetail`, without the review threads' bodies: the phone shows how many wait. */
data class GithubPull(
    val headRef: String,
    val headSha: String,
    val baseRef: String,
    val mergeable: GithubMergeable,
    /** GitHub's `mergeStateStatus`: CLEAN, HAS_HOOKS, UNSTABLE, BLOCKED, BEHIND, DIRTY, DRAFT, UNKNOWN. */
    val mergeStateStatus: String,
    val autoMergeEnabled: Boolean,
    val additions: Long,
    val deletions: Long,
    val changedFiles: Long,
    val unresolvedThreads: Int,
)

/** `POST /github/item` (`GithubItemDetail`). */
data class GithubItemDetail(
    val repo: GithubRepoRef,
    val item: GithubListItem,
    val body: String,
    val createdAt: String,
    val comments: List<GithubComment>,
    val stateReason: GithubCloseReason?,
    val pr: GithubPull?,
    val fetchedAt: String,
)

data class GithubCheck(
    val name: String,
    val workflow: String?,
    val status: GithubCheckStatus,
    val detailsUrl: String?,
    /** An Actions job; its log tail comes from `/github/check-log`. */
    val jobId: Long?,
)

/** `POST /github/checks` (`GithubChecksResult`). */
data class GithubChecks(val headSha: String, val rollup: GithubCheckRollup?, val checks: List<GithubCheck>, val fetchedAt: String)

/** `POST /github/check-log`: the job log's last lines. */
data class GithubCheckLog(val jobId: Long, val tail: String, val truncated: Boolean)

data class GithubRepoLabel(val name: String, val color: String, val description: String?)

/** `POST /github/repo-meta`: the label and assignee choices, and who is signed in. */
data class GithubRepoMeta(val labels: List<GithubRepoLabel>, val assignableUsers: List<String>, val viewer: String)

/** `GithubMergeAction`, tagged by `kind`. */
sealed interface GithubMergeAction {
    data class Merge(val method: GithubMergeMethod) : GithubMergeAction

    data class EnableAutoMerge(val method: GithubMergeMethod) : GithubMergeAction

    data object DisableAutoMerge : GithubMergeAction
}

/** `GithubItemStateAction`, tagged by `kind`; a PR close ignores the reason. */
sealed interface GithubStateAction {
    data class Close(val reason: GithubCloseReason) : GithubStateAction

    data object Reopen : GithubStateAction
}

/** An item's state glyph and colour role (docs/design/status.md "GitHub items"; `github-status.tsx` `itemStateLook`). */
enum class GithubGlyph(val label: String) {
    PrOpen("Open"),
    PrDraft("Draft"),
    PrMerged("Merged"),
    PrClosed("Closed"),
    IssueOpen("Open"),
    IssueDone("Closed"),
    IssueNotPlanned("Closed as not planned"),
}

fun glyphOf(kind: GithubItemKind, state: GithubItemState, reason: GithubCloseReason? = null): GithubGlyph = when (kind) {
    GithubItemKind.Pr -> when (state) {
        GithubItemState.Open -> GithubGlyph.PrOpen
        GithubItemState.Draft -> GithubGlyph.PrDraft
        GithubItemState.Merged -> GithubGlyph.PrMerged
        GithubItemState.Closed -> GithubGlyph.PrClosed
    }
    GithubItemKind.Issue -> when {
        state == GithubItemState.Open || state == GithubItemState.Draft -> GithubGlyph.IssueOpen
        reason == GithubCloseReason.NotPlanned -> GithubGlyph.IssueNotPlanned
        else -> GithubGlyph.IssueDone
    }
}
