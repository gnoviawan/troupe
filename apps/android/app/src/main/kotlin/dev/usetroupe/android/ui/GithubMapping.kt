package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.github.GithubAssignee
import dev.usetroupe.android.core.data.github.GithubAuth
import dev.usetroupe.android.core.data.github.GithubCheck
import dev.usetroupe.android.core.data.github.GithubCheckLog
import dev.usetroupe.android.core.data.github.GithubCheckRollup
import dev.usetroupe.android.core.data.github.GithubCheckStatus
import dev.usetroupe.android.core.data.github.GithubChecks
import dev.usetroupe.android.core.data.github.GithubCodes
import dev.usetroupe.android.core.data.github.GithubComment
import dev.usetroupe.android.core.data.github.GithubItemDetail
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.data.github.GithubItemState
import dev.usetroupe.android.core.data.github.GithubKindFilter
import dev.usetroupe.android.core.data.github.GithubListFilter
import dev.usetroupe.android.core.data.github.GithubListItem
import dev.usetroupe.android.core.data.github.GithubMergeMethod
import dev.usetroupe.android.core.data.github.GithubPull
import dev.usetroupe.android.core.data.github.GithubStateFilter
import dev.usetroupe.android.core.data.github.glyphOf
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.feature.chat.github.CheckTone
import dev.usetroupe.android.feature.chat.github.GithubChangesUi
import dev.usetroupe.android.feature.chat.github.GithubCheckRowUi
import dev.usetroupe.android.feature.chat.github.GithubChecksRowUi
import dev.usetroupe.android.feature.chat.github.GithubCommentUi
import dev.usetroupe.android.feature.chat.github.GithubHeaderUi
import dev.usetroupe.android.feature.chat.github.GithubLogLine
import dev.usetroupe.android.feature.chat.github.GithubMergeOptionUi
import dev.usetroupe.android.feature.chat.github.GithubOtherChecksUi
import dev.usetroupe.android.feature.chat.github.GithubPillUi
import dev.usetroupe.android.feature.chat.github.LogTone
import dev.usetroupe.android.feature.projects.github.ChecksTone
import dev.usetroupe.android.feature.projects.github.GithubChecksWord
import dev.usetroupe.android.feature.projects.github.GithubRowUi
import dev.usetroupe.android.feature.projects.github.GithubSectionUi
import dev.usetroupe.android.feature.projects.github.GithubSegment
import dev.usetroupe.android.feature.projects.github.GithubSetup
import dev.usetroupe.android.feature.projects.github.GithubSetupUi
import java.time.Duration
import java.time.Instant
import java.time.OffsetDateTime

/** The filter chips, kept per tab visit: PR and issue states apart, the rest shared. */
internal data class GithubChips(
    val prState: GithubStateFilter = GithubStateFilter.Open,
    val issueState: GithubStateFilter = GithubStateFilter.Open,
    val assignee: GithubAssignee = GithubAssignee.Anyone,
    val labels: Set<String> = emptySet(),
    val search: String = "",
) {
    val narrowed: Boolean get() = assignee != GithubAssignee.Anyone || labels.isNotEmpty() || search.isNotBlank()
}

/** What a list request is for on Home. */
internal enum class QueryRole { Open, Review, Recent, Only }

internal data class HomeQuery(val role: QueryRole, val filter: GithubListFilter)

/**
 * Home's lists, their sections and rows, as pure functions of the host's answers. Copy follows the
 * web client (`src/renderer/components/github/`) where it has words for the same thing.
 */
internal object GithubMapping {
    const val READ_ONLY = "This computer lets this phone read GitHub but not change it."
    private const val WEEK_MS = 7L * 24 * 60 * 60 * 1000

    // ---- queries --------------------------------------------------------------------------

    private fun base(kind: GithubKindFilter, chips: GithubChips, state: GithubStateFilter) = GithubListFilter(
        kind = kind,
        state = state,
        search = chips.search.trim(),
        labels = chips.labels.sorted(),
        assignee = chips.assignee,
    )

