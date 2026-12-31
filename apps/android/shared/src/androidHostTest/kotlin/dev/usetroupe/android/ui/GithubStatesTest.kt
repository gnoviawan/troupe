package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.github.GithubAuth
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.data.github.GithubItemState
import dev.usetroupe.android.core.data.github.GithubRepo
import dev.usetroupe.android.fakes.FakeGithubApi
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.chat.github.GithubItemBody
import dev.usetroupe.android.feature.chat.github.GithubItemEvent
import dev.usetroupe.android.feature.chat.github.GithubItemUiState
import dev.usetroupe.android.feature.projects.github.GithubFilterKind
import dev.usetroupe.android.feature.projects.github.GithubHelp
import dev.usetroupe.android.feature.projects.github.GithubHomeBody
import dev.usetroupe.android.feature.projects.github.GithubHomeEvent
import dev.usetroupe.android.feature.projects.github.GithubSegment
import dev.usetroupe.android.session.LinkState
import java.util.Locale
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import kotlinx.datetime.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/** What the GitHub tab says when states mix, when the login goes while the app runs, and when an answer is late or never comes. */
@OptIn(ExperimentalCoroutinesApi::class)
class GithubStatesTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val gh = FakeGithubApi()
    private val sessions = FakeSessions(FakeWorkspace(github = gh))
    private val nav = mutableListOf<GithubNav>()

    private fun TestScope.open(): GithubViewModel {
        val vm = GithubViewModel(sessions, computerName = { "Studio" }, clock = { Fixtures.NOW }, zone = TimeZone.UTC, locale = Locale.UK)
        backgroundScope.launch { vm.state.collect {} }
        backgroundScope.launch { vm.nav.collect { nav += it } }
        vm.open()
        return vm
    }

    private fun TestScope.item(vm: GithubViewModel, kind: GithubItemKind, number: Long): () -> GithubItemUiState {
        var last: GithubItemUiState? = null
        backgroundScope.launch { vm.item(kind, number).collect { last = it } }
        return { checkNotNull(last) }
    }

    private fun GithubViewModel.rows() = (state.value.body as GithubHomeBody.Items).sections.flatMap { it.rows }

    @Test
    fun aListOfAllPullRequestsSaysWhichAreMergedOrClosed() = runTest(main.dispatcher) {
        gh.items += gh.items.first { it.number == 125L }.copy(number = 124, state = GithubItemState.Closed)
        val vm = open()
        vm.onEvent(GithubHomeEvent.Pick(GithubFilterKind.State, "all"))
        assertEquals(
            listOf(128L to null, 125L to null, 127L to "Draft", 126L to "Merged", 124L to "Closed"),
            vm.rows().map { it.number to it.words },
        )
        assertEquals(listOf(126L, 124L), vm.rows().filter { it.old }.map { it.number })
    }

    @Test
    fun aListOfAllIssuesSaysWhichAreClosed() = runTest(main.dispatcher) {
        gh.items += gh.items.first { it.number == 129L }.copy(number = 119, state = GithubItemState.Closed)
        val vm = open()
        vm.onEvent(GithubHomeEvent.Segment(GithubSegment.Issues))
        vm.onEvent(GithubHomeEvent.Pick(GithubFilterKind.State, "all"))
        assertEquals(
            listOf(131L to "bug", 129L to "enhancement, ui", 120L to "Closed", 119L to "Closed, enhancement, ui"),
            vm.rows().map { it.number to it.words },
        )
    }

    @Test
    fun aLoginThatEndsWhileTheAppRunsOffersToSignInAndComesBack() = runTest(main.dispatcher) {
        val vm = open()
        assertEquals(4, vm.rows().size)

        val connected = gh.auth
        gh.auth = GithubAuth.SignedOut("github.com", "gh auth login")
        gh.failLists = "GH_UNAUTHENTICATED"
        vm.onEvent(GithubHomeEvent.Refresh)
        assertEquals(
            GithubHomeBody.Note("Sign in to GitHub on Studio to see its pull requests and issues here.", GithubHelp.SignIn),
            vm.state.value.body,
        )
        vm.onEvent(GithubHomeEvent.Help(GithubHelp.SignIn))
        assertEquals(GithubNav.SignIn("gh auth login"), nav.last())

        gh.auth = connected
        gh.failLists = null
        vm.open()
        assertEquals(4, vm.rows().size)
        assertEquals(null, vm.state.value.notice)
    }

    @Test
    fun aToolOrARemoteThatGoesWhileTheAppRunsSaysSo() = runTest(main.dispatcher) {
        val vm = open()
        gh.auth = GithubAuth.CliMissing
        gh.failLists = "GH_CLI_MISSING"
        vm.open()
        assertEquals(GithubHelp.HowToInstall, (vm.state.value.body as GithubHomeBody.Note).help)

        gh.auth = GithubAuth.Connected("github.com", "gn", emptyList(), emptyList(), tokenFromEnv = false)
        gh.failLists = null
        vm.open()
        assertEquals(4, vm.rows().size)

        gh.resolution = GithubRepo.NotGithub
        gh.failLists = "GH_NOT_GITHUB_REPO"
        vm.open()
        assertEquals(GithubHelp.OtherProject, (vm.state.value.body as GithubHomeBody.Note).help)
    }

    /** `gh` can know a login whose token GitHub refuses: one look at the login per refresh, not an endless round. */
    @Test
    fun aLoginTheComputerStillBelievesInIsLookedAtOnce() = runTest(main.dispatcher) {
        val vm = open()
        gh.calls.clear()
        gh.failLists = "GH_UNAUTHENTICATED"
        vm.onEvent(GithubHomeEvent.Refresh)
        assertEquals(1, gh.calls.count { it == "context" })
        assertEquals(4, vm.rows().size)
    }

    @Test
    fun aPhoneThatOnlyLooksGetsTheCommandToRunOnTheComputer() = runTest(main.dispatcher) {
        sessions.setLink(LinkState.Connected(write = false))
        gh.auth = GithubAuth.SignedOut("ghe.example.com", "gh auth login --hostname ghe.example.com")
        val vm = open()
        assertEquals(
            GithubHomeBody.Note(
                "Nobody is signed in to GitHub on Studio, and this phone can only look. Run this command there:",
                GithubHelp.CopyCommand,
                command = "gh auth login --hostname ghe.example.com",
            ),
            vm.state.value.body,
        )
        vm.onEvent(GithubHomeEvent.Help(GithubHelp.CopyCommand))
        assertEquals(GithubNav.Copy("gh auth login --hostname ghe.example.com"), nav.last())
    }

    @Test
    fun aVisitReadsOnlyTheListsItShows() = runTest(main.dispatcher) {
        val vm = open()
        assertEquals(3, gh.filters.size)
        gh.filters.clear()
        vm.onEvent(GithubHomeEvent.Segment(GithubSegment.Issues))
        assertEquals(2, gh.filters.size)
    }

    @Test
    fun aSecondTapSendsNothingTwice() = runTest(main.dispatcher) {
        val vm = open()
        item(vm, GithubItemKind.Issue, 131)
        item(vm, GithubItemKind.Pr, 128)
        val answer = CompletableDeferred<Unit>()
        gh.holdComment = answer
        gh.holdWrites = answer
        vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.Composer(true))
        vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.Draft("On it."))
        repeat(2) {
            vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.SendComment)
            vm.onItem(GithubItemKind.Issue, 131, GithubItemEvent.ToggleState)
            vm.onItem(GithubItemKind.Pr, 128, GithubItemEvent.Merge)
        }
        answer.complete(Unit)
        assertEquals(listOf("comment:131", "merge:128", "state:131"), gh.calls.filter { it.substringBefore(':') in setOf("comment", "merge", "state") }.sorted())
    }

    @Test
    fun aMergeNobodyAnsweredMayHaveGoneThroughAndThePageIsReadAgain() = runTest(main.dispatcher) {
        gh.mergeState = "CLEAN"
        val vm = open()
        val pr = item(vm, GithubItemKind.Pr, 128)
        gh.loseAnswers = true
        vm.onItem(GithubItemKind.Pr, 128, GithubItemEvent.Merge)
        assertEquals("No answer came back. It may have gone through, so look at the page before you try again.", pr().toast?.text)
        assertTrue(pr().toast!!.error)
        assertEquals("Merged", (pr().body as GithubItemBody.Pr).pr.header.pill.label)
    }

    @Test
    fun onePageThatWasNeverReadShowsAndDoesNotShow() = runTest(main.dispatcher) {
        val vm = open()
        sessions.setLink(LinkState.Offline)
        gh.items.clear()
        val pr = item(vm, GithubItemKind.Pr, 12)
        assertEquals("Pull request #12 shows here once Studio is connected.", (pr().body as GithubItemBody.Failed).message)
    }
}
