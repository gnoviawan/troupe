package dev.usetroupe.android.feature.projects.github

import dev.usetroupe.android.core.data.github.GithubItemKind

/** The GitHub tab's three lists. */
enum class GithubSegment(val label: String) {
    Pulls("Pull requests"),
    Issues("Issues"),
    Checks("Checks"),
}

/** How a pull request's checks stand, in the words of its row. The list has no more than this about them. */
enum class ChecksTone(val words: String) {
    Passed("Checks passed"),
    Failed("Checks failed"),
    Running("Checks running"),
}

/** One pull request or issue. Its words are safe to show as they are: one line, no direction characters. */
data class GithubRowUi(
    val kind: GithubItemKind,
    val number: Long,
    val title: String,
    /** "Review asked", "Draft", an issue's labels. The words of [checks] follow, but for a failure, which comes first. */
    val words: String? = null,
    val checks: ChecksTone? = null,
    /** "5m", "Mon". */
    val time: String,
    /** Merged or closed: it steps back. */
    val old: Boolean = false,
) {
    val key: String get() = "${kind.wire}-$number"
}

/** Rows under a label ("Merged"); the open ones come first, without one. */
data class GithubSectionUi(val title: String?, val rows: List<GithubRowUi>)

/** One choice on a filter page. */
data class GithubPick(val id: String, val label: String, val selected: Boolean)

enum class GithubFilterKind(val title: String) { State("State"), Assignee("Assignee"), Label("Labels") }

/** A filter behind the dots: what it is set to, and what it can be. */
data class GithubFilterUi(val value: String, val options: List<GithubPick>, val loading: Boolean = false, val error: String? = null)

/** What the dots sheet narrows the lists by. [state] is null where a list has only one. */
data class GithubFiltersUi(val state: GithubFilterUi?, val assignee: GithubFilterUi, val labels: GithubFilterUi)

/** The one thing that helps where there is nothing to list. */
enum class GithubHelp(val label: String) {
    ChooseProject("Choose a project"),
    OtherProject("Choose another project"),
    SignIn("Sign in"),
    HowToInstall("How to install"),
    CopyCommand("Copy command"),
    TryAgain("Try again"),
    ClearFilters("Clear filters"),
    OpenOnGithub("Open on GitHub"),
}

sealed interface GithubHomeBody {
    data object Loading : GithubHomeBody

    /** Nothing to list: one sentence and at most one button. [command] is what to run on the computer, over a button that copies it. */
    data class Note(val text: String, val help: GithubHelp? = null, val command: String? = null) : GithubHomeBody

    data class Items(val sections: List<GithubSectionUi>) : GithubHomeBody
}

/** The GitHub tab under its header. */
data class GithubHomeUiState(
    val body: GithubHomeBody = GithubHomeBody.Loading,
    /** `gn/troupe-web`; null until the repository is known. */
    val repo: String? = null,
    val segment: GithubSegment = GithubSegment.Pulls,
    /** Signed in on a GitHub project: the segment, search and filters show. */
    val listing: Boolean = false,
    /** The computer cannot list yet; the login is checked again while this shows. */
    val setup: Boolean = false,
    val filters: GithubFiltersUi? = null,
    /** What narrows the list, over it: "Merged, assigned to me". */
    val filterLine: String? = null,
    val refreshing: Boolean = false,
    /** Over the list: an old list after a failed refresh, a login that misses a right. */
    val notice: String? = null,
    /** The computer is not there: the lists are what the phone read last, and this sentence says so. */
    val away: String? = null,
    val searchOpen: Boolean = false,
    val search: String = "",
)

sealed interface GithubHomeEvent {
    data object OpenProjects : GithubHomeEvent

    data class Segment(val segment: GithubSegment) : GithubHomeEvent

    data object Refresh : GithubHomeEvent

    /** The labels page opened: read them. */
    data object LoadLabels : GithubHomeEvent

    data class Pick(val kind: GithubFilterKind, val id: String) : GithubHomeEvent

    data class ToggleLabel(val name: String) : GithubHomeEvent

    data object ClearFilters : GithubHomeEvent

    data class Open(val row: GithubRowUi) : GithubHomeEvent

    data class Help(val help: GithubHelp) : GithubHomeEvent

    data object OpenOnGithub : GithubHomeEvent

    data class SearchOpen(val open: Boolean) : GithubHomeEvent

    data class Search(val query: String) : GithubHomeEvent
}