    /**
     * Open PRs come with two more lists: the ones that wait for the user's review on top, and the
     * ones merged this week, dimmed below. Open issues come with the recently closed ones.
     */
    fun queries(segment: GithubSegment, chips: GithubChips): List<HomeQuery> = when (segment) {
        GithubSegment.Pulls -> pullQueries(chips)
        GithubSegment.Issues -> issueQueries(chips)
        GithubSegment.Checks -> listOf(HomeQuery(QueryRole.Open, base(GithubKindFilter.Pr, chips, GithubStateFilter.Open)))
    }

    fun pullQueries(chips: GithubChips): List<HomeQuery> =
        if (chips.prState == GithubStateFilter.Open) {
            val open = base(GithubKindFilter.Pr, chips, GithubStateFilter.Open)
            listOf(
                HomeQuery(QueryRole.Open, open),
                HomeQuery(QueryRole.Review, open.copy(reviewRequested = true)),
                HomeQuery(QueryRole.Recent, base(GithubKindFilter.Pr, chips, GithubStateFilter.Merged)),
            )
        } else {
            listOf(HomeQuery(QueryRole.Only, base(GithubKindFilter.Pr, chips, chips.prState)))
        }

    fun issueQueries(chips: GithubChips): List<HomeQuery> =
        if (chips.issueState == GithubStateFilter.Open) {
            listOf(
                HomeQuery(QueryRole.Open, base(GithubKindFilter.Issue, chips, GithubStateFilter.Open)),
                HomeQuery(QueryRole.Recent, base(GithubKindFilter.Issue, chips, GithubStateFilter.Closed)),
            )
        } else {
            listOf(HomeQuery(QueryRole.Only, base(GithubKindFilter.Issue, chips, chips.issueState)))
        }

    // ---- sections -------------------------------------------------------------------------

    /** Sections for [segment] from the loaded lists by role; null while a list it needs is missing. */
    fun sections(segment: GithubSegment, lists: Map<QueryRole, List<GithubListItem>>, nowMs: Long): List<GithubSectionUi>? {
        val open = lists[QueryRole.Open]
        return when (segment) {
            GithubSegment.Checks -> open?.let { checkSections(it, nowMs) }
            GithubSegment.Pulls, GithubSegment.Issues -> {
                lists[QueryRole.Only]?.let { only -> return listOf(GithubSectionUi(null, only.map { row(it, nowMs) })).filter { it.rows.isNotEmpty() } }
                if (open == null) return null
                val recent = lists[QueryRole.Recent].orEmpty().filter { within(it.updatedAt, nowMs, WEEK_MS) }
                if (segment == GithubSegment.Pulls) {
                    val review = lists[QueryRole.Review].orEmpty()
                    val reviewNumbers = review.map { it.number }.toSet()
                    listOf(
                        GithubSectionUi("Needs your review", review.map { row(it, nowMs) }),
                        GithubSectionUi("Open", open.filter { it.number !in reviewNumbers }.map { row(it, nowMs) }),
                        GithubSectionUi("Merged this week", recent.map { row(it, nowMs, dim = true) }),
                    )
                } else {
                    listOf(
                        GithubSectionUi(null, open.map { row(it, nowMs) }),
                        GithubSectionUi(null, recent.map { row(it, nowMs, dim = true) }),
                    )
                }.filter { it.rows.isNotEmpty() }
            }
        }
    }

    /** The Checks segment: every open PR with checks, failed first, then running, then passed. */
    private fun checkSections(open: List<GithubListItem>, nowMs: Long): List<GithubSectionUi> = listOf(
        "Failing" to GithubCheckRollup.Failure,
        "Running" to GithubCheckRollup.Pending,
        "Passed" to GithubCheckRollup.Success,
    ).map { (title, rollup) -> GithubSectionUi(title, open.filter { it.checks == rollup }.map { row(it, nowMs) }) }
        .filter { it.rows.isNotEmpty() }

