package dev.usetroupe.android.feature.chat.github

import dev.usetroupe.android.core.data.github.GithubGlyph
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.data.github.GithubMergeMethod
import dev.usetroupe.android.core.design.ToastMessage

/** A check's result as a word: a dot for passed and failed, a muted spinner while running, never amber. */
enum class CheckTone { Passed, Failed, Running, Skipped }

/** The solid state pill, as on github.com (docs/design/status.md "GitHub items"). */
data class GithubPillUi(val glyph: GithubGlyph, val label: String)

/**
 * The top of a PR or issue: the solid state pill and `gn opened this 4m ago`, the title, then the
 * labels and assignees row (labels as neutral badges, assignees as initials).
 */
data class GithubHeaderUi(
    val pill: GithubPillUi,
    val byline: String,
    val title: String,
    val labels: List<String> = emptyList(),
    val assignees: List<String> = emptyList(),
)

data class GithubCommentUi(
    val id: String,
    val author: String,
    val initials: String,
    val age: String,
    /** GitHub Markdown, drawn with the chat's renderer. */
    val body: String,
)

/** `4 files changed  +13 −1`: no chevron, since no route lists a PR's files. */
data class GithubChangesUi(val files: Long, val added: Long, val removed: Long)

/** The Status card's Checks row: `3 passed, 1 running`. Opens the checks screen. */
data class GithubChecksRowUi(val tone: CheckTone?, val summary: String)

/** The big merge button and the auto-merge switch under it. */
data class GithubMergeUi(
    val method: GithubMergeMethod,
    /** `Squash and merge`. */
    val label: String,
    val enabled: Boolean,
    val autoMerge: Boolean,
    val autoMergeEnabled: Boolean,
    val busy: Boolean = false,
)

data class GithubPrUi(
    val header: GithubHeaderUi,
    val headRef: String,
    val baseRef: String,
    val changes: GithubChangesUi?,
    val checks: GithubChecksRowUi?,
    /** Why merging is not clean yet, in words; null when it is. */
    val mergeReason: String?,
    /** Null for a merged, closed or draft PR. */
    val merge: GithubMergeUi?,
    val body: String,
    val comments: List<GithubCommentUi>,
)

data class GithubIssueUi(
    val header: GithubHeaderUi,
    val body: String,
    val comments: List<GithubCommentUi>,
    /** `Close issue` or `Reopen issue`. */
    val stateAction: String,
    val stateBusy: Boolean = false,
)

sealed interface GithubItemBody {
    data object Loading : GithubItemBody

    /** Without [retry] nothing on this phone helps: the computer is away. */
    data class Failed(val message: String, val retry: Boolean = true) : GithubItemBody

    data class Pr(val pr: GithubPrUi) : GithubItemBody

    data class Issue(val issue: GithubIssueUi) : GithubItemBody
}

data class GithubMergeOptionUi(val method: GithubMergeMethod, val title: String, val detail: String, val selected: Boolean)

/** The cog's sheet (`g-merge`): the method rows, and the button that repeats the method and merges. */
data class GithubMergeSheetUi(
    /** `Merge #128 into main`. */
    val title: String,
    val options: List<GithubMergeOptionUi>,
    val button: String,
    val enabled: Boolean,
    val busy: Boolean = false,
)

data class GithubComposerUi(val draft: String = "", val sending: Boolean = false, val error: String? = null)

/** A hand-off to an agent: a new chat in the project with the item as an editable prompt. */
enum class GithubHandOff(val title: String, val hint: String) {
    StartWorking("Start working", "A new chat with the issue as an editable prompt"),
    Ask("Ask", "A new chat that asks about this, with the item as an editable prompt"),
    Review("Review", "A new chat that reviews this pull request"),
    FixChecks("Fix the failing checks", "A new chat with the failed job's log"),
}

