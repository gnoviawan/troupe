package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The shell's sheets over Home and its search at 412x915 dp. [HomeScreenshotTest] has Home itself. Reduced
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

    private fun home(name: String, state: ShellUiState) = capture(name) {
        Box(Modifier.fillMaxSize()) {
            HomeScreen(
                scope = state.scope(Tab.Chats),
                home = HomeSamples.home(),
                onEvent = {},
                onAnswer = { _, _, _ -> },
                composer = { ComposerPlace("New task in troupe-web") },
                accountInitials = "GN",
                tabBar = { TroupeTabBar(current = Tab.Chats, attentionCount = state.attentionCount, onSelect = {}) },
            )
            ShellOverlays(state = state, onEvent = {})
        }
    }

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
}