    fun emptyText(segment: GithubSegment, chips: GithubChips): String = when {
        chips.narrowed -> "Nothing matches these filters."
        segment == GithubSegment.Checks -> "No open pull request has checks."
        segment == GithubSegment.Pulls -> "No pull requests here."
        else -> "No issues here."
    }

    fun row(item: GithubListItem, nowMs: Long, dim: Boolean = false): GithubRowUi {
        val age = shortAge(item.updatedAt, nowMs)
        val meta = buildList {
            add("#${item.number}")
            when {
                dim && item.state == GithubItemState.Merged -> {
                    add(item.author)
                    add("merged ${age.ifEmpty { "now" }}")
                }
                dim -> add("Closed ${agoWords(age)}")
                else -> {
                    add(item.author)
                    if (item.state == GithubItemState.Draft) add("Draft")
                    if (age.isNotEmpty()) add(age)
                }
            }
        }.filter { it.isNotBlank() }
        val checks = if (dim) null else item.checks?.let(::checksWord)
        val issue = item.kind == GithubItemKind.Issue
        val noun = if (issue) "Issue" else "Pull request"
        val glyph = glyphOf(item.kind, item.state)
        val a11y = buildList {
            add("$noun ${item.number}, ${item.title}")
            add(glyph.label.lowercase())
            add("by ${item.author}")
            checks?.let { add(it.text.lowercase()) }
            if (!dim) add(plural(item.commentCount, "comment"))
        }.joinToString(", ")
        return GithubRowUi(
            kind = item.kind,
            number = item.number,
            title = item.title,
            glyph = glyph,
            meta = meta,
            checks = checks,
            labels = if (issue && !dim) item.labels.take(3).map { it.name } else emptyList(),
            assignees = if (issue && !dim) item.assignees.take(2).map(::initials) else emptyList(),
            comments = item.commentCount,
            dim = dim,
            a11y = a11y,
        )
    }

    private fun checksWord(rollup: GithubCheckRollup) = when (rollup) {
        GithubCheckRollup.Success -> GithubChecksWord(ChecksTone.Passed, "Checks passed")
        GithubCheckRollup.Failure -> GithubChecksWord(ChecksTone.Failed, "Checks failed")
        GithubCheckRollup.Pending -> GithubChecksWord(ChecksTone.Running, "Checks running")
    }

    // ---- setup ----------------------------------------------------------------------------

    /** The setup card for a context that cannot list, or null when it can (`GithubStatusView.tsx:47-97`). */
    fun setup(auth: GithubAuth, notGithub: Boolean, computer: String): GithubSetupUi? = when {
        auth is GithubAuth.CliMissing -> GithubSetupUi(
            setup = GithubSetup.CliMissing,
            title = "GitHub CLI not installed",
            body = "Troupe reads issues and pull requests through the GitHub CLI (gh) on $computer. Install it from cli.github.com, then check again.",
        )
        auth is GithubAuth.SignedOut -> GithubSetupUi(
            setup = GithubSetup.SignedOut,
            title = "Sign in to GitHub on $computer",
            body = "Troupe uses the GitHub CLI login on $computer and never stores a token. Sign in once there, and every device sees this repo.",
            steps = listOf(
                "On $computer, open a terminal and run the command below.",
                "Copy the code it shows, then open `${auth.host.ifBlank { "github.com" }}/login/device` on this phone.",
                "Come back here. This screen checks again every 15 s.",
            ),
            command = auth.loginCommand.ifBlank { null },
        )
        notGithub -> GithubSetupUi(
            setup = GithubSetup.NotGithub,
            title = "This project isn't a GitHub repository",
            body = "Its git remote is missing or points to a host the GitHub CLI doesn't know.",
        )
        else -> null
    }

