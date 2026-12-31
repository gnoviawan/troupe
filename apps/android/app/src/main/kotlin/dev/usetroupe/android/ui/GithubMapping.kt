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
import dev.usetroupe.android.core.data.github.GithubRepoMeta
import dev.usetroupe.android.core.data.github.GithubStateFilter
import dev.usetroupe.android.core.data.github.glyphOf
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.isTooOld
import dev.usetroupe.android.core.model.platform.Locale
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
import dev.usetroupe.android.feature.projects.github.GithubFilterUi
import dev.usetroupe.android.feature.projects.github.GithubFiltersUi
import dev.usetroupe.android.feature.projects.github.GithubHelp
import dev.usetroupe.android.feature.projects.github.GithubHomeBody
import dev.usetroupe.android.feature.projects.github.GithubPick
import dev.usetroupe.android.feature.projects.github.GithubRowUi
import dev.usetroupe.android.feature.projects.github.GithubSectionUi
import dev.usetroupe.android.feature.projects.github.GithubSegment
import dev.usetroupe.android.feature.projects.shell.rowTime
import kotlin.time.Duration
import kotlin.time.Instant
import kotlinx.datetime.TimeZone
import kotlinx.datetime.toJavaZoneId

/** The filter chips, kept per tab visit: PR and issue states apart, the rest shared. */
internal data class GithubChips(
    val prState: GithubStateFilter = GithubStateFilter.Open,
    val issueState: GithubStateFilter = GithubStateFilter.Open,
    val assignee: GithubAssignee = GithubAssignee.Anyone,
    val labels: Set<String> = emptySet(),
    val search: String = "",
)

/** What a list request is for on Home. */
internal enum class QueryRole { Open, Review, Recent, Only }

internal data class HomeQuery(val role: QueryRole, val filter: GithubListFilter)

/**
 * Home's lists, their sections and rows, as pure functions of the host's answers. Copy follows the
 * web client (`src/renderer/components/github/`) where it has words for the same thing.
 */
internal object GithubMapping {
    const val READ_ONLY = "This computer lets this phone read GitHub but not change it."
    private const val TOO_OLD = "The version of Troupe on this computer is too old for this."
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

    private fun pullQueries(chips: GithubChips): List<HomeQuery> =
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

    private fun issueQueries(chips: GithubChips): List<HomeQuery> =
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
    fun sections(segment: GithubSegment, lists: Map<QueryRole, List<GithubListItem>>, time: (String) -> String, nowMs: Long): List<GithubSectionUi>? {
        lists[QueryRole.Only]?.let { only -> return listOf(GithubSectionUi(null, only.map { row(it, time, old = isOver(it), sayOver = true) })).filter { it.rows.isNotEmpty() } }
        val open = lists[QueryRole.Open] ?: return null
        val recent = lists[QueryRole.Recent].orEmpty().filter { within(it.updatedAt, nowMs, WEEK_MS) }.map { row(it, time, old = true) }
        return when (segment) {
            GithubSegment.Checks -> {
                val order = listOf(GithubCheckRollup.Failure, GithubCheckRollup.Pending, GithubCheckRollup.Success)
                listOf(GithubSectionUi(null, open.filter { it.checks in order }.sortedBy { order.indexOf(it.checks) }.map { row(it, time) }))
            }
            GithubSegment.Pulls -> {
                val asked = lists[QueryRole.Review].orEmpty()
                val numbers = asked.map { it.number }.toSet()
                val rows = asked.map { row(it, time, asked = true) } + open.filter { it.number !in numbers }.map { row(it, time) }
                listOf(GithubSectionUi(null, rows), GithubSectionUi("Merged", recent))
            }
            GithubSegment.Issues -> listOf(GithubSectionUi(null, open.map { row(it, time) }), GithubSectionUi("Closed", recent))
        }.filter { it.rows.isNotEmpty() }
    }

    private fun isOver(item: GithubListItem) = item.state == GithubItemState.Merged || item.state == GithubItemState.Closed

    /** [old] steps back. With [sayOver] no label over the row says that it is merged or closed, so the row does. */
    fun row(item: GithubListItem, time: (String) -> String, old: Boolean = false, asked: Boolean = false, sayOver: Boolean = false): GithubRowUi {
        val state = when (item.state) {
            GithubItemState.Merged -> "Merged"
            GithubItemState.Closed -> "Closed"
            GithubItemState.Draft -> "Draft"
            GithubItemState.Open -> null
        }
        val labels = if (item.kind == GithubItemKind.Issue) item.labels.map { oneLine(it.name) } else emptyList()
        val words = if (old && !sayOver) emptyList() else listOfNotNull("Review asked".takeIf { asked }, state) + labels
        return GithubRowUi(
            kind = item.kind,
            number = item.number,
            title = oneLine(item.title),
            words = words.joinToString(", ").ifBlank { null },
            checks = when (item.checks.takeUnless { old }) {
                GithubCheckRollup.Success -> ChecksTone.Passed
                GithubCheckRollup.Failure -> ChecksTone.Failed
                GithubCheckRollup.Pending -> ChecksTone.Running
                null -> null
            },
            time = time(item.updatedAt),
            old = old,
        )
    }

