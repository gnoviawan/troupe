package dev.usetroupe.android.updates

import android.provider.Settings
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.assertTouchHeightIsEqualTo
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.AppRoutesScreenshotTest
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.shiftsWhen
import dev.usetroupe.android.fakes.FakeHostsPort
import dev.usetroupe.android.fakes.FakeSessions
import dev.usetroupe.android.fakes.FakeWorkspace
import dev.usetroupe.android.fakes.Fixtures
import dev.usetroupe.android.feature.projects.shell.ShellEvent
import dev.usetroupe.android.nav.TroupeApp
import dev.usetroupe.android.updates.Update.Why
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Updates as a person meets them: on Settings, and the line on Home. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class UpdatesUiTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val new = NewVersion(2060, 28_400_000, "1060")

    private class Updates(update: Update) : AppUpdates {
        override val state = MutableStateFlow<UpdatesState?>(UpdatesState(automatic = true, update))
        var proceeded = 0

        fun becomes(update: Update) = state.update { it?.copy(update = update) }

        override fun start() = Unit

        override fun setAutomatic(on: Boolean) = state.update { it?.copy(automatic = on) }

        override fun proceed() {
            proceeded++
        }

        override fun putAway(version: NewVersion) = state.update { it?.copy(putAway = version.code) }
    }

    private fun open(updates: AppUpdates, dark: Boolean = true, textScale: Float = 1f): AppRoutesScreenshotTest.App {
        val hosts = FakeHostsPort(saved = listOf(Fixtures.host(Fixtures.HOST_A, "Studio")), signedIn = true)
        val app = AppRoutesScreenshotTest.App(hosts, FakeSessions(FakeWorkspace()))
        composeRule.setContent {
            CompositionLocalProvider(LocalAppUpdates provides updates, LocalDensity provides Density(LocalDensity.current.density, textScale)) {
                TroupeTheme(dark = dark, reducedMotion = true) {
                    TroupeApp(vms = app.vms, lastChat = { app.places.load().chatId }, onOpenUrl = {}, onExit = {})
                }
            }
        }
        composeRule.waitForIdle()
        return app
    }

    private fun settings(updates: AppUpdates, dark: Boolean = true, textScale: Float = 1f) {
        open(updates, dark, textScale).vms.shell.onEvent(ShellEvent.OpenSettings)
        composeRule.waitForIdle()
        composeRule.onNodeWithText("About").performScrollTo()
        composeRule.waitForIdle()
    }

    private fun shot(name: String) = composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")

    private fun startedActivity() = shadowOf(RuntimeEnvironment.getApplication()).nextStartedActivity

    private val states = mapOf(
        "1-up-to-date" to Update.UpToDate,
        "2-not-looked" to Update.NotLooked,
        "3-looking" to Update.Looking,
        "4-found" to Update.Found(new, byHand = false),
        "5-permission" to Update.NeedsPermission(new),
        "6-downloading" to Update.Downloading(new),
        "7-ready" to Update.Ready(new, byHand = false),
        "8-ready-by-hand" to Update.Ready(new, byHand = true),
        "9-installing" to Update.Installing(new),
        "10-refused" to Update.Failed(new, Why.Refused),
        "11-unreachable" to Update.Failed(null, Why.Unreachable),
    )

    private fun everyState(theme: String, dark: Boolean, textScale: Float = 1f) {
        val updates = Updates(Update.UpToDate)
        settings(updates, dark, textScale)
        for ((name, update) in states) {
            updates.becomes(update)
            composeRule.waitForIdle()
            composeRule.onNodeWithText(UpdatesCopy.of(update).title).assertExists()
            shot("u-settings-${name}_$theme")
        }
    }

    @Test
    fun everyStateInTheDark() = everyState("dark", dark = true)

    @Test
    fun everyStateInTheLight() = everyState("light", dark = false)

    @Test
    fun everyStateInLargeText() = everyState("dark_200", dark = true, textScale = 2f)

    private fun shifts(textScale: Float): List<String> {
        val updates = Updates(Update.UpToDate)
        settings(updates, textScale = textScale)
        val all = states.values + Why.entries.map { Update.Failed(new, it) } + Update.NeedsPermission(null) + Update.Found(new, byHand = true)
        return all.flatMap { next -> composeRule.shiftsWhen(stays = "About") { updates.becomes(next) }.map { "$next: $it" } }
    }

    @Test
    fun nothingMovesWhenTheStateChanges() = assertEquals(emptyList<String>(), shifts(1f))

    @Test
    fun nothingMovesWhenTheStateChangesInLargeText() = assertEquals(emptyList<String>(), shifts(2f))

    @Test
    @Config(qualifiers = "w320dp-h640dp-xhdpi")
    fun nothingMovesOnANarrowPhone() = assertEquals(emptyList<String>(), shifts(1f))

    @Test
    fun aBuildThatDoesNotUpdateItselfSaysNothingOfIt() {
        settings(AppUpdates.None)
        composeRule.onNodeWithText(UpdatesCopy.AUTOMATIC).assertDoesNotExist()
        composeRule.onNodeWithText(UpdatesCopy.SECTION).assertDoesNotExist()
    }

    @Test
    fun theSwitchTurnsUpdatesOff() {
        val updates = Updates(Update.UpToDate)
        settings(updates)
        val switch = composeRule.onNode(hasText(UpdatesCopy.AUTOMATIC) and hasClickAction())
        switch.assertIsOn().performClick().assertIsOff()
        assertEquals(false, updates.state.value?.automatic)
    }

    @Test
    fun theButtonGoesOn() {
        val updates = Updates(Update.Ready(new, byHand = false))
        settings(updates)
        composeRule.onNodeWithText("Version 1060 is ready").assertExists()
        composeRule.onNode(hasText("Update now") and hasClickAction()).assertTouchHeightIsEqualTo(48.dp).performClick()
        assertEquals(1, updates.proceeded)
        updates.becomes(Update.Installing(new))
        composeRule.waitForIdle()
        composeRule.onNode(hasText("Update now") and hasClickAction()).assertIsNotEnabled()
    }

    @Test
    fun allowOpensAndroidsPageForThisApp() {
        val updates = Updates(Update.NeedsPermission(new))
        settings(updates)
        composeRule.onNodeWithText("Lets Troupe install updates. Android asks once.").assertExists()
        composeRule.onNode(hasText("Allow updates") and hasClickAction()).performClick()
        val page = startedActivity()
        assertEquals(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, page.action)
        assertEquals("package:${RuntimeEnvironment.getApplication().packageName}", page.dataString)
        assertEquals(0, updates.proceeded)
    }

    @Test
    fun homeSaysOnceThatUpdatesNeedToBeAllowed() {
        val updates = Updates(Update.NeedsPermission(new))
        open(updates)
        composeRule.onNodeWithText("Version 1060 is out").assertExists()
        shot("u-home_dark")
        composeRule.onNode(hasText("Allow") and hasClickAction()).performClick()
        assertEquals(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, startedActivity().action)

        composeRule.onNodeWithContentDescription("Not now").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Version 1060 is out").assertDoesNotExist()
        shot("u-home-put-away_dark")
    }

    @Test
    fun homeInTheLight() {
        open(Updates(Update.NeedsPermission(new)), dark = false)
        shot("u-home_light")
    }

    @Test
    fun homeInLargeText() {
        open(Updates(Update.NeedsPermission(new)), textScale = 2f)
        shot("u-home_dark_200")
        composeRule.onNode(hasText("Allow") and hasClickAction()).assertHeightIsAtLeast(48.dp)
    }

    @Test
    fun homeOffersAnUpdateThatWaitsForATap() {
        val updates = Updates(Update.Ready(new, byHand = true))
        open(updates)
        shot("u-home-ready_dark")
        composeRule.onNode(hasText("Update now") and hasClickAction()).performClick()
        assertEquals(1, updates.proceeded)
    }

    /** A version that installs by itself is no news, and one that is found later waits until Home opens again. */
    @Test
    fun nothingComesUpUnderTheFinger() {
        val updates = Updates(Update.Ready(new, byHand = false))
        open(updates)
        composeRule.onNodeWithText("Version 1060 is ready").assertDoesNotExist()
        fun composer() = composeRule.onNodeWithContentDescription("Start a task").getUnclippedBoundsInRoot()
        val before = composer()
        updates.becomes(Update.NeedsPermission(new))
        composeRule.waitForIdle()
        assertEquals(before, composer())
    }
}