    /** A signed-in login that still needs a fix (`GithubStatusView.tsx:105-159`), as one line. */
    fun loginNotice(auth: GithubAuth): String? {
        if (auth !is GithubAuth.Connected) return null
        val parts = buildList {
            if (auth.missingScopes.isNotEmpty()) {
                val scopes = auth.missingScopes.joinToString(", ")
                add("Your login on ${auth.host} is missing the $scopes ${if (auth.missingScopes.size == 1) "scope" else "scopes"}.")
            }
            if (auth.tokenFromEnv) add("GH_TOKEN or GITHUB_TOKEN is set and overrides your gh login.")
            if (isNotEmpty() && auth.fixCommands.isNotEmpty()) add("Run on the computer: ${auth.fixCommands.joinToString(" && ")}")
        }
        return parts.joinToString(" ").ifEmpty { null }
    }

    /** A failed read in words; rate limits and timeouts get GitHub's own wording. */
    fun failure(failed: WorkspaceResult.Failed): String = when (failed.code) {
        GithubCodes.RATE_LIMITED -> "GitHub rate limit reached."
        GithubCodes.TIMEOUT -> "GitHub didn't answer in time. Try again."
        WorkspaceCodes.UNREACHABLE -> "The computer did not answer."
        else -> failed.message
    }

    fun footer(fetchedAt: String?, nowMs: Long): String? {
        val age = fetchedAt?.let { shortAge(it, nowMs) } ?: return null
        val updated = if (age.isEmpty() || age == "now") "Updated just now" else "Updated $age ago"
        return "$updated · pull down to refresh"
    }

    // ---- item -----------------------------------------------------------------------------

    fun header(detail: GithubItemDetail, nowMs: Long): GithubHeaderUi {
        val item = detail.item
        val glyph = glyphOf(item.kind, item.state, detail.stateReason)
        val label = if (item.kind == GithubItemKind.Issue && item.state != GithubItemState.Open) "Closed" else glyph.label
        return GithubHeaderUi(
            pill = GithubPillUi(glyph, label),
            byline = "${item.author} opened this ${agoWords(shortAge(detail.createdAt, nowMs))}",
            title = item.title,
            labels = item.labels.map { it.name },
            assignees = item.assignees.map(::initials),
        )
    }

    fun comments(comments: List<GithubComment>, nowMs: Long): List<GithubCommentUi> = comments.map {
        GithubCommentUi(it.id, it.author, initials(it.author), shortAge(it.createdAt, nowMs).let { a -> if (a == "now") "now" else a }, it.body)
    }

    fun changes(pr: GithubPull): GithubChangesUi? =
        if (pr.changedFiles == 0L && pr.additions == 0L && pr.deletions == 0L) null else GithubChangesUi(pr.changedFiles, pr.additions, pr.deletions)

    /** `3 passed, 1 running` from the checks when they are loaded, the list's rollup before. */
    fun checksRow(checks: GithubChecks?, rollup: GithubCheckRollup?): GithubChecksRowUi? {
        if (checks == null) {
            return rollup?.let {
                when (it) {
                    GithubCheckRollup.Success -> GithubChecksRowUi(CheckTone.Passed, "Passed")
                    GithubCheckRollup.Failure -> GithubChecksRowUi(CheckTone.Failed, "Failed")
                    GithubCheckRollup.Pending -> GithubChecksRowUi(CheckTone.Running, "Running")
                }
            }
        }
        if (checks.checks.isEmpty()) return null
        val counts = checks.checks.groupingBy { it.status }.eachCount()
        val summary = listOf(
            GithubCheckStatus.Failure to "failed",
            GithubCheckStatus.Success to "passed",
            GithubCheckStatus.Pending to "running",
            GithubCheckStatus.Cancelled to "cancelled",
            GithubCheckStatus.Skipped to "skipped",
            GithubCheckStatus.Neutral to "neutral",
        ).mapNotNull { (status, word) -> counts[status]?.let { "$it $word" } }.joinToString(", ")
        return GithubChecksRowUi(tone(checks.checks), summary)
    }

