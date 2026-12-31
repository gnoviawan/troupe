package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.github.GithubAssignee
import dev.usetroupe.android.core.data.github.GithubAuth
import dev.usetroupe.android.core.data.github.GithubCheckRollup
import dev.usetroupe.android.core.data.github.GithubCheckStatus
import dev.usetroupe.android.core.data.github.GithubCloseReason
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.data.github.GithubListFilter
import dev.usetroupe.android.core.data.github.GithubMergeAction
import dev.usetroupe.android.core.data.github.GithubMergeMethod
import dev.usetroupe.android.core.data.github.GithubRepo
import dev.usetroupe.android.core.data.github.GithubStateAction
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.fakes.FakeGithubApi
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.chat.github.CheckTone
import dev.usetroupe.android.feature.chat.github.GithubChecksBody
import dev.usetroupe.android.feature.chat.github.GithubChecksEvent
import dev.usetroupe.android.feature.chat.github.GithubChecksUiState
import dev.usetroupe.android.feature.chat.github.GithubHandOff
import dev.usetroupe.android.feature.chat.github.GithubItemBody
import dev.usetroupe.android.feature.chat.github.GithubItemEvent
import dev.usetroupe.android.feature.chat.github.GithubLogUi
import dev.usetroupe.android.feature.chat.github.LogTone
import dev.usetroupe.android.feature.projects.github.ChecksTone
import dev.usetroupe.android.feature.projects.github.GithubFilterKind
import dev.usetroupe.android.feature.projects.github.GithubHelp
import dev.usetroupe.android.feature.projects.github.GithubHomeBody
import dev.usetroupe.android.feature.projects.github.GithubHomeEvent
import dev.usetroupe.android.feature.projects.github.GithubRowUi
import dev.usetroupe.android.feature.projects.github.GithubSectionUi
import dev.usetroupe.android.feature.projects.github.GithubSegment
import dev.usetroupe.android.session.LinkState
import java.util.Locale
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.datetime.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class GithubViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private class Harness(val vm: GithubViewModel, val gh: FakeGithubApi, val sessions: FakeSessions, val navs: MutableList<GithubNav>)

    private fun TestScope.harness(link: LinkState = LinkState.Connected(write = true), gh: FakeGithubApi = FakeGithubApi()): Harness {
        val sessions = FakeSessions(FakeWorkspace(github = gh), link)
        val vm = GithubViewModel(sessions, computerName = { "Studio" }, clock = { Fixtures.NOW }, zone = TimeZone.UTC, locale = Locale.UK)
        val navs = mutableListOf<GithubNav>()
        backgroundScope.launch { vm.state.collect {} }
        backgroundScope.launch { vm.nav.collect { navs += it } }
        vm.open()
        return Harness(vm, gh, sessions, navs)
    }

    private fun <T> TestScope.watch(flow: Flow<T>): () -> T {
        var last: T? = null
        backgroundScope.launch { flow.collect { last = it } }
        return { checkNotNull(last) }
    }

    private fun Harness.sections(): List<GithubSectionUi> = (vm.state.value.body as GithubHomeBody.Items).sections

    private fun Harness.numbers(): List<Long> = sections().flatMap { s -> s.rows.map { it.number } }

    private fun Harness.go(link: LinkState) = sessions.setLink(link)

    @Test
    fun aPullRequestSaysItsStateInWordsAndTheAskedReviewComesFirst() = runTest(main.dispatcher) {
        val h = harness()
        assertEquals("gn/troupe-web", h.vm.state.value.repo)
        val (open, merged) = h.sections()
        assertNull(open.title)
        assertEquals("Merged", merged.title)
        assertEquals(
            listOf(
                GithubRowUi(GithubItemKind.Pr, 125, "Rate limit the upload route", "Review asked", ChecksTone.Passed, "1h"),
                GithubRowUi(GithubItemKind.Pr, 128, "Fix the flaky login test", null, ChecksTone.Running, "4m"),
                GithubRowUi(GithubItemKind.Pr, 127, "Add dark mode to settings", "Draft", null, "Yesterday"),
            ),
            open.rows,
        )
        assertEquals(listOf(GithubRowUi(GithubItemKind.Pr, 126, "Write the release notes", null, null, "Mon", old = true)), merged.rows)
    }

    @Test
    fun anIssueSaysItsLabelsAndTheClosedOnesStepBack() = runTest(main.dispatcher) {
        val h = harness()
        h.vm.onEvent(GithubHomeEvent.Segment(GithubSegment.Issues))
        val (open, closed) = h.sections()
        assertEquals(listOf(131L to "bug", 129L to "enhancement, ui"), open.rows.map { it.number to it.words })
        assertEquals("Closed", closed.title)
        assertEquals(GithubRowUi(GithubItemKind.Issue, 120, "Upload button stays disabled", null, null, "Sun", old = true), closed.rows.single())
    }

    @Test
    fun theChecksSegmentHasTheFailedOnesFirstAndOpensTheChecksScreen() = runTest(main.dispatcher) {
        val gh = FakeGithubApi()
        gh.items[1] = gh.items[1].copy(checks = GithubCheckRollup.Failure)
        val h = harness(gh = gh)
        h.vm.onEvent(GithubHomeEvent.Segment(GithubSegment.Checks))
        assertNull(h.vm.state.value.filters?.state)
        assertTrue(h.vm.state.value.listing)
        val rows = h.sections().single().rows
        assertEquals(listOf(125L to "Checks failed", 128L to "Checks running"), rows.map { it.number to it.checks?.words })
        h.vm.onEvent(GithubHomeEvent.Open(rows.first()))
        assertEquals(GithubNav.OpenChecks(125), h.navs.last())
    }

    @Test
    fun aTitleCannotTurnTheRowAround() = runTest(main.dispatcher) {
        val gh = FakeGithubApi()
        gh.items[0] = gh.items[0].copy(title = "Fix \u202Egnp.exe\u0007 the\nlogin")
        val h = harness(gh = gh)
        assertEquals("Fix gnp.exe the login", h.sections().first().rows.first { it.number == 128L }.title)
    }

    @Test
    fun theFiltersBehindTheDotsNarrowTheListAndOneLineSaysSo() = runTest(main.dispatcher) {
        val h = harness()
        assertNull(h.vm.state.value.filterLine)
        assertEquals("Anyone", h.vm.state.value.filters?.assignee?.value)
        h.vm.onEvent(GithubHomeEvent.Pick(GithubFilterKind.Assignee, "me"))
        assertEquals("Assigned to me", h.vm.state.value.filterLine)
        assertEquals(GithubAssignee.Me, h.gh.filters.last().assignee)
        assertEquals(listOf(128L), h.numbers())

        h.vm.onEvent(GithubHomeEvent.Pick(GithubFilterKind.State, "merged"))
        assertEquals("Merged, assigned to me", h.vm.state.value.filterLine)
        assertEquals(GithubHomeBody.Note("Nothing matches these filters.", GithubHelp.ClearFilters), h.vm.state.value.body)

        h.vm.onEvent(GithubHomeEvent.Help(GithubHelp.ClearFilters))
        assertNull(h.vm.state.value.filterLine)
        assertEquals(listOf(125L, 128L, 127L, 126L), h.numbers())
    }

    @Test
    fun theLabelPageReadsTheRepositoryLabelsAndTogglesSeveral() = runTest(main.dispatcher) {
        val h = harness()
        h.vm.onEvent(GithubHomeEvent.Segment(GithubSegment.Issues))
        h.vm.onEvent(GithubHomeEvent.LoadLabels)
        assertEquals(listOf("bug", "enhancement", "ui"), h.vm.state.value.filters?.labels?.options?.map { it.label })
        h.vm.onEvent(GithubHomeEvent.ToggleLabel("ui"))
        h.vm.onEvent(GithubHomeEvent.ToggleLabel("bug"))
        assertEquals("bug, ui", h.vm.state.value.filterLine)
        assertEquals(listOf(131L, 129L), h.numbers())
        h.vm.onEvent(GithubHomeEvent.ToggleLabel("bug"))
        assertEquals(listOf(129L), h.numbers())
    }

    @Test
    fun aWordInTheSearchIsOneQuestionToGithub() = runTest(main.dispatcher) {
        val h = harness()
        h.gh.filters.clear()
        h.vm.onEvent(GithubHomeEvent.SearchOpen(true))
        "login".indices.forEach { i ->
            h.vm.onEvent(GithubHomeEvent.Search("login".take(i + 1)))
            advanceTimeBy(50)
        }
        assertEquals("login", h.vm.state.value.search)
        assertEquals(emptyList<GithubListFilter>(), h.gh.filters)

        advanceTimeBy(400)
        assertEquals(setOf("login"), h.gh.filters.map { it.search }.toSet())
        assertEquals(listOf(128L), h.numbers())

        h.vm.onEvent(GithubHomeEvent.Search("nothing like this"))
        advanceTimeBy(400)
        assertEquals(GithubHomeBody.Note("Nothing matches this search.", GithubHelp.ClearFilters), h.vm.state.value.body)

        h.vm.onEvent(GithubHomeEvent.SearchOpen(false))
        runCurrent()
        assertEquals("", h.vm.state.value.search)
        assertEquals(4, h.numbers().size)
    }

    @Test
    fun aSignedOutComputerOffersATerminalToSignInAndIsReadAgain() = runTest(main.dispatcher) {
        val gh = FakeGithubApi().apply { auth = GithubAuth.SignedOut("github.com", "gh auth login --hostname github.com --web") }
        val h = harness(gh = gh)
        assertEquals(GithubHomeBody.Note("Sign in to GitHub on Studio to see its pull requests and issues here.", GithubHelp.SignIn), h.vm.state.value.body)
        assertTrue(h.vm.state.value.setup)
        assertFalse(h.vm.state.value.listing)
        assertFalse(gh.calls.contains("items"))

        h.vm.onEvent(GithubHomeEvent.Help(GithubHelp.SignIn))
        assertEquals(GithubNav.SignIn("gh auth login --hostname github.com --web"), h.navs.last())

        gh.auth = GithubAuth.Connected("github.com", "gn", emptyList(), emptyList(), tokenFromEnv = false)
        h.vm.poll()
        assertTrue(h.vm.state.value.body is GithubHomeBody.Items)
        assertTrue(h.vm.state.value.listing)
    }

    @Test
    fun aMissingToolAndAnotherKindOfProjectSaySoWithOneButton() = runTest(main.dispatcher) {
        val missing = harness(gh = FakeGithubApi().apply { auth = GithubAuth.CliMissing })
        assertEquals(
            GithubHomeBody.Note("Studio needs the GitHub command line tool, gh, for this tab.", GithubHelp.HowToInstall),
            missing.vm.state.value.body,
        )
        val other = harness(gh = FakeGithubApi().apply { resolution = GithubRepo.NotGithub })
        assertEquals(GithubHomeBody.Note("This project is not on GitHub.", GithubHelp.OtherProject), other.vm.state.value.body)
    }

    @Test
    fun aComputerOlderThanTheAppSaysSoAndOffersNothingThatCannotHelp() = runTest(main.dispatcher) {
        val tooOld = GithubHomeBody.Note("The version of Troupe on Studio is too old for this tab.")
        listOf("not_implemented", "HTTP_INVOKE_ROUTE_REFUSED").forEach { code ->
            assertEquals(tooOld, harness(gh = FakeGithubApi().apply { failContext = code }).vm.state.value.body)
        }
    }

    @Test
    fun aRateLimitedRefreshKeepsTheListAndSaysWhy() = runTest(main.dispatcher) {
        val gh = FakeGithubApi()
        val h = harness(gh = gh)
        gh.failLists = "GH_RATE_LIMITED"
        h.vm.onEvent(GithubHomeEvent.Refresh)
        assertEquals(4, h.numbers().size)
        assertEquals("GitHub rate limit reached. This one is from just now.", h.vm.state.value.notice)
    }

    @Test
    fun awayWhatWasReadStaysAndNothingCanBeChanged() = runTest(main.dispatcher) {
        val h = harness()
        val issue = watch(h.vm.item(GithubItemKind.Issue, 131))
        h.go(LinkState.Offline)

        val away = "This is what the phone read before Studio went offline."
        assertEquals(away, h.vm.state.value.away)
        assertEquals(4, h.numbers().size)
        assertEquals(away, issue().blocked)
        assertFalse(issue().canHandOff)
        assertTrue(issue().body is GithubItemBody.Issue)

        val unread = watch(h.vm.item(GithubItemKind.Issue, 129))
        h.go(LinkState.Connected(write = true))
        assertNull(h.vm.state.value.away)
        assertNull(issue().blocked)
        assertTrue(unread().body is GithubItemBody.Issue)
    }

    @Test
    fun awayBeforeAnythingWasReadOneSentenceSaysSoAndTheListComesWithTheComputer() = runTest(main.dispatcher) {
        val h = harness(link = LinkState.Offline, gh = FakeGithubApi().apply { failContext = "UNREACHABLE" })
        assertEquals(GithubHomeBody.Note("Pull requests and issues show here once Studio is connected."), h.vm.state.value.body)

        h.gh.failContext = null
        h.go(LinkState.Connected(write = true))
        assertEquals(4, h.numbers().size)
    }

    @Test
    fun aRowOpensItsPrOrIssue() = runTest(main.dispatcher) {
        val h = harness()
        h.vm.onEvent(GithubHomeEvent.Open(h.sections().first().rows[1]))
        assertEquals(GithubNav.OpenItem(GithubItemKind.Pr, 128), h.navs.last())
    }

    @Test
    fun aPrShowsItsChecksAndWhyMergingIsNotCleanYet() = runTest(main.dispatcher) {
        val h = harness()
        val pr = watch(h.vm.item(GithubItemKind.Pr, 128))
        val body = (pr().body as GithubItemBody.Pr).pr
        assertEquals("Open", body.header.pill.label)
        assertEquals("gn opened this 4m ago", body.header.byline)
        assertEquals("fix-login", body.headRef)
        assertEquals("3 passed, 1 running", body.checks?.summary)
        assertEquals(CheckTone.Running, body.checks?.tone)
        assertEquals("e2e (chromium) is still running. Turn on auto-merge to merge when checks pass.", body.mergeReason)
        assertEquals("Squash and merge", body.merge?.label)
        assertFalse(body.merge!!.enabled)
        assertTrue(body.merge!!.autoMergeEnabled)
        assertEquals(1, body.comments.size)
    }

    @Test
    fun theMergeSheetPicksAMethodAndMerges() = runTest(main.dispatcher) {
        val h = harness(gh = FakeGithubApi().apply { mergeState = "CLEAN" })
        val pr = watch(h.vm.item(GithubItemKind.Pr, 128))
        h.vm.onItem(GithubItemKind.Pr, 128, GithubItemEvent.MergeSheet(true))
        val sheet = checkNotNull(pr().mergeSheet)
        assertEquals("Merge #128 into main", sheet.title)
        assertTrue(sheet.options.single { it.method == GithubMergeMethod.Squash }.selected)
        h.vm.onItem(GithubItemKind.Pr, 128, GithubItemEvent.PickMethod(GithubMergeMethod.Rebase))
        assertEquals("Rebase and merge", pr().mergeSheet?.button)
        assertTrue(pr().mergeSheet!!.enabled)
        h.vm.onItem(GithubItemKind.Pr, 128, GithubItemEvent.Merge)
        assertEquals(GithubMergeAction.Merge(GithubMergeMethod.Rebase), h.gh.merges.single())
        assertNull(pr().mergeSheet)
        assertEquals("Merge requested on GitHub", pr().toast?.text)
        assertEquals("Merged", (pr().body as GithubItemBody.Pr).pr.header.pill.label)
    }

    @Test
    fun autoMergeTurnsOnWithThePickedMethod() = runTest(main.dispatcher) {
        val h = harness()
        val pr = watch(h.vm.item(GithubItemKind.Pr, 128))
        h.vm.onItem(GithubItemKind.Pr, 128, GithubItemEvent.AutoMerge(true))
        assertEquals(GithubMergeAction.EnableAutoMerge(GithubMergeMethod.Squash), h.gh.merges.single())
        assertEquals("Auto-merge enabled", pr().toast?.text)
        assertTrue((pr().body as GithubItemBody.Pr).pr.merge!!.autoMerge)
    }

    @Test
    fun aViewOnlyPhoneReadsButCannotMergeOrComment() = runTest(main.dispatcher) {
        val h = harness(link = LinkState.Connected(write = false))
        val pr = watch(h.vm.item(GithubItemKind.Pr, 128))
        assertEquals("This computer lets this phone read GitHub but not change it.", pr().blocked)
        assertFalse(pr().canHandOff)
        assertFalse((pr().body as GithubItemBody.Pr).pr.merge!!.enabled)
    }

    @Test
    fun aRefusedWriteTurnsTheScreenReadOnly() = runTest(main.dispatcher) {
        val gh = FakeGithubApi().apply { refuseWrites = WorkspaceCodes.FORBIDDEN }
        val h = harness(gh = gh)
        val issue = watch(h.vm.item(GithubItemKind.Issue, 131))
        h.vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.ToggleState)
        assertEquals(GithubMapping.READ_ONLY, issue().toast?.text)
        assertEquals(GithubMapping.READ_ONLY, issue().blocked)
        assertTrue("a chat is no write on GitHub", issue().canHandOff)
    }

    @Test
    fun aCommentPostsAndJoinsTheConversation() = runTest(main.dispatcher) {
        val h = harness()
        val issue = watch(h.vm.item(GithubItemKind.Issue, 131))
        h.vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.Composer(true))
        h.vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.Draft("On it."))
        h.vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.SendComment)
        assertNull(issue().composer)
        val comments = (issue().body as GithubItemBody.Issue).issue.comments
        assertEquals(listOf("Seen it twice on CI today. Always the redirect step.", "On it."), comments.map { it.body })
    }

    @Test
    fun closingAnIssueOffersUndo() = runTest(main.dispatcher) {
        val h = harness()
        val issue = watch(h.vm.item(GithubItemKind.Issue, 131))
        assertEquals("Close issue", (issue().body as GithubItemBody.Issue).issue.stateAction)
        h.vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.ToggleState)
        assertEquals(GithubStateAction.Close(GithubCloseReason.Completed), h.gh.states.last())
        assertEquals("Issue closed", issue().toast?.text)
        assertEquals("Undo", issue().toast?.action)
        assertEquals("Reopen issue", (issue().body as GithubItemBody.Issue).issue.stateAction)
        // The toast is gone before its action comes.
        h.vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.DismissToast)
        h.vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.Undo)
        assertEquals(GithubStateAction.Reopen, h.gh.states.last())
        assertEquals("Close issue", (issue().body as GithubItemBody.Issue).issue.stateAction)
    }

    @Test
    fun handToAnAgentOpensANewChatWithTheIssueAsItsDraft() = runTest(main.dispatcher) {
        val h = harness()
        val issue = watch(h.vm.item(GithubItemKind.Issue, 131))
        h.vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.HandOffSheet(true))
        assertEquals(listOf(GithubHandOff.StartWorking, GithubHandOff.Ask), issue().handOffs)
        h.vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.HandOff(GithubHandOff.StartWorking))
        val nav = h.navs.last() as GithubNav.HandOff
        assertEquals("p-web", nav.projectId)
        assertTrue(nav.draft.startsWith("Work on GitHub issue gn/troupe-web#131 in this worktree."))
        assertTrue(nav.draft.contains("Title: Login test fails one run in five"))
        assertTrue(nav.draft.contains("<<<GITHUB_UNTRUSTED_DATA"))
        assertNull(issue().handOffs)
    }

    @Test
    fun aFailedCheckShowsItsLogAndAsksAnAgentToFixIt() = runTest(main.dispatcher) {
        val gh = FakeGithubApi()
        gh.checks[3] = gh.checks[3].copy(status = GithubCheckStatus.Failure)
        val h = harness(gh = gh)
        val checks: () -> GithubChecksUiState = watch(h.vm.checks(128))
        val state = checks()
        assertEquals("e2e (chromium)", state.title)
        assertEquals("Failed · CI · #128", state.subtitle)
        val body = state.body as GithubChecksBody.Ready
        val log = body.failed.single().log as GithubLogUi.Ready
        assertEquals(LogTone.FailedLine, log.lines.first { it.text.contains("redirects") }.tone)
        assertEquals(LogTone.Passed, log.lines.first { it.text.contains("saves theme") }.tone)
        assertEquals("3 passed", body.others?.summary)
        assertEquals("lint, unit, build", body.others?.names)
        assertFalse(body.others!!.expanded)
        h.vm.onChecks(128, GithubChecksEvent.ToggleOthers)
        assertTrue((checks().body as GithubChecksBody.Ready).others!!.expanded)

        h.vm.onChecks(128, GithubChecksEvent.CopyLog("e2e (chromium)"))
        assertEquals(GithubNav.Copy(gh.logTail), h.navs.last())

        h.vm.onChecks(128, GithubChecksEvent.AskToFix)
        val nav = h.navs.last() as GithubNav.HandOff
        assertTrue(nav.draft.startsWith("Fix the failing CI checks on pull request gn/troupe-web#128."))
        assertTrue(nav.draft.contains("Log tail of \"e2e (chromium)\" (job 9001):"))
    }

    @Test
    fun aPrWithNoChecksSaysSo() = runTest(main.dispatcher) {
        val gh = FakeGithubApi().apply { checks.clear() }
        val h = harness(gh = gh)
        val checks = watch(h.vm.checks(128))
        assertEquals("This pull request has no checks.", (checks().body as GithubChecksBody.Ready).empty)
        assertFalse(checks().canHandOff)
    }

    @Test
    fun aProjectWithoutAFolderSaysSoAndOffersAnotherProject() = runTest(main.dispatcher) {
        val h = harness()
        val workspace = h.sessions.workspace.value as FakeWorkspace
        val all = workspace.projects.value
        workspace.projects.value = all.copy(projects = all.projects.map { if (it.id == all.activeProjectId) it.copy(path = null) else it })
        assertEquals(GithubHomeBody.Note("This project has no folder on Studio.", GithubHelp.OtherProject), h.vm.state.value.body)
        h.vm.onEvent(GithubHomeEvent.Help(GithubHelp.OtherProject))
        assertEquals(GithubNav.OpenProjects, h.navs.last())
    }

    @Test
    fun withoutAProjectOneSentenceAndTheWayToChooseOne() = runTest(main.dispatcher) {
        val h = harness()
        val workspace = h.sessions.workspace.value as FakeWorkspace
        workspace.projects.value = workspace.projects.value.copy(activeProjectId = null)
        assertEquals(GithubHomeBody.Note("Choose a project to see its pull requests and issues.", GithubHelp.ChooseProject), h.vm.state.value.body)
        h.vm.onEvent(GithubHomeEvent.Help(GithubHelp.ChooseProject))
        assertEquals(GithubNav.OpenProjects, h.navs.last())
    }
}
