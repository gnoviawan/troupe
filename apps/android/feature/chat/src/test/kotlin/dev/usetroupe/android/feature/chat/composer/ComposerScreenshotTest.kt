package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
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
 * Every composer, picker, approval and launcher state at the PWA's 412x915 dp phone viewport.
 * Captures that mirror a PWA screenshot carry its name.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class ComposerScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean = true, content: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { content() }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/composer/$name.png")
    }

    private fun composer(name: String, state: ComposerUiState, dark: Boolean = true) =
        capture(name, dark) { ComposerScreen(state, onEvent = {}) }

    private fun launcher(name: String, state: LauncherUiState, dark: Boolean = true) =
        capture(name, dark) { HomePage(state) }

    private fun agentsUnread(reading: Boolean) =
        ComposerFakes.launcherTyping.copy(agentReady = false, banner = LauncherBanner.agentsUnread("Studio", reading))

    // Mirrors of the PWA captures.
    @Test fun homeComposer() = launcher("05a-new-chat-launcher", ComposerFakes.launcher)

    @Test fun launcherAgentPicker() = launcher("05b-launcher-agent-picker", ComposerFakes.launcherPicker)

    @Test fun permissionRequest() = composer("10-permission-request", ComposerFakes.composerPermission)

    @Test fun busyDock() = composer("12a-busy-dock-plan-changes-pill", ComposerFakes.composerBusy)

    // Composer states.
    @Test fun empty() = composer("composer_empty", ComposerFakes.composerEmpty)

    @Test fun emptyLight() = composer("composer_empty_light", ComposerFakes.composerEmpty, dark = false)

    @Test fun typing() = composer("composer_typing", ComposerFakes.composerTyping)

    @Test fun busyWithDraft() = composer("composer_busy_queue_send", ComposerFakes.composerBusyWithDraft)

    @Test fun queue() = composer("composer_queue", ComposerFakes.composerQueue)

    @Test fun permissionSubagent() = composer("composer_permission_subagent", ComposerFakes.composerPermissionSubagent)

    @Test fun permissionLight() = composer("10-permission-request_light", ComposerFakes.composerPermission, dark = false)

    @Test fun errorNotice() = composer("composer_error_notice", ComposerFakes.composerError)

    @Test fun stoppedNotice() = composer("composer_stopped_notice", ComposerFakes.composerStopped)

    @Test fun question() = composer("composer_question_single", ComposerFakes.composerQuestion)

    @Test fun questionMulti() = composer("composer_question_multistep", ComposerFakes.composerQuestionMulti)


    @Test fun addSheet() = composer("composer_add_sheet", ComposerFakes.composerAddSheet)

    // Model sheet.
    @Test fun modelSheet() = composer("model_sheet_options", ComposerFakes.composerModelSheet)

    @Test fun modelSheetLight() = composer("model_sheet_options_light", ComposerFakes.composerModelSheet, dark = false)

    @Test fun modeChoice() = composer("model_sheet_mode_choice", ComposerFakes.composerModeChoice)


    @Test fun modelsLoading() = composer("model_sheet_loading", ComposerFakes.composerModelsLoading)

    @Test fun modelsFailed() = composer("model_sheet_failed", ComposerFakes.composerModelsFailed)

    // Launcher states.
    @Test fun launcherTyping() = launcher("launcher_typing", ComposerFakes.launcherTyping)

    @Test fun launcherInstall() = launcher("launcher_banner_install", ComposerFakes.launcherInstall)

    @Test fun launcherSavedIn() = launcher("launcher_banner_saved_in", ComposerFakes.launcherSavedIn)

    @Test fun launcherSavedInLight() = launcher("launcher_banner_saved_in_light", ComposerFakes.launcherSavedIn, dark = false)

    @Test fun launcherAgentsUnread() = launcher("launcher_banner_agents_unread", agentsUnread(reading = false))

    @Test fun launcherAgentsUnreadLight() = launcher("launcher_banner_agents_unread_light", agentsUnread(reading = false), dark = false)

    @Test fun launcherReadingAgents() = launcher("launcher_banner_reading_agents", agentsUnread(reading = true))

    @Test fun launcherQuick() = launcher("launcher_quick_chat", ComposerFakes.launcherQuick)

    @Test fun launcherLight() = launcher("05a-new-chat-launcher_light", ComposerFakes.launcher, dark = false)
}
