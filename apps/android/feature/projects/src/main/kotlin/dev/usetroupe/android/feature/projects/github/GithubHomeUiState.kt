package dev.usetroupe.android.feature.projects.github

import dev.usetroupe.android.core.data.github.GithubGlyph
import dev.usetroupe.android.core.data.github.GithubItemKind

/** The GitHub tab root's segments (mockups `g-home`, `g-issues`). */
enum class GithubSegment(val label: String) {
    Pulls("Pull requests"),
    Issues("Issues"),
    Checks("Checks"),
}

/** A checks word on a row: a dot or check for a result, a muted spinner while running, never amber. */
enum class ChecksTone { Passed, Failed, Running }

data class GithubChecksWord(val tone: ChecksTone, val text: String)

/**
 * One PR or issue row (`.g-it`): the state glyph, the title on up to two lines, `#n · author · age`,
 * a checks word, label badges, assignee initials and the comment count. A [dim] row (merged this
 * week, recently closed) shows a chevron instead of the count.
 */
data class GithubRowUi(
    val kind: GithubItemKind,
    val number: Long,
    val title: String,
    val glyph: GithubGlyph,
    /** `#128`, `gn`, `4m`: joined with dimmed dots. */
    val meta: List<String>,
    val checks: GithubChecksWord? = null,
    val labels: List<String> = emptyList(),
    /** Two-letter initials, at most two. */
    val assignees: List<String> = emptyList(),
    val comments: Long = 0,
    val dim: Boolean = false,
    /** What TalkBack reads for the whole row. */
    val a11y: String,
) {
    val key: String get() = "${kind.wire}-$number"
}

/** A titled group of rows in one card (`Needs your review`, `Open`, `Merged this week`). */
data class GithubSectionUi(val title: String?, val rows: List<GithubRowUi>)

data class GithubChipUi(val label: String, val active: Boolean)

/** `Open ▾ · Mine ▾ · Label ▾`. */
data class GithubFiltersUi(val state: GithubChipUi, val assignee: GithubChipUi, val label: GithubChipUi)

enum class GithubFilterKind { State, Assignee, Label }

/** One row of a pick-one sheet: the picked row has the 10% fill, never a tick. */
data class GithubPick(val id: String, val label: String, val selected: Boolean)

/** A filter chip's sheet. Labels is the one multi-select, so it shows ticks. */
sealed interface GithubFilterSheet {
    val kind: GithubFilterKind

    data class PickOne(override val kind: GithubFilterKind, val title: String, val options: List<GithubPick>) : GithubFilterSheet

    data class Labels(val options: List<GithubPick>, val loading: Boolean, val error: String?) : GithubFilterSheet {
        override val kind: GithubFilterKind get() = GithubFilterKind.Label
    }
}

/** Why the tab cannot list yet, each with the host's own words (`GithubStatusView.tsx:47-97`). */
enum class GithubSetup { SignedOut, CliMissing, NotGithub }

/**
 * The setup card (`g-signin`). [steps] mark inline code with backticks (`` `github.com/login/device` ``).
 * [command] is the host's `loginCommand`, shown with Copy. [checking] spins Check again.
 */
data class GithubSetupUi(
    val setup: GithubSetup,
    val title: String,
    val body: String,
    val steps: List<String> = emptyList(),
    val command: String? = null,
    val checking: Boolean = false,
    val copied: Boolean = false,
)

sealed interface GithubHomeBody {
    data object Loading : GithubHomeBody

    /** No project picked, or the project has no folder on the computer. */
    data object NoProject : GithubHomeBody

    data class Failed(val message: String) : GithubHomeBody

    data class Setup(val card: GithubSetupUi) : GithubHomeBody

    /** [empty] replaces the sections when nothing matches. */
    data class Items(val sections: List<GithubSectionUi>, val empty: String? = null) : GithubHomeBody
}

/**
 * The GitHub tab root: project chip, search and ⋯, the large title over the repo line, the
 * `Pull requests | Issues | Checks` segment with counts, the filter chips and the rows.
 */
data class GithubHomeUiState(
    val body: GithubHomeBody = GithubHomeBody.Loading,
    /** `gn/troupe-web`; null until the repo is known. */
    val repo: String? = null,
    /** `· Not signed in` after the repo line, with a muted dot. */
    val signedOut: Boolean = false,
    val segment: GithubSegment = GithubSegment.Pulls,
    val pullCount: Int? = null,
    val issueCount: Int? = null,
    /** Signed in on a GitHub repo: the segments and search show. False for setup and no project. */
    val listing: Boolean = false,
    /** The filter chips; null on the Checks segment and whenever [listing] is false. */
    val filters: GithubFiltersUi? = null,
    val refreshing: Boolean = false,
    /** `Updated just now · pull down to refresh`. */
    val footer: String? = null,
    /** A muted line under the chips: a stale list after a failed refresh, a missing scope. */
    val notice: String? = null,
    val sheet: GithubFilterSheet? = null,
    val searchOpen: Boolean = false,
    val search: String = "",
)

sealed interface GithubHomeEvent {
    data object OpenProjects : GithubHomeEvent

    data class Segment(val segment: GithubSegment) : GithubHomeEvent

    /** Pull to refresh, ⋯ Refresh, Retry. */
    data object Refresh : GithubHomeEvent

    data class OpenSheet(val kind: GithubFilterKind) : GithubHomeEvent

    data object CloseSheet : GithubHomeEvent

    /** A pick-one row; the sheet closes. */
    data class Pick(val kind: GithubFilterKind, val id: String) : GithubHomeEvent

    /** A label row in the multi-select sheet; the sheet stays open. */
    data class ToggleLabel(val name: String) : GithubHomeEvent

    data object ClearLabels : GithubHomeEvent

    data class Open(val row: GithubRowUi) : GithubHomeEvent

    data object CheckAgain : GithubHomeEvent

    data class CopyCommand(val command: String) : GithubHomeEvent

    data object OpenOnGithub : GithubHomeEvent

    data class SearchOpen(val open: Boolean) : GithubHomeEvent

    data class Search(val query: String) : GithubHomeEvent
}
