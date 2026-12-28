package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.isDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeUp
import androidx.compose.ui.unit.Density
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.feature.projects.shell.ShellSamples
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.TroupeTabBar
import dev.usetroupe.android.feature.projects.shell.scope
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The Terminal tab's screens at 412x915 dp, named after the mockup frames they match
 * (`e-terminals.png`, `e-session.png` and so on). Robolectric cannot raise a keyboard, so the
 * typing frame draws the extra keys through the screen's test hook. Reduced motion holds the
 * spinners still and opens sheets without animating.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class TerminalScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean = true, fontScale: Float = 1f, screen: @Composable () -> Unit) {
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                TroupeTheme(dark = dark, reducedMotion = true) { screen() }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    private fun list(
        name: String,
        state: TerminalListUiState,
        dark: Boolean = true,
        link: ScopeLink = ScopeLink.Online,
        fontScale: Float = 1f,
    ) = capture(name, dark, fontScale) {
        TerminalsScreen(
            state = state,
            scope = ShellSamples.home().scope(Tab.Terminal).copy(link = link),
            onEvent = {},
            tabBar = { TroupeTabBar(current = Tab.Terminal, attentionCount = 1, onSelect = {}) },
        )
    }

    private fun session(
        name: String,
        state: TerminalSessionUiState,
        keysShown: Boolean = false,
        selection: TerminalSelection? = null,
        dark: Boolean = true,
    ) = capture(name, dark) {
        TerminalSessionContent(state = state, onEvent = {}, keysShown = keysShown, initialSelection = selection)
    }

    @Test
    fun terminalsDark() = list("t_term_dark", TerminalSamples.list())

    @Test
    fun terminalsLight() = list("t_term_light", TerminalSamples.list(), dark = false)

    @Test
    fun terminalsAwayDark() = list("t_term_away_dark", TerminalSamples.listAway(), link = ScopeLink.Offline)

    @Test
    fun terminalsAwayLight() = list("t_term_away_light", TerminalSamples.listAway(), dark = false, link = ScopeLink.Offline)

    @Test
    fun terminalsStatesDark() = list("t_term_states_dark", TerminalSamples.listStates())

    @Test
    fun terminalsStatesLight() = list("t_term_states_light", TerminalSamples.listStates(), dark = false)

    @Test
    fun terminalsViewOnlyDark() = list("t_term_viewonly_dark", TerminalSamples.list().copy(readOnly = true))

    /** The computer keeps the output from such a phone, so there is nothing it could save. */
    @Test
    fun aPhoneThatOnlyLooksIsNotAskedToSave() {
        val shown = mutableStateOf(TerminalSamples.listStates())
        composeRule.setContent {
            TroupeTheme(reducedMotion = true) {
                TerminalsScreen(state = shown.value, scope = ShellSamples.home().scope(Tab.Terminal), onEvent = {}, tabBar = {})
            }
        }
        composeRule.onNodeWithText("Save open terminals").assertExists()
        shown.value = shown.value.copy(readOnly = true)
        composeRule.onNodeWithText("Save open terminals").assertDoesNotExist()
    }

    @Test
    fun terminalsNoProjectDark() = list("t_term_noproject_dark", TerminalSamples.listNoProject())

    @Test
    @Config(qualifiers = "w360dp-h780dp-xxhdpi")
    fun terminalsBigTextDark() = list("t_term_bigtext_dark", TerminalSamples.listStates(), fontScale = 2f)

    @Test
    @Config(qualifiers = "w360dp-h780dp-xxhdpi")
    fun newTerminalBigTextDark() = list("t_term_new_bigtext_dark", TerminalSamples.newTerminal(), fontScale = 2f)

    @Test
    fun terminalsEmptyDark() = list("t_term_empty_dark", TerminalSamples.listEmpty())

    @Test
    fun terminalsUnavailableDark() = list("t_term_unavailable_dark", TerminalSamples.listUnavailable(), link = ScopeLink.Offline)

    @Test
    fun newTerminalDark() = list("t_term_new_dark", TerminalSamples.newTerminal())

    @Test
    fun sessionDark() = session("e_session_dark", TerminalSamples.session(), keysShown = true)

    @Test
    fun sessionReadDark() = session("e_session_read_dark", TerminalSamples.sessionReading())

    @Test
    fun sessionViewOnlyDark() = session("e_session_viewonly_dark", TerminalSamples.sessionViewOnly())

    @Test
    fun sessionSelectionDark() = session(
        "e_session_selection_dark",
        TerminalSamples.sessionReading(),
        selection = TerminalSamples.readingSelection(),
    )

    @Test
    fun sessionReadLight() = session("e_session_read_light", TerminalSamples.sessionReading(), dark = false)

    @Test
    fun exitedLight() = session("e_exited_light", TerminalSamples.exited(), dark = false)

    @Test
    fun actionsLight() = session("e_actions_light", TerminalSamples.actions(), dark = false)

    @Test
    fun closeQuestionDark() = session("e_close_dark", TerminalSamples.actions().copy(sheet = SessionSheet.ConfirmClose))

    @Test
    fun actionsDark() = session("e_actions_dark", TerminalSamples.actions())

    @Test
    fun exitedDark() = session("e_exited_dark", TerminalSamples.exited())

    @Test
    fun snapshotsDark() = capture("t_term_saved_dark") {
        SnapshotsScreen(state = TerminalSamples.snapshots(), onEvent = {})
    }

    @Test
    fun snapshotsLight() = capture("t_term_saved_light", dark = false) {
        SnapshotsScreen(state = TerminalSamples.snapshots(), onEvent = {})
    }

    @Test
    fun snapshotsAwayDark() = capture("t_term_saved_away_dark") {
        SnapshotsScreen(state = TerminalSamples.snapshotsAway(), onEvent = {})
    }

    @Test
    fun snapshotsEmptyDark() = capture("t_term_saved_empty_dark") {
        SnapshotsScreen(state = TerminalSamples.snapshotsEmpty(), onEvent = {})
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-xhdpi")
    fun onTheSmallestPhone() = everyPage("320", textScale = 1f)

    @Test
    @Config(qualifiers = "w360dp-h800dp-xhdpi")
    fun atOneAndAHalfTheTextSize() = everyPage("150", textScale = 1.5f)

    private val pages: Map<String, @Composable () -> Unit> = mapOf(
        "terminals" to @Composable { TerminalsScreen(TerminalSamples.listStates(), ShellSamples.home().scope(Tab.Terminal), onEvent = {}, tabBar = { TroupeTabBar(current = Tab.Terminal, attentionCount = 3, onSelect = {}) }) },
        "terminal" to @Composable { TerminalSessionContent(TerminalSamples.session(), onEvent = {}, keysShown = true) },
        "terminals-saved" to @Composable { SnapshotsScreen(TerminalSamples.snapshots(), onEvent = {}) },
    )

    /** The last row of a list that is longer than the screen at 150% text. */
    private val ends = mapOf("terminals" to "Save open terminals", "terminals-saved" to "Clean dev setup")

    /** The top of each page, and its end. */
    private fun everyPage(size: String, textScale: Float) {
        var name by mutableStateOf(pages.keys.first())
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, textScale)) {
                TroupeTheme(dark = true, reducedMotion = true) { key(name) { pages.getValue(name)() } }
            }
        }
        pages.keys.forEach { page ->
            name = page
            composeRule.waitForIdle()
            composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/small/$size-$page.png")
            if (size == "150") ends[page]?.let { assertFalse(it, composeRule.onNodeWithText(it, useUnmergedTree = true).isDisplayed()) }
            // From the middle of the list: the bar at the bottom does not scroll it.
            repeat(6) { composeRule.onRoot().performTouchInput { swipeUp(startY = height * 0.55f, endY = height * 0.15f) } }
            composeRule.waitForIdle()
            ends[page]?.let { composeRule.onNodeWithText(it, useUnmergedTree = true).assertIsDisplayed() }
            composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/small/$size-$page-end.png")
        }
    }
}
