package dev.usetroupe.android

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.fakes.AccountFrames
import dev.usetroupe.android.fakes.FakeDevices
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.fakes.QuietPhone
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.nav.TroupeApp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowLooper
import java.util.concurrent.TimeUnit

/** Turning the phone is the same visit of a page: what it shows and what is open on it stay. */
@RunWith(RobolectricTestRunner::class)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class PageAfterRotationTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val restoration = StateRestorationTester(composeRule)

    private fun openSettings(ws: FakeWorkspace) {
        val app = AppRoutesScreenshotTest.App(FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true), FakeSessions(ws))
        restoration.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, phone = QuietPhone, onExit = {})
            }
        }
        composeRule.waitForIdle()
        app.vms.shell.onEvent(ShellEvent.OpenSettings)
        composeRule.waitForIdle()
    }

    private fun tap(text: String) {
        composeRule.onNodeWithText(text).performClick()
        composeRule.waitForIdle()
    }

    @Test
    fun aCodeThatRanOutStaysAndNoSecondOneIsMade() {
        val devices = FakeDevices()
        openSettings(FakeWorkspace().also { it.devices = devices })
        composeRule.onNodeWithText("Devices").performScrollTo()
        tap("Devices")
        composeRule.onNodeWithContentDescription("Add a device").performClick()
        composeRule.waitForIdle()
        ShadowLooper.idleMainLooper(121, TimeUnit.SECONDS)
        composeRule.onNodeWithText("This code has expired.").assertIsDisplayed()

        restoration.emulateSavedInstanceStateRestore()
        composeRule.onNodeWithText("This code has expired.").assertIsDisplayed()
        assertEquals(1, devices.calls.count { it == "pairing" })
    }

    @Test
    fun theAccountSheetOfAProjectStaysOpen() {
        val accounts = AccountFrames.studio().workspace(CoroutineScope(Dispatchers.Main)).accounts
        openSettings(FakeWorkspace().also { it.accounts = accounts })
        composeRule.onNodeWithText("Projects").performScrollTo()
        tap("Projects")
        tap("/src/troupe-web")
        tap("Claude account")
        composeRule.onNodeWithText("Work").assertIsDisplayed()

        restoration.emulateSavedInstanceStateRestore()
        composeRule.onNodeWithText("Work").assertIsDisplayed()
    }
}