    private fun tone(checks: List<GithubCheck>): CheckTone = when {
        checks.any { it.status == GithubCheckStatus.Failure } -> CheckTone.Failed
        checks.any { it.status == GithubCheckStatus.Pending } -> CheckTone.Running
        else -> CheckTone.Passed
    }

    /** `mergeStateStatus` values GitHub merges at once; UNSTABLE merges with non-required checks not passing. */
    private val MERGEABLE_NOW = setOf("CLEAN", "HAS_HOOKS", "UNSTABLE")

    fun canMerge(pr: GithubPull): Boolean = pr.mergeStateStatus.uppercase() in MERGEABLE_NOW

    /** Why the PR does not merge cleanly yet (`GithubMergeControls.tsx:30-39`), naming the check when it can. */
    fun mergeReason(state: GithubItemState, pr: GithubPull, checks: GithubChecks?): String? {
        if (state == GithubItemState.Draft) return "Draft pull requests cannot be merged."
        val list = checks?.checks.orEmpty()
        val running = list.filter { it.status == GithubCheckStatus.Pending }
        val failed = list.filter { it.status == GithubCheckStatus.Failure }
        return when (val status = pr.mergeStateStatus.uppercase()) {
            "CLEAN", "HAS_HOOKS" -> null
            "UNSTABLE" -> when {
                failed.isNotEmpty() -> "${names(failed)} failed. Merge anyway, or fix it first."
                running.isNotEmpty() -> "${names(running)} ${if (running.size == 1) "is" else "are"} still running. Merge now, or let it merge itself when checks pass."
                else -> "Some checks are not passing."
            }
            "BLOCKED" -> "Merging is blocked by required reviews or checks."
            "BEHIND" -> "The branch is behind its base branch."
            "DIRTY" -> "The branch has conflicts with its base branch."
            "DRAFT" -> "Draft pull requests cannot be merged."
            "UNKNOWN", "" -> "GitHub is still checking whether this can merge."
            else -> "GitHub reports ${status.lowercase()}."
        }
    }

    private fun names(checks: List<GithubCheck>) = if (checks.size == 1) checks.first().name else "${checks.size} checks"

    fun methodLabel(method: GithubMergeMethod): String = when (method) {
        GithubMergeMethod.Merge -> "Merge"
        GithubMergeMethod.Squash -> "Squash and merge"
        GithubMergeMethod.Rebase -> "Rebase and merge"
    }

    fun mergeOptions(selected: GithubMergeMethod, base: String): List<GithubMergeOptionUi> = listOf(
        GithubMergeOptionUi(GithubMergeMethod.Squash, "Squash and merge", "The commits become one on $base", selected == GithubMergeMethod.Squash),
        GithubMergeOptionUi(GithubMergeMethod.Merge, "Create a merge commit", "Keeps the commits and adds a merge commit", selected == GithubMergeMethod.Merge),
        GithubMergeOptionUi(GithubMergeMethod.Rebase, "Rebase and merge", "Replays the commits on top of $base", selected == GithubMergeMethod.Rebase),
    )

    // ---- checks ---------------------------------------------------------------------------

    fun others(checks: List<GithubCheck>, expanded: Boolean): GithubOtherChecksUi? {
        val rest = checks.filter { it.status != GithubCheckStatus.Failure }
        if (rest.isEmpty()) return null
        val counts = rest.groupingBy { it.status }.eachCount()
        val summary = listOf(
            GithubCheckStatus.Success to "passed",
            GithubCheckStatus.Pending to "running",
            GithubCheckStatus.Cancelled to "cancelled",
            GithubCheckStatus.Skipped to "skipped",
            GithubCheckStatus.Neutral to "neutral",
        ).mapNotNull { (status, word) -> counts[status]?.let { "$it $word" } }.joinToString(", ")
        val shown = rest.take(3).joinToString(", ") { it.name }
        val names = if (rest.size > 3) "$shown +${rest.size - 3}" else shown
        return GithubOtherChecksUi(
            summary = summary,
            tone = if (rest.any { it.status == GithubCheckStatus.Pending }) CheckTone.Running else CheckTone.Passed,
            names = names,
            rows = rest.map { GithubCheckRowUi(it.name, word(it.status), toneOf(it.status)) },
            expanded = expanded,
        )
    }

