package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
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

    private fun capture(name: String, dark: Boolean, content: @Composable BoxScope.() -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background)) { content() }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/picker/$name.png")
    }

    private fun launcher(name: String, state: LauncherUiState, dark: Boolean = true) =
        capture(name, dark) { NewChatLauncherScreen(state, onEvent = {}, autoFocus = false) }

    private fun composer(name: String, state: ComposerUiState, dark: Boolean = true, voice: VoicePhase = VoicePhase.Idle) =
        capture(name, dark) { ComposerScreen(state, onEvent = {}, voice = StaticVoiceInput(voice, PickerFakes.dictationLanguages)) }

    private fun languageSheet(name: String, languages: VoiceLanguages, all: Boolean = false, dark: Boolean = true) = capture(name, dark) {
        val voice = StaticVoiceInput(listening.copy(text = "Now do the same", partial = "for the tablet"), languages)
        ComposerScreen(PickerFakes.idle, onEvent = {}, voice = voice)
        DictationLanguageSheetContent(voice, visible = true, onDismiss = {}, initiallyAll = all)
    }

    @Test fun newChat() = launcher("c-new-chat", PickerFakes.newChat)

    @Test fun newChatLight() = launcher("c-new-chat-light", PickerFakes.newChat, dark = false)

    @Test fun newChatNoRecents() = launcher("c-new-chat-empty", PickerFakes.newChat.copy(recent = emptyList(), draft = ComposerDraft()))

    @Test fun agentPicker() = composer("c-agent-picker", PickerFakes.agentPicker)

    @Test fun agentPickerLight() = composer("c-agent-picker-light", PickerFakes.agentPicker, dark = false)

    @Test fun agentPickerBeforeStart() = launcher("c-agent-picker-before-start", PickerFakes.agentPickerBeforeStart)

    @Test fun agentPickerInstall() = launcher("c-agent-picker-install", PickerFakes.agentPickerInstall)

    @Test fun agentPickerConfirm() = composer("c-agent-picker-confirm", PickerFakes.agentPickerConfirm)

    // Chat spec v2: flow B (agent sheet), the pill states, flow H (voice).
    @Test fun b1AgentSheet() = composer("b1-agent-sheet", PickerFakes.agentPicker)
    @Test fun b1MoreAgents() = composer("b1-more-agents", PickerFakes.agentPickerMore)

    @Test fun b2ModelSheet() = composer("b2-model-sheet", PickerFakes.agentPickerModels)

    @Test fun b3ModeSheet() = composer("b3-mode-sheet", PickerFakes.agentPickerModes)

    @Test fun pillIdle() = composer("pill-idle", PickerFakes.idle)

    @Test fun pillWorking() = composer("pill-working", PickerFakes.working)

    @Test fun pillBypass() = composer("pill-bypass", PickerFakes.idle.copy(picker = PickerFakes.bypass))
    @Test fun pillArmed() = composer("pill-armed", PickerFakes.armed)

    private val listening = VoicePhase.Listening(elapsedMs = 7_000L, levels = List(VOICE_BARS) { i -> listOf(0.2f, 0.5f, 0.9f, 0.35f, 0.7f)[i % 5] })

    @Test fun h1Listening() = composer("h1-listening", PickerFakes.idle, voice = listening)

    @Test fun h1Partial() = composer("h1-partial", PickerFakes.idle, voice = listening.copy(text = "Perbaiki footer di halaman login,", partial = "lalu jalankan"))

    @Test fun h1PartialNewChat() = capture("h1-partial-new-chat", dark = true) {
        NewChatLauncherScreen(PickerFakes.newChat, onEvent = {}, autoFocus = false, voice = partial)
    }

    @Test fun h1PartialHome() = capture("h1-partial-home", dark = true) {
        HomeComposer(PickerFakes.newChat, onEvent = {}, placeholder = "Start a task", voice = partial, modifier = Modifier.align(Alignment.BottomCenter).padding(12.dp))
    }

    private val partial
        get() = StaticVoiceInput(listening.copy(text = "Perbaiki footer di halaman login,", partial = "lalu jalankan"), PickerFakes.dictationLanguages)

    @Test fun h1PartialLight() =
        composer("h1-partial-light", PickerFakes.idle, dark = false, voice = listening.copy(text = "Perbaiki footer di halaman login,", partial = "lalu jalankan"))

    @Test fun voiceLanguages() = languageSheet("voice-languages", PickerFakes.dictationLanguages)

    @Test fun voiceLanguagesMixed() =
        languageSheet("voice-languages-mixed", PickerFakes.dictationLanguages.copy(downloadable = emptyList(), mixed = listOf("en-US")), dark = false)

    @Test fun voiceLanguagesMore() = languageSheet("voice-languages-more", PickerFakes.dictationLanguages, all = true)

    @Test fun voiceNoSpeech() = problem("voice-no-speech", VoiceProblem.NoSpeech, text = "")

    @Test fun voiceNotInstalled() = problem("voice-not-installed", VoiceProblem.NotInstalled, text = "")

    @Test fun voiceOffline() = problem("voice-offline", VoiceProblem.Offline)

    @Test fun voiceBusy() = problem("voice-busy", VoiceProblem.Busy)

    @Test fun voiceNotAllowed() = problem("voice-not-allowed", VoiceProblem.NotAllowed)

    private fun problem(name: String, problem: VoiceProblem, text: String = "Perbaiki footer di halaman login") =
        composer(name, PickerFakes.idle, voice = listening.copy(text = text, problem = problem))

    @Test fun h2Dictated() = composer("h2-dictated", PickerFakes.idle.copy(draft = ComposerDraft("Now do the same for the tablet layout and run the tests")))

    @Test fun h3MicBlocked() = composer("h3-mic-blocked", PickerFakes.idle, voice = VoicePhase.Blocked)

    @Test fun noRecognizerHidesTheMic() = composer("composer-no-mic", PickerFakes.idle, voice = VoicePhase.Unavailable)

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
