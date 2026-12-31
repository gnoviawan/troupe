package dev.usetroupe.android

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.fakes.ConnectorComputer
import dev.usetroupe.android.fakes.ConnectorComputer.Companion.LINEAR
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.feature.chat.connectors.ConnectorEvent
import dev.usetroupe.android.nav.TroupeApp
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** A connector's form lives as long as its page is in the app's stack. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ConnectorFormOfTheAppTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val studio = ConnectorComputer(LINEAR)
    private val scope = CoroutineScope(Dispatchers.Main.immediate + SupervisorJob())

    @After
    fun tearDown() = scope.cancel()

    private fun tap(text: String) {
        composeRule.onNodeWithText(text).performClick()
        composeRule.waitForIdle()
    }

    private fun back() {
        composeRule.onNodeWithContentDescription("Back").performClick()
        composeRule.waitForIdle()
    }

    @Test
    fun aFormThatWasLeftWhileItSavedDoesNotCloseTheNext() {
        val app = AppRoutesScreenshotTest.App(
            FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true),
            FakeSessions(studio.on(Fixtures.HOST_A, scope)),
        )
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                TroupeApp(vms = app.vms, lastChat = { null }, phone = QuietPhone, onExit = {})
            }
        }
        composeRule.waitForIdle()
        app.vms.connectors.onEvent(ConnectorEvent.Manage)
        composeRule.waitForIdle()
        composeRule.onNodeWithText("mcp.linear.app").performClick()
        composeRule.waitForIdle()

        tap("Address and keys")
        val answer = CompletableDeferred<Unit>()
        studio.holds["store_write"] = answer
        composeRule.onNodeWithContentDescription("Name").performTextReplacement("Linear work")
        tap("Save")
        back()
        answer.complete(Unit)
        composeRule.waitForIdle()

        tap("Address and keys")
        composeRule.onNodeWithContentDescription("Name").assertIsDisplayed().assertTextContains("Linear work")
        composeRule.onNodeWithText("Save").assertIsDisplayed()
    }
}