    /** Nothing to list: why, and what helps. */
    fun empty(segment: GithubSegment, chips: GithubChips): GithubHomeBody.Note = when {
        chips.search.isNotBlank() -> GithubHomeBody.Note("Nothing matches this search.", GithubHelp.ClearFilters)
        filterLine(segment, chips) != null -> GithubHomeBody.Note("Nothing matches these filters.", GithubHelp.ClearFilters)
        segment == GithubSegment.Checks -> GithubHomeBody.Note("No open pull request has checks.", GithubHelp.OpenOnGithub)
        segment == GithubSegment.Pulls -> GithubHomeBody.Note("No pull request is open in this project.", GithubHelp.OpenOnGithub)
        else -> GithubHomeBody.Note("No issue is open in this project.", GithubHelp.OpenOnGithub)
    }

    // ---- filters --------------------------------------------------------------------------

    private fun stateOptions(segment: GithubSegment): List<Pair<GithubStateFilter, String>> = when (segment) {
        GithubSegment.Issues -> listOf(GithubStateFilter.Open to "Open", GithubStateFilter.Closed to "Closed", GithubStateFilter.All to "All states")
        else -> listOf(
            GithubStateFilter.Open to "Open",
            GithubStateFilter.Draft to "Draft",
            GithubStateFilter.Merged to "Merged",
            GithubStateFilter.Closed to "Closed",
            GithubStateFilter.All to "All states",
        )
    }

    private val ASSIGNEES = listOf("anyone" to "Anyone", "me" to "Assigned to me", "unassigned" to "Unassigned")

    private fun assigneeWord(assignee: GithubAssignee) = when (assignee) {
        GithubAssignee.Anyone -> "Anyone"
        GithubAssignee.Me -> "Assigned to me"
        GithubAssignee.Unassigned -> "Unassigned"
        is GithubAssignee.User -> assignee.login
    }

    private fun state(segment: GithubSegment, chips: GithubChips): GithubStateFilter? = when (segment) {
        GithubSegment.Pulls -> chips.prState
        GithubSegment.Issues -> chips.issueState
        GithubSegment.Checks -> null
    }

    fun filters(segment: GithubSegment, chips: GithubChips, meta: GithubRepoMeta?, metaError: String?): GithubFiltersUi {
        val assignee = assigneeWord(chips.assignee)
        return GithubFiltersUi(
            state = state(segment, chips)?.let { current ->
                val options = stateOptions(segment).map { (state, label) -> GithubPick(state.wire, label, state == current) }
                GithubFilterUi(options.firstOrNull { it.selected }?.label ?: "Open", options)
            },
            assignee = GithubFilterUi(assignee, ASSIGNEES.map { (id, label) -> GithubPick(id, label, label == assignee) }),
            labels = GithubFilterUi(
                value = if (chips.labels.isEmpty()) "Any" else chips.labels.sorted().joinToString(", ", transform = ::oneLine),
                options = meta?.labels.orEmpty().map { GithubPick(it.name, oneLine(it.name), it.name in chips.labels) },
                loading = meta == null && metaError == null,
                error = metaError,
            ),
        )
    }

    /** What narrows the list, in one line; null for everything that is open. */
    fun filterLine(segment: GithubSegment, chips: GithubChips): String? = buildList {
        state(segment, chips)?.takeIf { it != GithubStateFilter.Open }?.let { state -> add(stateOptions(segment).first { it.first == state }.second) }
        if (chips.assignee != GithubAssignee.Anyone) add(assigneeWord(chips.assignee).replaceFirstChar { if (isEmpty()) it else it.lowercaseChar() })
        addAll(chips.labels.sorted().map { oneLine(it) })
    }.joinToString(", ").ifEmpty { null }

    // ---- setup ----------------------------------------------------------------------------

    /**
     * Why this computer cannot list, or null when it can. The sign-in is a command on the computer, so a
     * phone that may type there gets a terminal with it, and one that only looks gets the command to copy.
     */
    fun setup(auth: GithubAuth, notGithub: Boolean, computer: String, canType: Boolean): GithubHomeBody.Note? = when {
        auth is GithubAuth.CliMissing ->
            GithubHomeBody.Note("${computer.replaceFirstChar(Char::uppercaseChar)} needs the GitHub command line tool, gh, for this tab.", GithubHelp.HowToInstall)
        auth is GithubAuth.SignedOut && canType ->
            GithubHomeBody.Note("Sign in to GitHub on $computer to see its pull requests and issues here.", GithubHelp.SignIn)
        auth is GithubAuth.SignedOut ->
            GithubHomeBody.Note(
                "Nobody is signed in to GitHub on $computer, and this phone can only look. Run this command there:",
                GithubHelp.CopyCommand,
                command = signInCommand(auth),
            )
        notGithub -> GithubHomeBody.Note("This project is not on GitHub.", GithubHelp.OtherProject)
        else -> null
    }

