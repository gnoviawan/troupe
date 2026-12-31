package dev.usetroupe.android

import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.feature.chat.work.WorkEvent
import dev.usetroupe.android.feature.projects.files.FilesEvent
import dev.usetroupe.android.feature.projects.files.FilesSegment
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.TroupeApp
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The app has one project: what Terminal, Files and GitHub have open is always of it. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ProjectOfTheAppTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val restoration = StateRestorationTester(composeRule)

    private fun show(place: LastPlace = LastPlace()): AppRoutesScreenshotTest.App {
        val ws = FakeWorkspace().apply { live("c3") }
        val app = AppRoutesScreenshotTest.App(FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true), FakeSessions(ws), place)
        restoration.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {})
            }
        }
        composeRule.waitForIdle()
        return app
    }

    private fun header(project: String) = composeRule.onNode(hasContentDescription("$project. Studio", substring = true) and hasClickAction())

    /** The file search of the first project is left open under the chat of the second. */
    private fun searchFilesThenOpenAChatOfAnotherProject(app: AppRoutesScreenshotTest.App) {
        app.vms.files.onEvent(FilesEvent.Search)
        composeRule.waitForIdle()
        composeRule.onNodeWithTag("file-search").assertIsDisplayed()
        app.vms.shell.onEvent(ShellEvent.SelectChat("c3"))
        composeRule.waitForIdle()
    }

    @Test
    fun openFilesShowsTheFirstPageOfTheChatsProject() {
        val app = show()
        app.vms.files.onEvent(FilesEvent.Segment(FilesSegment.Changes))
        searchFilesThenOpenAChatOfAnotherProject(app)
        app.vms.shell.onEvent(ShellEvent.OpenFiles)
        composeRule.waitForIdle()
        header("billing-api").assertIsDisplayed()
        composeRule.onAllNodesWithTag("file-search").assertCountEquals(0)
        composeRule.onNode(hasText("All files") and isSelected()).assertIsDisplayed()
    }

    @Test
    fun openInGitShowsTheChangesOfTheChatsProject() {
        val app = show()
        searchFilesThenOpenAChatOfAnotherProject(app)
        app.vms.chat.onWork(WorkEvent.OpenGit)
        composeRule.waitForIdle()
        header("billing-api").assertIsDisplayed()
        composeRule.onNode(hasText("Changes", substring = true) and isSelected()).assertIsDisplayed()
    }

    private fun openAPullRequestOf(project: String) {
        composeRule.onNode(hasContentDescription("GitHub") and hasClickAction()).performClick()
        composeRule.waitForIdle()
        header(project).assertIsDisplayed()
        composeRule.onNodeWithText("Rate limit the upload route", useUnmergedTree = true).performClick()
        composeRule.waitForIdle()
        header(project).assertDoesNotExist()
    }

    @Test
    fun aPullRequestOfOneProjectIsGoneInTheNext() {
        val app = show()
        openAPullRequestOf("troupe-web")
        app.vms.shell.onEvent(ShellEvent.UseProject("p-api"))
        composeRule.waitForIdle()
        header("billing-api").assertIsDisplayed()
    }

    @Test
    fun aPullRequestComesBackWithTheProjectTheAppHadLast() {
        show(LastPlace(hostId = Fixtures.HOST_A, projectId = "p-api"))
        openAPullRequestOf("billing-api")
        restoration.emulateSavedInstanceStateRestore()
        composeRule.waitForIdle()
        header("billing-api").assertDoesNotExist()
    }
}
