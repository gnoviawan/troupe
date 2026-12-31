package dev.usetroupe.android

import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import dev.usetroupe.android.core.data.domain.Project
import dev.usetroupe.android.core.data.domain.ProjectsState
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.model.ProjectId
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.LauncherEvent
import dev.usetroupe.android.feature.chat.transcript.TranscriptEvent
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.nav.TroupeApp
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** "Start a new chat with this context" of a chat, through the app's own navigation: which project, whose words, and the way back. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class StartChatTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var back: () -> Unit = {}

    /** The app with [chatId] open, while troupe-web is the project of the composer. */
    private fun show(chatId: String, ws: FakeWorkspace = FakeWorkspace()): AppRoutesScreenshotTest.App {
        ws.live(chatId)
        val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true)
        val app = AppRoutesScreenshotTest.App(hosts, FakeSessions(ws))
        composeRule.setContent {
            back = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher::onBackPressed
            TroupeTheme(dark = true, reducedMotion = true) {
                TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {})
            }
        }
        composeRule.waitForIdle()
        app.vms.shell.onEvent(ShellEvent.SelectChat(chatId))
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Chat menu").assertIsDisplayed()
        assertEquals("troupe-web", app.vms.shell.state.value.composerTarget.projectName)
        return app
    }

    private fun AppRoutesScreenshotTest.App.goOnWith(text: String) {
        vms.chat.onTranscript(TranscriptEvent.NewChat(text))
        composeRule.waitForIdle()
    }

    private val AppRoutesScreenshotTest.App.words get() = vms.launcher.state.value.draft.text

    @Test
    fun itStartsInTheChatsProjectAndBackReturnsToTheChat() {
        val app = show("c3")
        app.goOnWith("Go on with the retries")
        composeRule.onNodeWithContentDescription("Project billing-api, change").assertIsDisplayed()
        assertEquals("Go on with the retries", app.words)

        composeRule.runOnUiThread { back() }
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Project billing-api, change").assertDoesNotExist()
        composeRule.runOnUiThread { back() }
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Chat menu").assertIsDisplayed()
    }

    @Test
    fun itJoinsWhatTheReaderHadTyped() {
        val app = show("c1")
        app.vms.launcher.open("p-web")
        app.vms.launcher.onEvent(LauncherEvent.DraftChanged(ComposerDraft("half a thought")))
        composeRule.waitForIdle()
        app.goOnWith("Go on with the login")
        assertEquals("half a thought\nGo on with the login", app.words)
    }

    @Test
    fun forAProjectThatTakesNoChatsItIsAQuickChat() {
        val old = Project(ProjectId("p-old"), "old-site", color = "red", path = "/src/old-site", archived = true)
        val projects = Fixtures.projects.let { ProjectsState(projects = it.projects + old, activeProjectId = it.activeProjectId, loaded = true) }
        val app = show("c9", FakeWorkspace(projects = projects, chats = Fixtures.chats + Fixtures.chat("c9", "Move the old site", project = "p-old")))
        app.goOnWith("Go on with the move")
        composeRule.onNodeWithContentDescription("Quick chat, no project, change").assertIsDisplayed()
        assertEquals("Go on with the move", app.words)
    }
}