    fun failed(failed: WorkspaceResult.Failed, computer: String): GithubHomeBody.Note =
        if (failed.isTooOld()) {
            GithubHomeBody.Note("The version of Troupe on $computer is too old for this tab.")
        } else {
            GithubHomeBody.Note(failure(failed), GithubHelp.TryAgain)
        }

    fun signInCommand(auth: GithubAuth?): String = (auth as? GithubAuth.SignedOut)?.loginCommand?.ifBlank { null } ?: "gh auth login"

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
        else -> if (failed.isTooOld()) TOO_OLD else oneLine(failed.message)
    }

    /** A write nobody answered may have arrived, and a second one would then be there twice. */
    fun commentFailure(failed: WorkspaceResult.Failed): String =
        if (isUnanswered(failed)) {
            "No answer came back. Look at the comments before you send it again."
        } else {
            "GitHub did not take the comment: ${failure(failed)}"
        }

    /** The same for a merge, a close and a reopen. [refused] starts the sentence when there was an answer. */
    fun writeFailure(failed: WorkspaceResult.Failed, refused: String): String =
        if (isUnanswered(failed)) {
            "No answer came back. It may have gone through, so look at the page before you try again."
        } else {
            "$refused: ${failure(failed)}"
        }

    fun isUnanswered(failed: WorkspaceResult.Failed): Boolean =
        failed.code == WorkspaceCodes.UNREACHABLE || failed.code == GithubCodes.TIMEOUT

    /** The computer has no GitHub for this project any more, though it had when it was asked first. */
    fun isWithoutGithub(failed: WorkspaceResult.Failed): Boolean =
        failed.code == GithubCodes.UNAUTHENTICATED || failed.code == GithubCodes.CLI_MISSING || failed.code == GithubCodes.NOT_GITHUB_REPO

    /** Under the header after a refresh that failed, with the old list still there. */
    fun stale(failed: WorkspaceResult.Failed, fetchedAt: String, nowMs: Long): String {
        val age = shortAge(fetchedAt, nowMs)
        val lead = if (failed.code == GithubCodes.RATE_LIMITED) "GitHub rate limit reached." else "The list could not be read again."
        return "$lead This one is from ${agoWords(age)}."
    }

    /** The time of a row, as every list of the app writes it. */
    fun time(iso: String, nowMs: Long, zone: TimeZone, locale: Locale): String =
        parse(iso)?.let { rowTime(it.toEpochMilliseconds(), nowMs, zone.toJavaZoneId(), locale) }.orEmpty()

    // ---- item -----------------------------------------------------------------------------

    fun header(detail: GithubItemDetail, nowMs: Long): GithubHeaderUi {
        val item = detail.item
        val glyph = glyphOf(item.kind, item.state, detail.stateReason)
        val label = if (item.kind == GithubItemKind.Issue && item.state != GithubItemState.Open) "Closed" else glyph.label
        return GithubHeaderUi(
            pill = GithubPillUi(glyph, label),
            byline = "${oneLine(item.author)} opened this ${agoWords(shortAge(detail.createdAt, nowMs))}",
            title = oneLine(item.title, longest = 400),
            labels = item.labels.map { oneLine(it.name) },
            assignees = item.assignees.map(::initials),
        )
    }

    fun comments(comments: List<GithubComment>, nowMs: Long): List<GithubCommentUi> = comments.map {
        GithubCommentUi(it.id, oneLine(it.author), initials(it.author), shortAge(it.createdAt, nowMs).let { a -> if (a == "now") "now" else a }, it.body)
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

    /** `mergeStateStatus` values the host merges at once (`src-tauri/src/github/service.rs:744`). */
    private val MERGEABLE_NOW = setOf("CLEAN", "HAS_HOOKS")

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
                failed.isNotEmpty() -> "${names(failed)} failed. Fix it before merging."
                running.isNotEmpty() -> "${names(running)} ${if (running.size == 1) "is" else "are"} still running. Turn on auto-merge to merge when checks pass."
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
        val d = (Instant.fromEpochMilliseconds(nowMs) - then).coerceAtLeast(Duration.ZERO)
        return when {
            d.inWholeMinutes < 1 -> "now"
            d.inWholeHours < 1 -> "${d.inWholeMinutes}m"
            d.inWholeDays < 1 -> "${d.inWholeHours}h"
            d.inWholeDays < 30 -> "${d.inWholeDays}d"
            d.inWholeDays < 365 -> "${d.inWholeDays / 30}mo"
            else -> "${d.inWholeDays / 365}y"
        }
    }

    private fun agoWords(age: String) = when (age) {
        "", "now" -> "just now"
        else -> "$age ago"
    }

    private fun within(iso: String, nowMs: Long, windowMs: Long): Boolean {
        val then = parse(iso) ?: return false
        return nowMs - then.toEpochMilliseconds() <= windowMs
    }

    private fun parse(iso: String): Instant? = runCatching { Instant.parse(iso) }.getOrNull()

    fun initials(login: String): String = login.filter { it.isLetterOrDigit() }.take(2).uppercase()
}
