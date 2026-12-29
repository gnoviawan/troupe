package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Home's composer, the agent and model sheet and the model chip, named after their mockup screens. */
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
        capture(name, dark) { HomePage(state) }

    private fun composer(name: String, state: ComposerUiState, dark: Boolean = true, voice: VoicePhase = VoicePhase.Idle, text: Float = 1f, open: Boolean = true) =
        capture(name, dark) {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) {
                ComposerScreen(state, onEvent = {}, voice = StaticVoiceInput(voice, PickerFakes.dictationLanguages), opening = rememberComposerOpening(open = open))
            }
        }

    private fun languageSheet(name: String, languages: VoiceLanguages, all: Boolean = false, dark: Boolean = true) = capture(name, dark) {
        val voice = StaticVoiceInput(listening.copy(text = "Now do the same", partial = "for the tablet"), languages)
        ComposerScreen(PickerFakes.idle, onEvent = {}, voice = voice)
        DictationLanguageSheetContent(voice, visible = true, onDismiss = {}, initiallyAll = all)
    }

    @Test fun home() = launcher("home-composer", PickerFakes.newChat)

    @Test fun homeLight() = launcher("home-composer-light", PickerFakes.newChat, dark = false)

    @Test fun agentPicker() = composer("c-model", PickerFakes.agentPicker)

    @Test fun agentPickerLight() = composer("c-model-light", PickerFakes.agentPicker, dark = false)

    @Test fun agentPickerBeforeStart() = launcher("c-agent-picker-before-start", PickerFakes.agentPickerBeforeStart)

    @Test fun agentPickerInstall() = launcher("c-agent-picker-install", PickerFakes.agentPickerInstall)

    @Test fun agentPickerConfirm() = composer("c-agent-picker-confirm", PickerFakes.agentPickerConfirm)

    // Chat spec v2: flow B (agent sheet), the chips, flow H (voice).
    @Test fun b1MoreAgents() = launcher("b1-more-agents", PickerFakes.agentPickerMore)

    @Test fun modes() = composer("c-mode", PickerFakes.agentPickerModes)
    @Test fun modesLight() = composer("c-mode-light", PickerFakes.agentPickerModes, dark = false)
    @Test fun modesBigText() = composer("c-mode-200", PickerFakes.agentPickerModes, text = 2f)

    @Test fun manyModels() = composer("c-model-40", PickerFakes.agentPickerMany)
    @Test fun noUsage() = composer("c-model-no-usage", PickerFakes.agentPickerNoUsage)
    @Test fun nearLimit() = composer("c-model-near-limit", PickerFakes.agentPickerNearLimit)
    @Test fun nearLimitLight() = composer("c-model-near-limit-light", PickerFakes.agentPickerNearLimit, dark = false)
    // What the picked model can be set to, agent by agent.
    @Test fun settingsSixLevels() = settings("claude", PickerFakes.Settings.claude)
    @Test fun settingsSpeed() = settings("devin", PickerFakes.Settings.devin)
    @Test fun settingsNextModel() = settings("devin-next", PickerFakes.Settings.devinNextModel)
    @Test fun settingsNone() = settings("opencode", PickerFakes.Settings.openCode)
    @Test fun settingsSevenLevels() = settings("opencode-next", PickerFakes.Settings.openCodeNextModel)
    @Test fun settingsAsking() = settings("asking", PickerFakes.Settings.asking)
    @Test fun settingsFailed() = settings("failed", PickerFakes.Settings.failed, dark = false)

    private fun settings(name: String, picker: ModelPickerState, dark: Boolean = true) =
        composer("c-settings-$name", ComposerUiState(picker = picker.copy(sheetOpen = true, path = listOf(ModelSheetRoute.Model))), dark)

    @Test fun armedSheet() = composer("c-model-armed", PickerFakes.agentPickerArmed)

    @Test fun limit() = composer("c-limit", ComposerFakes.limitReached, open = false)
    @Test fun limitLight() = composer("c-limit-light", ComposerFakes.limitReached, dark = false, open = false)
    @Test fun limitMoving() = composer("c-limit-moving", ComposerFakes.limitMoving)
    @Test fun limitNoWay() = composer("c-limit-no-account", ComposerFakes.limitNoWay)
    @Test fun limitOver() = composer("c-limit-over", ComposerFakes.limitOver)
    @Test fun limitElsewhere() = composer("c-limit-elsewhere", ComposerFakes.limitMovedElsewhere)
    @Test fun limitLongName() = composer("c-limit-long-name", ComposerFakes.limitLongName)

    @Test @Config(qualifiers = "w360dp-h740dp-xxhdpi")
    fun limitLongNameNarrowBigText() = composer("c-limit-long-name-360-200", ComposerFakes.limitLongName, text = 2f)

    @Test @Config(qualifiers = "w360dp-h740dp-xxhdpi")
    fun modelNarrowBigText() = composer("c-model-360-200", PickerFakes.agentPickerNearLimit, text = 2f)

    @Test fun chipsIdle() = composer("chips-idle", PickerFakes.idle)

    @Test fun chipsWorking() = composer("chips-working", PickerFakes.working)

    @Test fun chipsBypass() = composer("chips-bypass", PickerFakes.idle.copy(picker = PickerFakes.bypass))
    @Test fun chipsArmed() = composer("chips-armed", PickerFakes.armed)

    private val listening = VoicePhase.Listening(elapsedMs = 7_000L, levels = List(VOICE_BARS) { i -> listOf(0.2f, 0.5f, 0.9f, 0.35f, 0.7f)[i % 5] })

    @Test fun h1Listening() = composer("h1-listening", PickerFakes.idle, voice = listening)

    @Test fun h1Partial() = composer("h1-partial", PickerFakes.idle, voice = listening.copy(text = "Perbaiki footer di halaman login,", partial = "lalu jalankan"))

    @Test fun h1PartialHome() = capture("h1-partial-home", dark = true) {
        HomeComposer(PickerFakes.newChat, onEvent = {}, voice = partial, modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp))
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
}
