package dev.usetroupe.android

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performClick
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.feature.chat.transcript.TranscriptEvent
import dev.usetroupe.android.nav.LastPlace
import dev.usetroupe.android.nav.TroupeApp
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** A file opened from a chat lies over the chat, and the arrow in its bar goes back to it. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class FileFromChatTest {
    @get:Rule
    val composeRule = createComposeRule()

    @Test
    fun theArrowGoesBackToTheChat() {
        val app = AppRoutesScreenshotTest.App(
            FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true),
            FakeSessions(FakeWorkspace().apply { live("c1") }),
            LastPlace(hostId = Fixtures.HOST_A, chatId = "c1"),
        )
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {})
            }
        }
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Chat menu").assertIsDisplayed()

        app.vms.chat.onTranscript(TranscriptEvent.OpenFilePath("README.md", null))
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Chat menu").assertDoesNotExist()

        composeRule.onNodeWithContentDescription("Back").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithContentDescription("Chat menu").assertIsDisplayed()
    }
}
