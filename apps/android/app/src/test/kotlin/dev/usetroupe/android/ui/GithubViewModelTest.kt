package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.github.GithubAssignee
import dev.usetroupe.android.core.data.github.GithubAuth
import dev.usetroupe.android.core.data.github.GithubCheckStatus
import dev.usetroupe.android.core.data.github.GithubCloseReason
import dev.usetroupe.android.core.data.github.GithubItemKind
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
import dev.usetroupe.android.feature.chat.github.GithubItemUiState
import dev.usetroupe.android.feature.chat.github.GithubLogUi
import dev.usetroupe.android.feature.chat.github.LogTone
import dev.usetroupe.android.feature.projects.github.ChecksTone
import dev.usetroupe.android.feature.projects.github.GithubFilterKind
import dev.usetroupe.android.feature.projects.github.GithubFilterSheet
import dev.usetroupe.android.feature.projects.github.GithubHomeBody
import dev.usetroupe.android.feature.projects.github.GithubHomeEvent
import dev.usetroupe.android.feature.projects.github.GithubSegment
import dev.usetroupe.android.feature.projects.github.GithubSetup
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class GithubViewModelTest {
    @get:Rule
    val main = MainDispatcherRule()

    private class Harness(val vm: GithubViewModel, val gh: FakeGithubApi, val navs: MutableList<GithubNav>)

    private fun TestScope.harness(link: LinkState = LinkState.Connected(write = true), gh: FakeGithubApi = FakeGithubApi()): Harness {
        val sessions = FakeSessions(FakeWorkspace(github = gh), link)
        val vm = GithubViewModel(sessions, computerName = { "Studio" }, clock = { Fixtures.NOW })
        val navs = mutableListOf<GithubNav>()
        backgroundScope.launch { vm.state.collect {} }
        backgroundScope.launch { vm.nav.collect { navs += it } }
        vm.open()
        return Harness(vm, gh, navs)
    }

    private fun <T> TestScope.watch(flow: Flow<T>): () -> T {
        var last: T? = null
        backgroundScope.launch { flow.collect { last = it } }
        return { checkNotNull(last) }
    }

    private fun Harness.items(): GithubHomeBody.Items = vm.state.value.body as GithubHomeBody.Items

    @Test
    fun pullRequestsGroupReviewFirstThenOpenThenMergedThisWeek() = runTest(main.dispatcher) {
        val h = harness()
        val state = h.vm.state.value
        assertEquals("gn/troupe-web", state.repo)
        assertEquals(3, state.pullCount)
        assertEquals(2, state.issueCount)
        val sections = h.items().sections
        assertEquals(listOf("Needs your review", "Open", "Merged this week"), sections.map { it.title })
        assertEquals(listOf(125L), sections[0].rows.map { it.number })
        assertEquals(listOf(128L, 127L), sections[1].rows.map { it.number })
        val merged = sections[2].rows.single()
        assertTrue(merged.dim)
        assertEquals(listOf("#126", "gn", "merged 2d"), merged.meta)
        val running = sections[1].rows.first()
        assertEquals(ChecksTone.Running, running.checks?.tone)
        assertEquals(listOf("#128", "gn", "4m"), running.meta)
        assertEquals(listOf("#127", "gn", "Draft", "1d"), sections[1].rows[1].meta)
        assertEquals("Updated just now · pull down to refresh", state.footer)
    }

    @Test
    fun issuesShowOpenThenRecentlyClosedWithLabelsAndAssignees() = runTest(main.dispatcher) {
        val h = harness()
        h.vm.onEvent(GithubHomeEvent.Segment(GithubSegment.Issues))
        val sections = h.items().sections
        assertEquals(listOf(131L, 129L), sections[0].rows.map { it.number })
        assertEquals(listOf("enhancement", "ui"), sections[0].rows[1].labels)
        assertEquals(listOf("GN", "DK"), sections[0].rows[1].assignees)
        val closed = sections[1].rows.single()
        assertEquals(120L, closed.number)
        assertEquals(listOf("#120", "Closed 3d ago"), closed.meta)
    }

    @Test
    fun theChecksSegmentGroupsOpenPrsByTheirChecksAndOpensTheChecksScreen() = runTest(main.dispatcher) {
        val h = harness()
        h.vm.onEvent(GithubHomeEvent.Segment(GithubSegment.Checks))
        val state = h.vm.state.value
        assertNull(state.filters)
        // The segments stay, so the user can switch back to Pull requests or Issues.
        assertTrue(state.listing)
        val sections = h.items().sections
        assertEquals(listOf("Running", "Passed"), sections.map { it.title })
        h.vm.onEvent(GithubHomeEvent.Open(sections[0].rows.single()))
        assertEquals(GithubNav.OpenChecks(128), h.navs.last())
    }

    @Test
    fun chipsNarrowTheListsAndSayWhenNothingMatches() = runTest(main.dispatcher) {
        val h = harness()
        h.vm.onEvent(GithubHomeEvent.OpenSheet(GithubFilterKind.Assignee))
        val sheet = h.vm.state.value.sheet as GithubFilterSheet.PickOne
        assertTrue(sheet.options.single { it.id == "anyone" }.selected)
        h.vm.onEvent(GithubHomeEvent.Pick(GithubFilterKind.Assignee, "me"))
        assertNull(h.vm.state.value.sheet)
        assertEquals("Assigned to me", h.vm.state.value.filters?.assignee?.label)
        assertEquals(GithubAssignee.Me, h.gh.filters.last().assignee)
        assertEquals(listOf(128L), h.items().sections.flatMap { s -> s.rows.map { it.number } })

        h.vm.onEvent(GithubHomeEvent.Search("nothing like this"))
        assertEquals("Nothing matches these filters.", h.items().empty)
    }

    @Test
    fun theLabelSheetReadsTheRepositoryLabelsAndTogglesSeveral() = runTest(main.dispatcher) {
        val h = harness()
        h.vm.onEvent(GithubHomeEvent.Segment(GithubSegment.Issues))
        h.vm.onEvent(GithubHomeEvent.OpenSheet(GithubFilterKind.Label))
        val labels = h.vm.state.value.sheet as GithubFilterSheet.Labels
        assertEquals(listOf("bug", "enhancement", "ui"), labels.options.map { it.label })
        h.vm.onEvent(GithubHomeEvent.ToggleLabel("ui"))
        assertEquals("ui", h.vm.state.value.filters?.label?.label)
        assertEquals(listOf(129L), h.items().sections.first().rows.map { it.number })
        h.vm.onEvent(GithubHomeEvent.ClearLabels)
        assertEquals("Label", h.vm.state.value.filters?.label?.label)
    }

    @Test
    fun aSignedOutComputerShowsTheSetupCardAndChecksAgain() = runTest(main.dispatcher) {
        val gh = FakeGithubApi().apply { auth = GithubAuth.SignedOut("github.com", "gh auth login --hostname github.com --web") }
        val h = harness(gh = gh)
        val setup = (h.vm.state.value.body as GithubHomeBody.Setup).card
        assertEquals(GithubSetup.SignedOut, setup.setup)
        assertEquals("Sign in to GitHub on Studio", setup.title)
        assertEquals("gh auth login --hostname github.com --web", setup.command)
        assertTrue(h.vm.state.value.signedOut)
        assertFalse(h.vm.state.value.listing)
        assertFalse(gh.calls.contains("items"))

        h.vm.onEvent(GithubHomeEvent.CopyCommand(setup.command!!))
        assertEquals(GithubNav.Copy("gh auth login --hostname github.com --web"), h.navs.last())

        gh.auth = GithubAuth.Connected("github.com", "gn", emptyList(), emptyList(), tokenFromEnv = false)
        h.vm.poll()
        assertTrue(h.vm.state.value.body is GithubHomeBody.Items)
        assertTrue(h.vm.state.value.listing)
    }

    @Test
    fun aProjectWithoutAGithubRemoteSaysSo() = runTest(main.dispatcher) {
        val gh = FakeGithubApi().apply { resolution = GithubRepo.NotGithub }
        val h = harness(gh = gh)
        assertEquals(GithubSetup.NotGithub, (h.vm.state.value.body as GithubHomeBody.Setup).card.setup)
    }

    @Test
    fun aRateLimitedRefreshKeepsTheListAndSaysWhy() = runTest(main.dispatcher) {
        val gh = FakeGithubApi()
        val h = harness(gh = gh)
        gh.failLists = "GH_RATE_LIMITED"
        h.vm.onEvent(GithubHomeEvent.Refresh)
        assertTrue(h.items().sections.isNotEmpty())
        assertEquals("GitHub rate limit reached. Showing the list from just now.", h.vm.state.value.notice)
    }

    @Test
    fun aRowOpensItsPrOrIssue() = runTest(main.dispatcher) {
        val h = harness()
        h.vm.onEvent(GithubHomeEvent.Open(h.items().sections[1].rows.first()))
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
        assertEquals(GithubMapping.READ_ONLY, pr().readOnlyReason)
        assertFalse((pr().body as GithubItemBody.Pr).pr.merge!!.enabled)
    }

    @Test
    fun aRefusedWriteTurnsTheScreenReadOnly() = runTest(main.dispatcher) {
        val gh = FakeGithubApi().apply { refuseWrites = WorkspaceCodes.FORBIDDEN }
        val h = harness(gh = gh)
        val issue = watch(h.vm.item(GithubItemKind.Issue, 131))
        h.vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.ToggleState)
        assertEquals(GithubMapping.READ_ONLY, issue().toast?.text)
        assertEquals(GithubMapping.READ_ONLY, issue().readOnlyReason)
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
        assertTrue(issue().toast!!.undo)
        assertEquals("Reopen issue", (issue().body as GithubItemBody.Issue).issue.stateAction)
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
        assertFalse(checks().canAskToFix)
    }

    @Test
    fun anotherProjectStartsOver() = runTest(main.dispatcher) {
        val h = harness()
        assertNotNull(h.vm.state.value.repo)
        val sessions = FakeSessions(FakeWorkspace(github = h.gh))
        val vm = GithubViewModel(sessions, clock = { Fixtures.NOW })
        backgroundScope.launch { vm.state.collect {} }
        val workspace = sessions.workspace.value as FakeWorkspace
        workspace.projects.value = workspace.projects.value.copy(activeProjectId = null)
        assertEquals(GithubHomeBody.NoProject, vm.state.value.body)
    }
}
