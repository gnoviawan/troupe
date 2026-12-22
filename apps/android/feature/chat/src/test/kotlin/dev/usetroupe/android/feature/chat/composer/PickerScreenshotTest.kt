package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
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

/** New chat, the agent and model sheet and the model chip, named after their mockup screens. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class PickerScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean, content: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { content() }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/picker/$name.png")
    }

    private fun launcher(name: String, state: LauncherUiState, dark: Boolean = true) =
        capture(name, dark) { NewChatLauncherScreen(state, onEvent = {}, autoFocus = false) }

    private fun composer(name: String, state: ComposerUiState, dark: Boolean = true) =
        capture(name, dark) { ComposerScreen(state, onEvent = {}) }

    @Test fun newChat() = launcher("c-new-chat", PickerFakes.newChat)

    @Test fun newChatLight() = launcher("c-new-chat-light", PickerFakes.newChat, dark = false)

    @Test fun newChatNoRecents() = launcher("c-new-chat-empty", PickerFakes.newChat.copy(recent = emptyList(), draft = ComposerDraft()))

    @Test fun agentPicker() = composer("c-agent-picker", PickerFakes.agentPicker)

    @Test fun agentPickerLight() = composer("c-agent-picker-light", PickerFakes.agentPicker, dark = false)

    @Test fun agentPickerBeforeStart() = launcher("c-agent-picker-before-start", PickerFakes.agentPickerBeforeStart)

    @Test fun agentPickerInstall() = launcher("c-agent-picker-install", PickerFakes.agentPickerInstall)

    @Test fun agentPickerConfirm() = composer("c-agent-picker-confirm", PickerFakes.agentPickerConfirm)

    @Test fun modelChip() = capture("model-chip", dark = true) {
        Box(Modifier.padding(16.dp)) { ModelPill(PickerFakes.chat, onClick = {}) }
    }

    @Test fun modelChipLight() = capture("model-chip-light", dark = false) {
        Box(Modifier.padding(16.dp)) { ModelPill(PickerFakes.chat, onClick = {}) }
    }

    @Test fun modelChipModes() = capture("model-chip-modes", dark = true) {
        Column(Modifier.padding(16.dp)) {
            ModelPill(PickerFakes.chat.copy(modeId = "plan"), onClick = {})
            ModelPill(PickerFakes.chat.copy(modeId = "bypassPermissions"), onClick = {})
        }
    }
}
