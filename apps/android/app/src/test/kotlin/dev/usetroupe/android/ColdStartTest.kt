package dev.usetroupe.android

import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.TroupeApp
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The app opens where it was left, when Android has nothing of the last time: in the chat that was on screen, or on Home. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ColdStartTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var back: () -> Unit = {}

    /** Done once the phone has read where the app was. */
    private var read = CompletableDeferred(Unit)
    private var running by mutableStateOf<AppRoutesScreenshotTest.App?>(null)
    private val app get() = running!!

    /** What a new process has: the place that was saved, and nothing else. */
    private fun start(place: LastPlace) = AppRoutesScreenshotTest.App(
        FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true),
        FakeSessions(FakeWorkspace().apply { live("c1") }),
        place,
    )

    private fun saved(): LastPlace = runBlocking { app.places.load() }

    private suspend fun lastChat(): String? {
        read.await()
        return app.places.load().chatId
    }

    private fun startAgain() {
        running = start(saved())
        composeRule.waitForIdle()
    }

    /** The app was closed with a chat on screen. */
    private fun show() {
        running = start(LastPlace(hostId = Fixtures.HOST_A, chatId = "c1"))
        composeRule.setContent {
            back = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher::onBackPressed
            val app = app
            key(app) {
                TroupeTheme(dark = true, reducedMotion = true) {
                    TroupeApp(vms = app.vms, lastChat = ::lastChat, phone = QuietPhone, onExit = {})
                }
            }
        }
        composeRule.waitForIdle()
    }

    private fun goBack() {
        composeRule.runOnUiThread { back() }
        composeRule.waitForIdle()
    }

    @Test
    fun theChatOnScreenComesBack() {
        show()
        composeRule.onNodeWithContentDescription("Chat menu").assertIsDisplayed()
        assertEquals("c1", saved().chatId)

        startAgain()
        composeRule.onNodeWithContentDescription("Chat menu").assertIsDisplayed()
    }

    @Test
    fun aChatLeftForHomeDoesNot() {
        show()
        goBack()
        composeRule.onNodeWithContentDescription("Chat menu").assertDoesNotExist()
        assertNull(saved().chatId)
        assertEquals("the computer stays", Fixtures.HOST_A, saved().hostId)

        startAgain()
        composeRule.onNodeWithContentDescription("Chat menu").assertDoesNotExist()
        composeRule.onNodeWithContentDescription("Search chats").assertIsDisplayed()
    }

    @Test
    fun theChatIsNotForgottenWhileHomeIsOnScreenBeforeIt() {
        read = CompletableDeferred()
        show()
        composeRule.onNodeWithContentDescription("Chat menu").assertDoesNotExist()
        assertEquals("c1", saved().chatId)

        read.complete(Unit)
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Chat menu").assertIsDisplayed()
    }

    @Test
    fun aChatThatIsOpenUnderAnotherTabComesBack() {
        show()
        app.vms.shell.onEvent(ShellEvent.OpenFiles)
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Chat menu").assertDoesNotExist()
        assertEquals("c1", saved().chatId)

        startAgain()
        composeRule.onNodeWithContentDescription("Chat menu").assertIsDisplayed()
    }
}
