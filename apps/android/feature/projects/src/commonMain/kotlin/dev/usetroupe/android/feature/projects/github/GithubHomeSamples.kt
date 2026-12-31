package dev.usetroupe.android.feature.projects.github

import dev.usetroupe.android.core.data.github.GithubItemKind

/** The mockup's lists, and the tab's other states, for screenshots. */
object GithubHomeSamples {
    private const val REPO = "octo/troupe-web"
    private const val AWAY = "This is what the phone read before Studio went offline."

    private fun pr(number: Long, title: String, time: String, checks: ChecksTone? = null, words: String? = null, old: Boolean = false) =
        GithubRowUi(GithubItemKind.Pr, number, title, words, checks, time, old)

    private fun issue(number: Long, title: String, time: String, words: String? = null, old: Boolean = false) =
        GithubRowUi(GithubItemKind.Issue, number, title, words, null, time, old)

    private val filters = GithubFiltersUi(
        state = GithubFilterUi(
            "Open",
            listOf("Open", "Draft", "Merged", "Closed", "All states").map { GithubPick(it, it, selected = it == "Open") },
        ),
        assignee = GithubFilterUi("Anyone", listOf("Anyone", "Assigned to me", "Unassigned").map { GithubPick(it, it, selected = it == "Anyone") }),
        labels = GithubFilterUi("Any", listOf("bug", "docs", "flaky", "idea").map { GithubPick(it, it, selected = false) }),
    )

    private val base = GithubHomeUiState(repo = REPO, listing = true, filters = filters)

    private val dark = pr(512, "Add dark mode to settings", "now", ChecksTone.Running)
    private val move = pr(509, "Move uploads to object storage", "2h", ChecksTone.Passed)
    private val rate = pr(507, "Rate limit the upload route", "5h", ChecksTone.Failed)

    fun pulls(): GithubHomeUiState = base.copy(
        body = GithubHomeBody.Items(
            listOf(
                GithubSectionUi(null, listOf(dark, move, rate, pr(498, "Bump the test runner", "Tue", words = "Draft"))),
                GithubSectionUi("Merged", listOf(pr(482, "Upgrade to React 20", "Yesterday", old = true), pr(477, "Swap the icon set", "Mon", old = true))),
            ),
        ),
    )

    fun issues(): GithubHomeUiState = base.copy(
        segment = GithubSegment.Issues,
        body = GithubHomeBody.Items(
            listOf(
                GithubSectionUi(
                    null,
                    listOf(
                        issue(514, "Footer jumps on small screens", "3h", "bug"),
                        issue(503, "Let people pick a date format", "Mon", "idea"),
                        issue(495, "Login test fails once a day", "12 Dec", "bug, flaky"),
                    ),
                ),
                GithubSectionUi("Closed", listOf(issue(488, "Upload button stays off", "Yesterday", old = true))),
            ),
        ),
    )

    fun checks(): GithubHomeUiState = base.copy(
        segment = GithubSegment.Checks,
        filters = filters.copy(state = null),
        body = GithubHomeBody.Items(listOf(GithubSectionUi(null, listOf(rate, dark, move)))),
    )

    /** Everything a row can say, with words that never stop, under a filter. */
    fun crowded(): GithubHomeUiState = base.copy(
        filterLine = "Assigned to me, flaky, bug",
        body = GithubHomeBody.Items(
            listOf(
                GithubSectionUi(
                    null,
                    listOf(
                        pr(12504, "Keep the last line of every terminal next to its name while the program goes on writing", "Yesterday", ChecksTone.Failed, "Review asked, Draft"),
                        pr(12498, "Rename", "12 Dec", ChecksTone.Passed, "Review asked"),
                    ),
                ),
            ),
        ),
    )

    fun away(): GithubHomeUiState = pulls().copy(away = AWAY)

    fun searching(): GithubHomeUiState = pulls().copy(searchOpen = true, search = "upload")

    fun loading(): GithubHomeUiState = base.copy(body = GithubHomeBody.Loading)

    fun stale(): GithubHomeUiState = pulls().copy(notice = "GitHub rate limit reached. This one is from 4m ago.")

    fun allStates(): GithubHomeUiState = base.copy(
        filterLine = "All states",
        body = GithubHomeBody.Items(
            listOf(
                GithubSectionUi(
                    null,
                    listOf(
                        rate,
                        pr(498, "Bump the test runner", "Tue", words = "Draft"),
                        pr(482, "Upgrade to React 20", "Yesterday", words = "Merged", old = true),
                        pr(471, "Try another bundler", "12 Dec", words = "Closed", old = true),
                    ),
                ),
            ),
        ),
    )

    /** Signed out, on a phone that cannot type on the computer. */
    fun signInCommand(): GithubHomeUiState = GithubHomeUiState(
        body = GithubHomeBody.Note(
            "Nobody is signed in to GitHub on Studio, and this phone can only look. Run this command there:",
            GithubHelp.CopyCommand,
            command = "gh auth login --hostname github.com",
        ),
    )

    /** A tab with nothing to list: [text] and the button for it. */
    fun note(text: String, help: GithubHelp? = null, listing: Boolean = false): GithubHomeUiState =
        if (listing) base.copy(body = GithubHomeBody.Note(text, help)) else GithubHomeUiState(body = GithubHomeBody.Note(text, help))
}
