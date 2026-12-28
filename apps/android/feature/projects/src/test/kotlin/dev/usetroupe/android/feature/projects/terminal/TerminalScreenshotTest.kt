package dev.usetroupe.android.feature.projects.terminal

import androidx.compose.runtime.Composable
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.feature.projects.shell.ShellSamples
import dev.usetroupe.android.feature.projects.shell.Tab
import dev.usetroupe.android.feature.projects.shell.TroupeTabBar
import dev.usetroupe.android.feature.projects.shell.scope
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

    private fun capture(name: String, dark: Boolean = true, screen: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                screen()
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    private fun list(name: String, state: TerminalListUiState, dark: Boolean = true, link: ScopeLink = ScopeLink.Online) = capture(name, dark) {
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
    ) = capture(name) {
        TerminalSessionContent(state = state, onEvent = {}, keysShown = keysShown, initialSelection = selection)
    }

    @Test
    fun terminalsDark() = list("e_terminals_dark", TerminalSamples.list())

    @Test
    fun terminalsLight() = list("e_terminals_light", TerminalSamples.list(), dark = false)

    @Test
    fun terminalsEmptyDark() = list("e_terminals_empty_dark", TerminalSamples.listEmpty())

    @Test
    fun terminalsUnavailableDark() = list("e_terminals_unavailable_dark", TerminalSamples.listUnavailable(), link = ScopeLink.Offline)

    @Test
    fun newTerminalDark() = list("e_new_dark", TerminalSamples.newTerminal())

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
    fun actionsDark() = session("e_actions_dark", TerminalSamples.actions())

    @Test
    fun exitedDark() = session("e_exited_dark", TerminalSamples.exited())

    @Test
    fun snapshotsDark() = capture("e_snapshots_dark") {
        SnapshotsScreen(state = TerminalSamples.snapshots(), onEvent = {})
    }

    @Test
    fun snapshotsEmptyDark() = capture("e_snapshots_empty_dark") {
        SnapshotsScreen(state = TerminalSamples.snapshotsEmpty(), onEvent = {})
    }
}
