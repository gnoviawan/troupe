package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.fakes.FakeGithubApi
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.chat.github.GithubItemBody
import dev.usetroupe.android.feature.chat.github.GithubItemEvent
import dev.usetroupe.android.feature.chat.github.GithubItemUiState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test

/** What somebody typed as a comment is theirs until it is on GitHub. */
@OptIn(ExperimentalCoroutinesApi::class)
class GithubCommentDraftTest {
    @get:Rule
    val main = MainDispatcherRule()

    private val gh = FakeGithubApi()
    private val workspace = FakeWorkspace(github = gh)
    private val vm by lazy { GithubViewModel(FakeSessions(workspace), clock = { Fixtures.NOW }) }

    private fun TestScope.issue(number: Long): () -> GithubItemUiState {
        var last: GithubItemUiState? = null
        backgroundScope.launch { vm.item(GithubItemKind.Issue, number).collect { last = it } }
        return { checkNotNull(last) }
    }

    private fun TestScope.open() {
        backgroundScope.launch { vm.state.collect {} }
        vm.open()
    }

    private fun on(number: Long, event: GithubItemEvent) = vm.onItem(GithubItemKind.Issue, number, event)

    private fun select(project: String) {
        workspace.projects.value = workspace.projects.value.copy(activeProjectId = ProjectId(project))
    }

    private fun GithubItemUiState.comments() = (body as GithubItemBody.Issue).issue.comments.map { it.body }

    @Test
    fun theTextComesBackAfterTheSheetWasPulledDown() = runTest(main.dispatcher) {
        open()
        val issue = issue(131)
        on(131, GithubItemEvent.Composer(true))
        on(131, GithubItemEvent.Draft("It needs the cookie first"))
        on(131, GithubItemEvent.Composer(false))
        assertNull(issue().composer)

        on(131, GithubItemEvent.Composer(true))
        assertEquals("It needs the cookie first", issue().composer?.draft)
    }

    @Test
    fun theTextComesBackAfterAnotherProjectWasShown() = runTest(main.dispatcher) {
        open()
        issue(131)
        on(131, GithubItemEvent.Composer(true))
        on(131, GithubItemEvent.Draft("It needs the cookie first"))

        select("p-api")
        val other = issue(131)
        on(131, GithubItemEvent.Composer(true))
        assertEquals("", other().composer?.draft)
        on(131, GithubItemEvent.Composer(false))

        select("p-web")
        val again = issue(131)
        on(131, GithubItemEvent.Composer(true))
        assertEquals("It needs the cookie first", again().composer?.draft)
    }

    @Test
    fun aSentCommentLeavesNothingBehind() = runTest(main.dispatcher) {
        open()
        val issue = issue(131)
        on(131, GithubItemEvent.Composer(true))
        on(131, GithubItemEvent.Draft("On it."))
        on(131, GithubItemEvent.SendComment)
        assertNull(issue().composer)

        on(131, GithubItemEvent.Composer(true))
        assertEquals("", issue().composer?.draft)
    }

    @Test
    fun aRefusedCommentKeepsItsText() = runTest(main.dispatcher) {
        gh.refuseWrites = WorkspaceCodes.FORBIDDEN
        open()
        val issue = issue(131)
        on(131, GithubItemEvent.Composer(true))
        on(131, GithubItemEvent.Draft("On it."))
        on(131, GithubItemEvent.SendComment)
        assertNotNull(issue().composer?.error)
        on(131, GithubItemEvent.Composer(false))

        on(131, GithubItemEvent.Composer(true))
        assertEquals("On it.", issue().composer?.draft)
        assertNull(issue().composer?.error)
    }

    @Test
    fun theSheetStaysWhileTheCommentIsOnItsWay() = runTest(main.dispatcher) {
        gh.holdComment = CompletableDeferred()
        open()
        val issue = issue(131)
        on(131, GithubItemEvent.Composer(true))
        on(131, GithubItemEvent.Draft("On it."))
        on(131, GithubItemEvent.SendComment)
        on(131, GithubItemEvent.Composer(false))
        assertEquals(true, issue().composer?.sending)

        gh.holdComment?.complete(Unit)
        assertNull(issue().composer)
    }

    /** Issue 131 of one project is not issue 131 of the next. */
    @Test
    fun anAnswerThatComesAfterASwitchStaysOutOfTheOtherProject() = runTest(main.dispatcher) {
        gh.holdComment = CompletableDeferred()
        open()
        issue(131)
        on(131, GithubItemEvent.Composer(true))
        on(131, GithubItemEvent.Draft("On it."))
        on(131, GithubItemEvent.SendComment)

        select("p-api")
        val other = issue(131)
        on(131, GithubItemEvent.Composer(true))
        on(131, GithubItemEvent.Draft("Words for the other project"))
        val before = other().comments()
        gh.holdComment?.complete(Unit)

        assertEquals(before, other().comments())
        assertEquals("Words for the other project", other().composer?.draft)

        select("p-web")
        val again = issue(131)
        on(131, GithubItemEvent.Composer(true))
        assertEquals("", again().composer?.draft)
    }
}
