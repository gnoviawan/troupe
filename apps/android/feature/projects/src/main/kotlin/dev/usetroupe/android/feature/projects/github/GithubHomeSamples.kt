package dev.usetroupe.android.feature.projects.github

import dev.usetroupe.android.core.data.github.GithubGlyph
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.feature.projects.shell.ProjectColor
import dev.usetroupe.android.feature.projects.shell.ProjectEntry

/** GitHub tab states matching the approved mockup frames (`g-home`, `g-issues`, `g-signin`), for screenshots and previews. */
object GithubHomeSamples {
    val project = ProjectEntry(id = "p-web", name = "troupe-web", color = ProjectColor.Blue, isCurrent = true)

    private const val REPO = "gn/troupe-web"

    private val filters = GithubFiltersUi(
        state = GithubChipUi("Open", active = true),
        assignee = GithubChipUi("Mine", active = false),
        label = GithubChipUi("Label", active = false),
    )

    private val base = GithubHomeUiState(
        repo = REPO,
        pullCount = 3,
        issueCount = 2,
        filters = filters,
        footer = "Updated just now · pull down to refresh",
    )

    private val pr125 = GithubRowUi(
        kind = GithubItemKind.Pr,
        number = 125,
        title = "Rate limit the upload route",
        glyph = GithubGlyph.PrOpen,
        meta = listOf("#125", "dana", "1h"),
        checks = GithubChecksWord(ChecksTone.Passed, "Checks passed"),
        comments = 2,
        a11y = "Pull request 125, Rate limit the upload route, by dana, 1 hour ago, checks passed, 2 comments",
    )

    private val pr128 = GithubRowUi(
        kind = GithubItemKind.Pr,
        number = 128,
        title = "Fix the flaky login test",
        glyph = GithubGlyph.PrOpen,
        meta = listOf("#128", "by Claude Code", "4m"),
        checks = GithubChecksWord(ChecksTone.Running, "Checks running · 3 of 4 passed"),
        comments = 1,
        a11y = "Pull request 128, Fix the flaky login test, by Claude Code, 4 minutes ago, checks running, 3 of 4 passed, 1 comment",
    )

    private val pr127 = GithubRowUi(
        kind = GithubItemKind.Pr,
        number = 127,
        title = "Add dark mode to settings",
        glyph = GithubGlyph.PrDraft,
        meta = listOf("#127", "by Claude Code", "Draft", "1d"),
        comments = 0,
        a11y = "Draft pull request 127, Add dark mode to settings, by Claude Code, 1 day ago, no comments",
    )

    private val pr126 = GithubRowUi(
        kind = GithubItemKind.Pr,
        number = 126,
        title = "Write the release notes",
        glyph = GithubGlyph.PrMerged,
        meta = listOf("#126", "by Gemini CLI", "merged 6:40"),
        dim = true,
        a11y = "Merged pull request 126, Write the release notes, by Gemini CLI, merged at 6:40",
    )

    private val issue131 = GithubRowUi(
        kind = GithubItemKind.Issue,
        number = 131,
        title = "Login test fails one run in five",
        glyph = GithubGlyph.IssueOpen,
        meta = listOf("#131", "gn", "2d"),
        labels = listOf("bug"),
        assignees = listOf("GN"),
        comments = 3,
        a11y = "Issue 131, Login test fails one run in five, by gn, 2 days ago, label bug, assigned to gn, 3 comments",
    )

    private val issue129 = GithubRowUi(
        kind = GithubItemKind.Issue,
        number = 129,
        title = "Dark mode for settings",
        glyph = GithubGlyph.IssueOpen,
        meta = listOf("#129", "dana", "5d"),
        labels = listOf("enhancement", "ui"),
        assignees = listOf("GN", "DK"),
        comments = 1,
        a11y = "Issue 129, Dark mode for settings, by dana, 5 days ago, labels enhancement and ui, assigned to gn and dana, 1 comment",
    )

    private val issue120 = GithubRowUi(
        kind = GithubItemKind.Issue,
        number = 120,
        title = "Upload button stays disabled",
        glyph = GithubGlyph.IssueDone,
        meta = listOf("#120", "Closed 3d ago"),
        dim = true,
        a11y = "Closed issue 120, Upload button stays disabled, closed 3 days ago",
    )

