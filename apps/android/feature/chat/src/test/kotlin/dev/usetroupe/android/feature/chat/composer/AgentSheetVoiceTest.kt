package dev.usetroupe.android.feature.chat.composer

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertWidthIsAtLeast
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.dp
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performSemanticsAction
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The agent sheet (chat spec v2 B1-B3) and dictation (H1-H3) as a user drives them. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class AgentSheetVoiceTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<ComposerEvent>()

    private fun show(state: ComposerUiState, voice: VoicePhase = VoicePhase.Idle) = composeRule.setContent {
        TroupeTheme(dark = true, reducedMotion = true) {
            ComposerScreen(state, onEvent = { events += it }, voice = StaticVoiceInput(voice))
        }
    }

    private fun tap(tag: String) = composeRule.onNodeWithTag(tag, useUnmergedTree = true).performSemanticsAction(SemanticsActions.OnClick)

    @Test
    fun readyAgentsAreOnTheRootAndTheMissingOneIsBehindMore() {
        show(PickerFakes.agentPicker)
        PickerFakes.agents.filter { it.group == AgentGroup.Ready }.forEach {
            composeRule.onNodeWithTag("picker-agent-${it.id}", useUnmergedTree = true).assertExists()
        }
        composeRule.onNodeWithTag("picker-agent-devin", useUnmergedTree = true).assertDoesNotExist()
        tap("picker-more-agents")
        assertEquals(listOf<ComposerEvent>(ComposerEvent.Picker(ModelPickerEvent.OpenMoreAgents)), events)
    }

    @Test
    fun anArmedSwitchReadsArrowAgentThenNextMessageInPlaceOfTheEffort() {
        show(PickerFakes.armed)
        composeRule.onAllNodesWithText("\u2192 Codex", useUnmergedTree = true).assertCountEquals(1)
        composeRule.onAllNodesWithText("\u00B7 next message", useUnmergedTree = true).assertCountEquals(1)
        composeRule.onAllNodesWithText("\u00B7 High", useUnmergedTree = true).assertCountEquals(0)
    }

    /** Native graphics: the legacy mode measures text as one pixel per character. */
    @Test
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun aNarrowPillKeepsTheArmedAgentAndCutsTheNote() {
        composeRule.setContent {
            TroupeTheme(dark = true, reducedMotion = true) {
                Box(Modifier.width(150.dp)) { ModelPill(PickerFakes.armed.picker.copy(label = "\u2192 Fake Second"), onClick = {}) }
            }
        }
        composeRule.onNodeWithText("\u2192 Fake Second", useUnmergedTree = true).assertWidthIsAtLeast(80.dp)
    }

    @Test
    fun theMoreListShowsTheMissingAgentUnderItsGroup() {
        show(PickerFakes.agentPickerMore)
        composeRule.onNodeWithTag("picker-agent-devin", useUnmergedTree = true).assertExists()
        composeRule.onAllNodesWithText("Not installed", useUnmergedTree = true).assertCountEquals(1)
    }

    @Test
    fun theCurrentAgentOpensItsModelsAndAnotherAgentIsPicked() {
        show(PickerFakes.agentPicker)
        tap("picker-agent-claude")
        tap("picker-agent-codex")
        assertEquals(
            listOf<ComposerEvent>(ComposerEvent.Picker(ModelPickerEvent.OpenModels), ComposerEvent.Picker(ModelPickerEvent.PickAgent("codex"))),
            events,
        )
    }

    @Test
    fun effortIsASegmentAndModeOpensItsList() {
        show(PickerFakes.agentPicker)
        composeRule.onNodeWithTag("picker-segment-thought_level", useUnmergedTree = true).assertExists()
        tap("picker-mode")
        assertEquals(listOf<ComposerEvent>(ComposerEvent.Picker(ModelPickerEvent.OpenOption("mode"))), events)
    }

    @Test
    fun theModeListOffersEveryModeAndBypassAsksFirst() {
        show(PickerFakes.agentPickerModes)
        listOf("default", "acceptEdits", "plan", "bypassPermissions").forEach {
            composeRule.onNodeWithTag("picker-choice-$it", useUnmergedTree = true).assertExists()
        }
        tap("picker-choice-bypassPermissions")
        assertEquals(listOf<ComposerEvent>(ComposerEvent.Picker(ModelPickerEvent.RequestBypass("mode", "bypassPermissions"))), events)
    }

    @Test
    fun theModelListSearchesAndPicks() {
        show(PickerFakes.agentPickerModels)
        composeRule.onNodeWithTag("picker-search", useUnmergedTree = true).assertExists()
        composeRule.onAllNodesWithText(MODEL_PICK_NOTE, useUnmergedTree = true).assertCountEquals(1)
    }

    @Test
    fun useDropsTheDictatedWordsIntoTheDraftWithoutSending() {
        show(PickerFakes.idle.copy(draft = ComposerDraft("Now")), VoicePhase.Listening(text = "run the tests"))
        composeRule.onNodeWithTag("voice-wave", useUnmergedTree = true).assertExists()
        tap("voice-use")
        assertEquals(listOf<ComposerEvent>(ComposerEvent.DraftChanged(ComposerDraft("Now run the tests"))), events)
        assertTrue(events.none { it == ComposerEvent.Send })
    }

    @Test
    fun newChatDictatesInTheSamePanel() = launcherDictates { voice, onEvent ->
        NewChatLauncherScreen(spoken, onEvent, autoFocus = false, voice = voice)
    }

    @Test
    fun homeDictatesInTheSamePanel() = launcherDictates { voice, onEvent ->
        HomeComposer(spoken, onEvent, placeholder = "Start a task", voice = voice)
    }

    private val spoken = PickerFakes.newChat.copy(draft = ComposerDraft("Now"))

    private fun launcherDictates(screen: @Composable (VoiceInput, (LauncherEvent) -> Unit) -> Unit) {
        val asked = mutableListOf<LauncherEvent>()
        val voice = StaticVoiceInput(VoicePhase.Listening(text = "run the tests"), PickerFakes.dictationLanguages)
        composeRule.setContent { TroupeTheme(dark = true, reducedMotion = true) { screen(voice) { asked += it } } }
        composeRule.onNodeWithText("run the tests", useUnmergedTree = true).assertExists()
        composeRule.onAllNodesWithText("ID", useUnmergedTree = true).assertCountEquals(1)
        tap("voice-use")
        assertEquals(listOf<LauncherEvent>(LauncherEvent.DraftChanged(ComposerDraft("Now run the tests"))), asked)
    }

    /** A recognizer the test can watch: the calls it got, in order. */
    private class RecordingVoice(override val phase: VoicePhase, override val languages: VoiceLanguages) : VoiceInput {
        val calls = mutableListOf<String>()
        override fun start() = call("start")
        override fun cancel() = call("cancel")
        override fun use(): String = ""
        override fun allow() = call("allow")
        override fun retry() = call("retry")
        override fun showLanguages() = call("showLanguages")
        override fun pick(tag: String) = call("pick $tag")
        override fun download(tag: String) = call("download $tag")
        private fun call(name: String) { calls += name }
    }

    private fun dictate(voice: VoiceInput) = composeRule.setContent {
        TroupeTheme(dark = true, reducedMotion = true) { ComposerScreen(PickerFakes.idle, onEvent = { events += it }, voice = voice) }
    }

    @Test
    fun theLanguageChipOpensTheSheetAndAPickClosesIt() {
        val voice = RecordingVoice(VoicePhase.Listening(), PickerFakes.dictationLanguages)
        dictate(voice)
        composeRule.onAllNodesWithText("ID", useUnmergedTree = true).assertCountEquals(1)
        tap("voice-language")
        composeRule.waitForIdle()
        tap("voice-language-en-US")
        composeRule.mainClock.advanceTimeBy(1_000)
        assertEquals(listOf("showLanguages", "pick en-US"), voice.calls)
        composeRule.onNodeWithTag("voice-language-en-US", useUnmergedTree = true).assertDoesNotExist()
    }

    @Test
    fun thePartialWordsAreOnScreenWhileListening() {
        show(PickerFakes.idle, VoicePhase.Listening(text = "Buka file", partial = "composer"))
        composeRule.onNodeWithText("Buka file composer", useUnmergedTree = true).assertExists()
    }

    @Test
    fun aProblemSaysWhatHappenedAndKeepsTheRow() {
        val voice = RecordingVoice(VoicePhase.Listening(problem = VoiceProblem.NoSpeech), PickerFakes.dictationLanguages)
        dictate(voice)
        composeRule.onNodeWithText("No speech heard.", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithTag("voice-use").assertIsNotEnabled()
        composeRule.onNodeWithTag("voice-cancel").assertExists()
        tap("voice-action")
        assertEquals(listOf("retry"), voice.calls)
    }

    @Test
    fun aRefusedMicShowsTheBannerWithAllow() {
        show(PickerFakes.idle, VoicePhase.Blocked)
        composeRule.onNodeWithTag("voice-allow", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithTag("composer-mic", useUnmergedTree = true).assertExists()
    }

    @Test
    fun theMicHidesWithoutARecognizer() {
        show(PickerFakes.idle, VoicePhase.Unavailable)
        composeRule.onAllNodesWithTag("composer-mic", useUnmergedTree = true).assertCountEquals(0)
    }

    @Test
    fun theWorkingComposerShowsStopAndTheSteerPlaceholder() {
        show(PickerFakes.working)
        composeRule.onNodeWithTag("composer-stop", useUnmergedTree = true).assertExists()
        composeRule.onAllNodesWithText("Steer or queue a message", useUnmergedTree = true).assertCountEquals(1)
    }
}