    private fun word(status: GithubCheckStatus) = when (status) {
        GithubCheckStatus.Success -> "Passed"
        GithubCheckStatus.Failure -> "Failed"
        GithubCheckStatus.Pending -> "Running"
        GithubCheckStatus.Skipped -> "Skipped"
        GithubCheckStatus.Neutral -> "Neutral"
        GithubCheckStatus.Cancelled -> "Cancelled"
    }

    private fun toneOf(status: GithubCheckStatus) = when (status) {
        GithubCheckStatus.Success, GithubCheckStatus.Neutral -> CheckTone.Passed
        GithubCheckStatus.Failure -> CheckTone.Failed
        GithubCheckStatus.Pending -> CheckTone.Running
        GithubCheckStatus.Skipped, GithubCheckStatus.Cancelled -> CheckTone.Skipped
    }

    private val TIMESTAMP = Regex("""^\d{4}-\d{2}-\d{2}T[\d:.]+Z\s?""")
    private val FAILED_COUNT = Regex("""\b\d+ failed\b""")

    /** A log tail as lines with their ink; an Actions timestamp prefix is dropped. */
    fun logLines(log: GithubCheckLog): List<GithubLogLine> =
        log.tail.trimEnd('\n').lines().map { raw ->
            val text = raw.replace(TIMESTAMP, "").trimEnd()
            val lead = text.trimStart()
            val tone = when {
                lead.startsWith("✓") || lead.startsWith("✔") -> LogTone.Passed
                lead.startsWith("✘") || lead.startsWith("✗") || lead.startsWith("×") -> LogTone.FailedLine
                lead.contains("error", ignoreCase = true) || FAILED_COUNT.containsMatchIn(lead) -> LogTone.Error
                lead.startsWith("Running ") -> LogTone.Muted
                else -> LogTone.Plain
            }
            GithubLogLine(text, tone)
        }

    // ---- words ----------------------------------------------------------------------------

    /** `4m`, `1h`, `2d`; `now` under a minute; empty for an unreadable time. */
    fun shortAge(iso: String, nowMs: Long): String {
        val then = parse(iso) ?: return ""
        val d = Duration.between(then, Instant.ofEpochMilli(nowMs)).coerceAtLeast(Duration.ZERO)
        return when {
            d.toMinutes() < 1 -> "now"
            d.toHours() < 1 -> "${d.toMinutes()}m"
            d.toDays() < 1 -> "${d.toHours()}h"
            d.toDays() < 30 -> "${d.toDays()}d"
            d.toDays() < 365 -> "${d.toDays() / 30}mo"
            else -> "${d.toDays() / 365}y"
        }
    }

    private fun agoWords(age: String) = when (age) {
        "", "now" -> "just now"
        else -> "$age ago"
    }

    private fun within(iso: String, nowMs: Long, windowMs: Long): Boolean {
        val then = parse(iso) ?: return false
        return nowMs - then.toEpochMilli() <= windowMs
    }

    private fun parse(iso: String): Instant? = runCatching { OffsetDateTime.parse(iso).toInstant() }.getOrNull()

    fun initials(login: String): String = login.filter { it.isLetterOrDigit() }.take(2).uppercase()

    private fun plural(n: Long, noun: String) = if (n == 1L) "1 $noun" else "$n ${noun}s"
}
