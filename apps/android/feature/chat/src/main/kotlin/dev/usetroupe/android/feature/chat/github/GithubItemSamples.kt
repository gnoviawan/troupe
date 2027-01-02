package dev.usetroupe.android.feature.chat.github

import dev.usetroupe.android.core.data.github.GithubGlyph
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.data.github.GithubMergeMethod
import dev.usetroupe.android.core.design.ToastMessage

/** PR, issue and checks states matching the mockup screens (`g-pr`, `g-merge`, `g-issue`, `g-checks`), for previews and screenshots. */
object GithubItemSamples {
    private const val REPO = "gn/troupe-web"

    private val prDetail = GithubPrUi(
        header = GithubHeaderUi(
            pill = GithubPillUi(GithubGlyph.PrOpen, "Open"),
            byline = "gn opened this 4m ago",
            title = "Fix the flaky login test",
            labels = listOf("bug"),
            assignees = listOf("GN"),
        ),
        headRef = "fix-login",
        baseRef = "main",
        changes = GithubChangesUi(files = 4, added = 13, removed = 1),
        checks = GithubChecksRowUi(CheckTone.Running, "3 passed, 1 running"),
        mergeReason = "e2e (chromium) is still running. Turn on auto-merge to merge when checks pass.",
        merge = GithubMergeUi(
            method = GithubMergeMethod.Squash,
            label = "Squash and merge",
            enabled = false,
            autoMerge = false,
            autoMergeEnabled = true,
        ),
        body = "The test waited 500 ms for the redirect. It now waits for the session cookie with `waitForSession()`.",
        comments = listOf(
            GithubCommentUi(
                id = "c-1",
                author = "dana",
                initials = "DK",
                age = "2m",
                body = "Nice. Does `waitForSession()` time out on its own, or should the test keep a ceiling?",
            ),
        ),
    )

    val pr = GithubItemUiState(
        kind = GithubItemKind.Pr,
        number = 128,
        title = "Pull request #128",
        repo = REPO,
        body = GithubItemBody.Pr(prDetail),
    )

    /** The merge sheet over #128 once its checks pass: the host merges only a clean PR. */
    val prMergeSheet = pr.copy(
        body = GithubItemBody.Pr(
            prDetail.copy(
                checks = GithubChecksRowUi(CheckTone.Passed, "4 passed"),
                mergeReason = null,
                merge = prDetail.merge?.copy(enabled = true),
            ),
        ),
        mergeSheet = GithubMergeSheetUi(
            title = "Merge #128 into main",
            options = listOf(
                GithubMergeOptionUi(GithubMergeMethod.Squash, "Squash and merge", "The commits become one on main", selected = true),
                GithubMergeOptionUi(GithubMergeMethod.Merge, "Create a merge commit", "Keeps the commits and adds a merge commit", selected = false),
                GithubMergeOptionUi(GithubMergeMethod.Rebase, "Rebase and merge", "Replays the commits on top of main", selected = false),
            ),
            button = "Squash and merge",
            enabled = true,
        ),
    )

    val prReadOnly = pr.copy(blocked = "This computer lets this phone read GitHub but not change it.")

    private val issueDetail = GithubIssueUi(
        header = GithubHeaderUi(
            pill = GithubPillUi(GithubGlyph.IssueOpen, "Open"),
            byline = "gn opened this 2d ago",
            title = "Login test fails one run in five",
            labels = listOf("bug"),
            assignees = listOf("GN"),
        ),
        body = "The e2e login test fails about one run in five on CI. It always passes on my machine.\n\nSteps: run `bun run test:e2e login` ten times.",
        comments = listOf(
            GithubCommentUi(
                id = "c-2",
                author = "dana",
                initials = "DK",
                age = "1d",
                body = "Seen it twice on CI today. Always the redirect step.",
            ),
        ),
        stateAction = "Close issue",
    )

    val issue = GithubItemUiState(
        kind = GithubItemKind.Issue,
        number = 131,
        title = "Issue #131",
        repo = REPO,
        body = GithubItemBody.Issue(issueDetail),
    )

    val issueComposer = issue.copy(composer = GithubComposerUi(draft = "I can reproduce it with `--repeat-each 10`. Looking now."))

    val issueHandOff = issue.copy(handOffs = listOf(GithubHandOff.StartWorking, GithubHandOff.Ask))

    private const val AWAY = "This is what the phone read before Studio went offline."

    val issueAway = issue.copy(blocked = AWAY, canHandOff = false)

    val issueClosed = issue.copy(
        body = GithubItemBody.Issue(issueDetail.copy(header = issueDetail.header.copy(pill = GithubPillUi(GithubGlyph.IssueDone, "Closed")), stateAction = "Reopen issue")),
        toast = ToastMessage(id = 1, text = "Issue closed", action = "Undo"),
    )

    val issueRefused = issueComposer.copy(
        composer = issueComposer.composer?.copy(error = "No answer came back. Look at the comments before you send it again."),
    )

    val itemLoading = GithubItemUiState(kind = GithubItemKind.Pr, number = 128, title = "Pull request #128", repo = REPO)

    val itemFailed = itemLoading.copy(
        body = GithubItemBody.Failed("GitHub did not answer in time. Check that Studio is online and try again."),
    )

    private val e2eLog = listOf(
        GithubLogLine("Running 42 tests using 4 workers", LogTone.Muted),
        GithubLogLine("✓ settings › saves theme (812ms)", LogTone.Passed),
        GithubLogLine("✓ upload › rejects big files (1.1s)", LogTone.Passed),
        GithubLogLine("✓ upload › shows progress (2.3s)", LogTone.Passed),
        GithubLogLine("✘ login › redirects after sign-in (5.0s)", LogTone.FailedLine),
        GithubLogLine("  Error: expect(page).toHaveURL()", LogTone.Error),
        GithubLogLine("  Expected: /dashboard/", LogTone.Plain),
        GithubLogLine("  Received: \"http://localhost:4173/login\"", LogTone.Plain),
        GithubLogLine("    at login.spec.ts:24:16", LogTone.Plain),
        GithubLogLine("1 failed, 41 passed (38.4s)", LogTone.Plain),
        GithubLogLine("error: \"test:e2e\" exited with code 1", LogTone.Error),
    )

    private const val JOB_URL = "https://github.com/gn/troupe-web/actions/runs/7741/job/2210"

    val checks = GithubChecksUiState(
        number = 128,
        title = "e2e (chromium)",
        subtitle = "Failed · CI · #128",
        subtitleTone = CheckTone.Failed,
        url = JOB_URL,
        canHandOff = true,
        body = GithubChecksBody.Ready(
            failed = listOf(
                GithubFailedCheckUi(
                    name = "e2e (chromium)",
                    workflow = "CI",
                    log = GithubLogUi.Ready(e2eLog, truncated = true),
                    url = JOB_URL,
                ),
            ),
            others = GithubOtherChecksUi(
                summary = "3 passed",
                tone = CheckTone.Passed,
                names = "lint, unit, build",
                rows = listOf(
                    GithubCheckRowUi("lint", "Passed", CheckTone.Passed),
                    GithubCheckRowUi("unit", "Passed", CheckTone.Passed),
                    GithubCheckRowUi("build", "Passed", CheckTone.Passed),
                ),
                expanded = false,
            ),
        ),
    )

    val checksOthersExpanded = checks.copy(
        body = (checks.body as GithubChecksBody.Ready).let { ready ->
            ready.copy(others = ready.others?.copy(expanded = true))
        },
    )

    val checksLoading = GithubChecksUiState(number = 128, title = "Checks", subtitle = "#128")
}
