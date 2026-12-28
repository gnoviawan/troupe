package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The agent sheet (chat spec v2 B1-B3) and dictation (H1-H3) as a user drives them. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class AgentSheetVoiceTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val events = mutableListOf<ComposerEvent>()

    private fun show(state: ComposerUiState, voice: VoicePhase = VoicePhase.Idle) = composeRule.setContent {
        TroupeTheme(dark = true, reducedMotion = true) {
            ComposerScreen(state, onEvent = { events += it }, voice = StaticVoiceInput(voice), opening = rememberComposerOpening(open = true))
        }
    }

    private fun tap(tag: String) = composeRule.onNodeWithTag(tag, useUnmergedTree = true).performSemanticsAction(SemanticsActions.OnClick)

    @Test
    fun readyAgentsAreOnTheRootAndThePlusLeadsToTheAgentsPage() {
        show(PickerFakes.agentPicker)
        PickerFakes.agents.filter { it.group == AgentGroup.Ready }.forEach {
            composeRule.onNodeWithTag("picker-agent-${it.id}", useUnmergedTree = true).assertExists()
        }
        composeRule.onNodeWithTag("picker-agent-devin", useUnmergedTree = true).assertDoesNotExist()
        tap("picker-more-agents")
        assertEquals(listOf<ComposerEvent>(ComposerEvent.Picker(ModelPickerEvent.OpenAgents)), events)
    }

    @Test
    fun anArmedSwitchReadsArrowAgentThenNextMessageInPlaceOfTheEffort() {
        show(PickerFakes.armed)
        composeRule.onAllNodesWithText("\u2192 Codex", useUnmergedTree = true).assertCountEquals(1)
        composeRule.onAllNodesWithText("next message", useUnmergedTree = true).assertCountEquals(1)
        composeRule.onAllNodesWithText("High", useUnmergedTree = true).assertCountEquals(0)
        composeRule.onNodeWithTag("mode-picker", useUnmergedTree = true).assertDoesNotExist()
    }

    @Test
    fun beforeAChatThePlusHasTheAgentsThatCanStartAndTheWayToTheOthers() {
        show(ComposerUiState(picker = PickerFakes.agentPickerMore.picker))
        composeRule.onNodeWithTag("picker-agent-devin", useUnmergedTree = true).assertDoesNotExist()
        tap("picker-agent-cline")
        tap("picker-open-agents")
        assertEquals(listOf<ComposerEvent>(ComposerEvent.Picker(ModelPickerEvent.PickAgent("cline")), ComposerEvent.Picker(ModelPickerEvent.OpenAgents)), events)
    }

    @Test
    fun theAccountRowOpensTheAccounts() {
        show(PickerFakes.agentPicker)
        composeRule.onNodeWithText("Work account").performSemanticsAction(SemanticsActions.OnClick)
        assertEquals(listOf<ComposerEvent>(ComposerEvent.Picker(ModelPickerEvent.OpenAccounts)), events)
    }

    @Test
    fun anAgentThatCannotStartOffersItsSetup() {
        show(ComposerUiState(picker = PickerFakes.agentPickerInstall.picker))
        tap("picker-agent-hint")
        assertEquals(listOf<ComposerEvent>(ComposerEvent.Picker(ModelPickerEvent.OpenAgents)), events)
    }

    @Test
    fun anAgentAndAModelAreBothOneTapOnTheSheet() {
        show(PickerFakes.agentPicker)
        tap("picker-agent-claude")
        tap("picker-agent-codex")
        tap("picker-model-opus")
        assertEquals(
            "the agent in use does nothing",
            listOf<ComposerEvent>(ComposerEvent.Picker(ModelPickerEvent.PickAgent("codex")), ComposerEvent.Picker(ModelPickerEvent.SelectModel("opus"))),
            events,
        )
    }

    @Test
    fun effortAndUsageAreOnTheSheetAndCompactAsksTheAgent() {
        show(PickerFakes.agentPicker)
        composeRule.onNodeWithTag("picker-segment-thought_level", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithText("Work account", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithText("5-hour limit, 71% used, resets 18:40", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithText("Compact").performSemanticsAction(SemanticsActions.OnClick)
        assertEquals(listOf(ComposerEvent.Picker(ModelPickerEvent.Close), ComposerEvent.Compact), events)
    }

    @Test
    fun whatNobodyKnowsIsNotOnTheSheet() {
        show(PickerFakes.agentPickerNoUsage)
        composeRule.onNodeWithTag("picker-account", useUnmergedTree = true).assertDoesNotExist()
        composeRule.onNodeWithTag("picker-context", useUnmergedTree = true).assertDoesNotExist()
    }

    @Test
    fun anAgentThatTakesOverNextHasNoModelsYet() {
        show(PickerFakes.agentPickerArmed)
        composeRule.onNodeWithTag("picker-model-opus", useUnmergedTree = true).assertDoesNotExist()
        composeRule.onNodeWithText("Codex takes over with your next message and starts with its own model and mode. Tap Claude Code to stay with it.").assertExists()
        tap("picker-agent-claude")
        assertEquals(listOf<ComposerEvent>(ComposerEvent.Picker(ModelPickerEvent.PickAgent("claude"))), events)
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
    fun onlyALongModelListHasASearch() {
        var state by mutableStateOf(PickerFakes.agentPicker)
        composeRule.setContent { TroupeTheme(dark = true, reducedMotion = true) { ComposerScreen(state, onEvent = {}) } }
        composeRule.onNodeWithTag("picker-search", useUnmergedTree = true).assertDoesNotExist()
        state = PickerFakes.agentPickerMany
        composeRule.onNodeWithTag("picker-search", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithTag("picker-model-m33", useUnmergedTree = true).assertDoesNotExist()
        composeRule.onNodeWithText("All 40 models").performSemanticsAction(SemanticsActions.OnClick)
        composeRule.onNodeWithTag("picker-model-m33", useUnmergedTree = true).assertExists()
        state = state.copy(picker = state.picker.copy(query = "33"))
        composeRule.onNodeWithTag("picker-model-m33", useUnmergedTree = true).assertExists()
        composeRule.onNodeWithTag("picker-model-m1", useUnmergedTree = true).assertDoesNotExist()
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
    fun homeDictatesInTheSamePanel() {
        val asked = mutableListOf<LauncherEvent>()
        val voice = StaticVoiceInput(VoicePhase.Listening(text = "run the tests"), PickerFakes.dictationLanguages)
        composeRule.setContent { TroupeTheme(dark = true, reducedMotion = true) { HomeComposer(PickerFakes.newChat.copy(draft = ComposerDraft("Now")), onEvent = { asked += it }, voice = voice) } }
        composeRule.onNodeWithText("run the tests", useUnmergedTree = true).assertExists()
        composeRule.onAllNodesWithText("ID", useUnmergedTree = true).assertCountEquals(1)
        tap("voice-use")
        assertEquals(listOf<LauncherEvent>(LauncherEvent.DraftChanged(ComposerDraft("Now run the tests"))), asked)
    }

    @Test
    fun wordsAreHandedOverWithTheirStayBeforeThePhoneTurns() {
        val page = object : LifecycleOwner {
            override val lifecycle = LifecycleRegistry.createUnsafe(this)
        }
        page.lifecycle.currentState = Lifecycle.State.RESUMED
        val asked = mutableListOf<LauncherEvent>()
        val stay = Any()
        val voice = StaticVoiceInput(VoicePhase.Listening(text = "run the", partial = "tests"), PickerFakes.dictationLanguages)
        composeRule.setContent {
            CompositionLocalProvider(LocalLifecycleOwner provides page) {
                TroupeTheme(dark = true, reducedMotion = true) { HomeComposer(PickerFakes.newChat.copy(draft = ComposerDraft("Now"), stay = stay), onEvent = { asked += it }, voice = voice) }
            }
        }
        composeRule.runOnIdle { page.lifecycle.handleLifecycleEvent(Lifecycle.Event.ON_STOP) }
        composeRule.waitForIdle()
        assertEquals(listOf<LauncherEvent>(LauncherEvent.Spoken("run the tests", stay)), asked)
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
    fun theWorkingComposerShowsStopAndSaysTheMessageWaits() {
        show(PickerFakes.working)
        composeRule.onNodeWithTag("composer-stop", useUnmergedTree = true).assertExists()
        composeRule.onAllNodesWithText("Queue a message", useUnmergedTree = true).assertCountEquals(1)
    }
}
