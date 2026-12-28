package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.width
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.data.composer.PendingAttachment
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.media.InstantMediaLoader
import dev.usetroupe.android.feature.chat.transcript.media.LocalMediaLoader
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The composer of the version 3 mockup, one picture for each of its screens, and the long and large cases. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class ComposerLookTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun capture(name: String, dark: Boolean, scale: Float = 1f, content: @Composable () -> Unit) {
        composeRule.setContent {
            val density = LocalDensity.current
            CompositionLocalProvider(LocalMediaLoader provides InstantMediaLoader, LocalDensity provides Density(density.density, scale)) {
                TroupeTheme(dark = dark, reducedMotion = true) {
                    Box(Modifier.fillMaxSize().background(TroupeTheme.colors.background), contentAlignment = Alignment.BottomStart) { content() }
                }
            }
        }
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/composer-v3/$name.png")
    }

    private val picker = PickerFakes.chat.copy(
        label = "Opus 5.6",
        models = ModelListState.Loaded(listOf(ModelChoice("opus", "Opus 5.6")), currentModelId = "opus"),
    )
    private val newTask = PickerFakes.newChat.copy(
        picker = picker,
        draft = ComposerDraft(),
        branch = "main",
        workspace = LauncherWorkspace(),
        connectors = listOf(LauncherConnector("linear", "Linear"), LauncherConnector("github", "GitHub"), LauncherConnector("sentry", "Sentry")),
    )
    private val chat = PickerFakes.idle.copy(picker = picker, context = ContextMeter(used = 84_000, size = 200_000))
    private val photo = MenuFakes.attachments.draft.attachments.filterIsInstance<PendingAttachment.Image>()
    private val levels = List(VOICE_BARS) { i -> listOf(0.2f, 0.5f, 0.9f, 0.35f, 0.7f)[i % 5] }

    /** The words of Home behind the composer, so the dim shows. */
    @Composable
    private fun Home(state: LauncherUiState, open: Boolean, voice: VoicePhase = VoicePhase.Idle) {
        Column(Modifier.fillMaxSize()) {
            Column(Modifier.weight(1f).padding(start = 28.dp)) {
                repeat(40) { Text("Fix the flaky login test $it", style = TroupeTheme.typography.body, color = TroupeTheme.colors.foreground) }
            }
            HomeComposer(state, onEvent = {}, voice = StaticVoiceInput(voice, PickerFakes.dictationLanguages), opening = rememberComposerOpening(open), modifier = Modifier.padding(bottom = 8.dp))
            Box(Modifier.height(64.dp))
        }
    }

    private fun home(name: String, state: LauncherUiState, open: Boolean, dark: Boolean = true, scale: Float = 1f, voice: VoicePhase = VoicePhase.Idle) =
        capture(name, dark, scale) { Home(state, open, voice) }

    private fun chat(name: String, state: ComposerUiState, open: Boolean, dark: Boolean = true, scale: Float = 1f, voice: VoicePhase = VoicePhase.Idle) = capture(name, dark, scale) {
        ChatComposer(state, onEvent = {}, voice = StaticVoiceInput(voice, PickerFakes.dictationLanguages), opening = rememberComposerOpening(open))
    }

    private val text = newTask.copy(draft = ComposerDraft("Make the header stick on small screens, like in @settings.tsx", attachments = photo, selectionStart = 0, selectionEnd = 0))
    private val listening = VoicePhase.Listening(elapsedMs = 7_000L, levels = levels)

    @Test fun homeRest() = home("home-a-now", newTask, open = false)
    @Test fun homeRestLight() = home("home-a-now-light", newTask, open = false, dark = false)
    @Test fun homeOpen() = home("c1-open", newTask, open = true)
    @Test fun homeOpenLight() = home("c1-open-light", newTask, open = true, dark = false)
    @Test fun homeText() = home("c1-text", text, open = true)
    @Test fun homeTextLight() = home("c1-text-light", text, open = true, dark = false)
    @Test fun homeVoice() = home("c-voice", newTask, open = true, voice = listening)
    @Test fun homeVoiceLight() = home("c-voice-light", newTask, open = true, dark = false, voice = listening)
    @Test fun chatRest() = chat("c-chat", chat, open = false)
    @Test fun chatRestLight() = chat("c-chat-light", chat, open = false, dark = false)
    @Test fun chatOpen() = chat("c-chat-open", chat, open = true)
    @Test fun chatOpenLight() = chat("c-chat-open-light", chat, open = true, dark = false)

    @Test fun workingRest() = chat("c-work", chat.copy(busy = true), open = false)
    @Test fun workingSteer() = chat("c-steer", chat.copy(busy = true, canSteer = true, draft = ComposerDraft("Use 429, not 503")), open = true)
    @Test fun workingSteerLight() = chat("c-steer-light", chat.copy(busy = true, canSteer = true, draft = ComposerDraft("Use 429, not 503")), open = true, dark = false)
    @Test fun wordsUnderARequest() =
        chat("d-type-open", ComposerFakes.approval.copy(picker = picker, context = chat.context, draft = ComposerDraft("Only check the pages I changed")), open = true)
    @Test fun nearlyFull() =
        chat("chat-context-full", chat.copy(picker = PickerFakes.bypass, context = ContextMeter(used = 184_000, size = 200_000)), open = true)

    private val longWords = "Make the header stick on small screens and check that every page with its own toolbar still scrolls under it"
    private val long = newTask.copy(
        projectName = "customer-dashboard-frontend-monorepo-web",
        workspace = LauncherWorkspace(branch = "feature/checkout-redesign-with-saved-cards-and-one-tap-pay-02"),
        draft = ComposerDraft(List(9) { longWords }.joinToString("\n"), attachments = MenuFakes.attachments.draft.attachments),
        connectors = newTask.connectors + newTask.connectors.map { it.copy(id = it.id + "2") },
    )

    @Test fun longRest() = home("long-rest", long, open = false)
    @Test fun longOpen() = home("long-open", long, open = true)

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun narrow() = home("c1-text-360", text, open = true)

    @Test fun large() = home("c1-text-200", text, open = true, scale = 2f)

    @Test fun largeRest() = home("home-a-now-200", newTask, open = false, scale = 2f)

    private fun shortPlaceholder() = composeRule.onNodeWithTag("short-placeholder", useUnmergedTree = true)

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun aLineTooShortForItsWordsKeepsTheProject() {
        home("home-a-now-360-200", newTask, open = false, scale = 2f)
        shortPlaceholder().assertIsDisplayed()
    }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun anotherProjectTakesThePlaceOfTheFirst() {
        var state by mutableStateOf(newTask)
        capture("home-a-now-360-200-other", dark = true, scale = 2f) { Home(state, open = false) }
        val before = shortPlaceholder().getUnclippedBoundsInRoot().width
        state = newTask.copy(projectName = "troupe-web-old")
        composeRule.waitForIdle()
        shortPlaceholder().assertIsDisplayed()
        assertTrue(shortPlaceholder().getUnclippedBoundsInRoot().width > before)
    }

    @Test
    fun theProjectStandsInItsSentenceWhereThatFits() {
        home("home-a-now-again", newTask, open = false)
        shortPlaceholder().assertIsNotDisplayed()
    }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun largeAndNarrowChat() = chat("c-steer-360-200", chat.copy(busy = true, canSteer = true, draft = ComposerDraft("Use 429, not 503")), open = true, scale = 2f)

    @Test
    @Config(qualifiers = "w640dp-h300dp-land-xhdpi")
    fun low() = home("c1-text-300-high", text, open = true)
}