/** A PR (`g-pr`) or an issue (`g-issue`). */
data class GithubItemUiState(
    val kind: GithubItemKind,
    val number: Long,
    /** `Pull request #128` / `Issue #131`. */
    val title: String,
    /** `gn/troupe-web`. */
    val repo: String? = null,
    val body: GithubItemBody = GithubItemBody.Loading,
    val refreshing: Boolean = false,
    /** Why nothing here can be changed now, in words: the computer is away, or it lets this phone only look. */
    val blocked: String? = null,
    /** A new chat can start on the computer. */
    val canHandOff: Boolean = true,
    val mergeSheet: GithubMergeSheetUi? = null,
    val composer: GithubComposerUi? = null,
    /** The Hand to an agent sheet: what each hand-off does, in words. */
    val handOffs: List<GithubHandOff>? = null,
    val toast: ToastMessage? = null,
)

sealed interface GithubItemEvent {
    data object Back : GithubItemEvent

    data object Refresh : GithubItemEvent

    data object OpenChecks : GithubItemEvent

    data class MergeSheet(val open: Boolean) : GithubItemEvent

    data class PickMethod(val method: GithubMergeMethod) : GithubItemEvent

    data object Merge : GithubItemEvent

    data class AutoMerge(val on: Boolean) : GithubItemEvent

    data class Composer(val open: Boolean) : GithubItemEvent

    data class Draft(val text: String) : GithubItemEvent

    data object SendComment : GithubItemEvent

    /** Close as completed, or reopen. */
    data object ToggleState : GithubItemEvent

    data object CloseNotPlanned : GithubItemEvent

    data object Undo : GithubItemEvent

    data object DismissToast : GithubItemEvent

    data class HandOffSheet(val open: Boolean) : GithubItemEvent

    data class HandOff(val handOff: GithubHandOff) : GithubItemEvent

    data object OpenOnGithub : GithubItemEvent

    data object CopyLink : GithubItemEvent
}

/** A log line's ink: passed, muted, the failing line on the removed-line wash, error text. */
enum class LogTone { Plain, Passed, Muted, FailedLine, Error }

data class GithubLogLine(val text: String, val tone: LogTone)

sealed interface GithubLogUi {
    /** The check is not an Actions job: no log to read. */
    data object None : GithubLogUi

    data object Loading : GithubLogUi

    data class Failed(val message: String) : GithubLogUi

    data class Ready(val lines: List<GithubLogLine>, val truncated: Boolean) : GithubLogUi
}

data class GithubFailedCheckUi(
    val name: String,
    /** `CI`. */
    val workflow: String?,
    val log: GithubLogUi,
    val url: String?,
    val copied: Boolean = false,
)

data class GithubCheckRowUi(val name: String, val word: String, val tone: CheckTone)

/** The checks that did not fail, folded into one row (`3 passed · lint, unit, build`). */
data class GithubOtherChecksUi(val summary: String, val tone: CheckTone, val names: String, val rows: List<GithubCheckRowUi>, val expanded: Boolean)

sealed interface GithubChecksBody {
    data object Loading : GithubChecksBody

    data class Failed(val message: String, val retry: Boolean = true) : GithubChecksBody

    /** [empty]: `This pull request has no checks.` */
    data class Ready(val failed: List<GithubFailedCheckUi>, val others: GithubOtherChecksUi?, val empty: String? = null) : GithubChecksBody
}

/**
 * A PR's checks. With one failed job the header names it (`e2e (chromium)`, `Failed · CI · #128`);
 * otherwise it reads `Checks`. Hand to an agent opens a new chat with the failed log.
 */
data class GithubChecksUiState(
    val number: Long,
    val title: String,
    val subtitle: String?,
    val subtitleTone: CheckTone? = null,
    val body: GithubChecksBody = GithubChecksBody.Loading,
    val refreshing: Boolean = false,
    /** The first failed check's page on GitHub, for the bar's external link. */
    val url: String? = null,
    /** Something failed and a new chat can start on the computer. */
    val canHandOff: Boolean = false,
    /** The computer is not there: these checks are what the phone read last. */
    val away: String? = null,
)

sealed interface GithubChecksEvent {
    data object Back : GithubChecksEvent

    data object Refresh : GithubChecksEvent

    data object ToggleOthers : GithubChecksEvent

    data class CopyLog(val name: String) : GithubChecksEvent

    data object AskToFix : GithubChecksEvent

    data class OpenUrl(val url: String) : GithubChecksEvent
}