    fun prs(): GithubHomeUiState = base.copy(
        body = GithubHomeBody.Items(
            sections = listOf(
                GithubSectionUi("Needs your review", listOf(pr125)),
                GithubSectionUi("Open", listOf(pr128, pr127)),
                GithubSectionUi("Merged this week", listOf(pr126)),
            ),
        ),
    )

    fun issues(): GithubHomeUiState = base.copy(
        segment = GithubSegment.Issues,
        body = GithubHomeBody.Items(
            sections = listOf(
                GithubSectionUi(null, listOf(issue131, issue129)),
                GithubSectionUi(null, listOf(issue120)),
            ),
        ),
    )

    fun checks(): GithubHomeUiState = base.copy(
        segment = GithubSegment.Checks,
        body = GithubHomeBody.Items(
            sections = listOf(
                GithubSectionUi(
                    "Failed",
                    listOf(
                        pr128.copy(
                            checks = GithubChecksWord(ChecksTone.Failed, "1 failed · e2e (chromium)"),
                            a11y = "Pull request 128, Fix the flaky login test, 1 check failed, e2e chromium",
                        ),
                    ),
                ),
                GithubSectionUi(
                    "Running",
                    listOf(
                        pr127.copy(
                            checks = GithubChecksWord(ChecksTone.Running, "Checks running · 2 of 4 passed"),
                            a11y = "Draft pull request 127, Add dark mode to settings, checks running, 2 of 4 passed",
                        ),
                    ),
                ),
                GithubSectionUi("Passed", listOf(pr125)),
            ),
        ),
    )

    fun filterSheet(): GithubHomeUiState = prs().copy(
        sheet = GithubFilterSheet.PickOne(
            kind = GithubFilterKind.State,
            title = "State",
            options = listOf(
                GithubPick("open", "Open", selected = true),
                GithubPick("closed", "Closed", selected = false),
                GithubPick("merged", "Merged", selected = false),
                GithubPick("draft", "Draft", selected = false),
                GithubPick("all", "All", selected = false),
            ),
        ),
    )

    fun labelsSheet(): GithubHomeUiState = issues().copy(
        sheet = GithubFilterSheet.Labels(
            options = listOf(
                GithubPick("bug", "bug", selected = true),
                GithubPick("enhancement", "enhancement", selected = false),
                GithubPick("ui", "ui", selected = true),
                GithubPick("docs", "docs", selected = false),
            ),
            loading = false,
            error = null,
        ),
    )

    fun signedOut(): GithubHomeUiState = GithubHomeUiState(
        repo = REPO,
        signedOut = true,
        body = GithubHomeBody.Setup(
            GithubSetupUi(
                setup = GithubSetup.SignedOut,
                title = "Sign in to GitHub on Studio",
                body = "Troupe uses the GitHub CLI login on Studio and never stores a token. Sign in once there, and every device sees this repo.",
                steps = listOf(
                    "On Studio, open a terminal and run the command below.",
                    "Copy the code it shows, then open `github.com/login/device` on this phone.",
                    "Come back here. This screen checks again every 15 s.",
                ),
                command = "gh auth login --hostname github.com --web",
            ),
        ),
    )

    fun cliMissing(): GithubHomeUiState = GithubHomeUiState(
        repo = REPO,
        body = GithubHomeBody.Setup(
            GithubSetupUi(
                setup = GithubSetup.CliMissing,
                title = "GitHub CLI not installed",
                body = "Troupe reads issues and pull requests through the GitHub CLI (gh) on Studio. Install it from cli.github.com, then check again.",
            ),
        ),
    )

    fun notGithub(): GithubHomeUiState = GithubHomeUiState(
        body = GithubHomeBody.Setup(
            GithubSetupUi(
                setup = GithubSetup.NotGithub,
                title = "This project isn't a GitHub repository",
                body = "Its git remote is missing or points to a host the GitHub CLI doesn't know.",
            ),
        ),
    )

    fun loading(): GithubHomeUiState = base.copy(body = GithubHomeBody.Loading, footer = null)

    fun empty(): GithubHomeUiState = base.copy(
        pullCount = 0,
        body = GithubHomeBody.Items(sections = emptyList(), empty = "No open pull requests."),
    )

    fun failed(): GithubHomeUiState = base.copy(
        footer = null,
        body = GithubHomeBody.Failed("GitHub did not answer in time. Check that Studio is online and try again."),
    )
}
