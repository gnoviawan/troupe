package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The shell's screens at 412x915 dp, named after the mockup frames they match (`home.png`,
 * `b-projects.png` and so on). Dark by default, light where the mockup has a light frame. Reduced
 * motion is on so the spinners hold still.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ShellScreenshotTest {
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

    private fun home(name: String, state: ShellUiState, dark: Boolean = true) = capture(name, dark) {
        Box(Modifier.fillMaxSize()) {
            HomeScreen(
                state = state,
                onEvent = {},
                // The app fills this slot with the shared composer; `AppRoutesScreenshotTest` captures it.
                composer = { modifier -> Box(modifier.fillMaxWidth().height(100.dp).background(TroupeTheme.colors.card)) },
                accountInitials = "GN",
                tabBar = { TroupeTabBar(current = Tab.Chats, attentionCount = state.attentionCount, onSelect = {}) },
            )
            ShellOverlays(state = state, onEvent = {})
        }
    }

    @Test
    fun homeDark() = home("home_dark", ShellSamples.home())

    @Test
    fun homeLight() = home("home_light", ShellSamples.home(), dark = false)

    @Test
    fun homeEmptyFilterDark() = home("home_empty_filter_dark", ShellSamples.emptyFilter())

    @Test
    fun firstDayDark() = home("first_day_dark", ShellSamples.firstDay())

    @Test
    fun firstDayLight() = home("first_day_light", ShellSamples.firstDay(), dark = false)

    @Test
    fun projectsSheetDark() = home("projects_sheet_dark", ShellSamples.projectsSheet())

    @Test
    fun computersSheetDark() = home("computers_sheet_dark", ShellSamples.computersSheet())

    @Test
    fun chatActionsDark() = home("chat_actions_dark", ShellSamples.chatActions())

    @Test
    fun searchDark() {
        val state = ShellSamples.search("login")
        capture("search_dark") {
            Box(Modifier.fillMaxSize()) {
                SearchScreen(state = state, onEvent = {}, onBack = {})
                ShellOverlays(state = state, onEvent = {})
            }
        }
    }

    @Test
    fun stubTerminalDark() {
        val state = ShellSamples.stubTab()
        capture("stub_terminal_dark") {
            Box(Modifier.fillMaxSize()) {
                StubTabScreen(
                    tab = Tab.Terminal,
                    state = state,
                    onEvent = {},
                    tabBar = { TroupeTabBar(current = Tab.Terminal, attentionCount = state.attentionCount, onSelect = {}) },
                )
                ShellOverlays(state = state, onEvent = {})
            }
        }
    }
}
