package dev.usetroupe.android.feature.chat.composer

import android.view.View
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.test.assertContentDescriptionEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.Density
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.shiftsWhen
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The model sheet as somebody uses it: what a tap does, and what never moves. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xhdpi")
class ModelSheetTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var state by mutableStateOf(ComposerUiState(picker = ModelSheetFakes.devin))
    private val events = mutableListOf<ModelPickerEvent>()
    private lateinit var view: View
    private lateinit var back: OnBackPressedDispatcher

    private fun show(picker: ModelPickerState, still: Boolean = true, text: Float = 1f, context: ContextMeter? = null) {
        state = ComposerUiState(picker = picker, context = context)
        composeRule.setContent {
            view = LocalView.current
            back = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, text)) {
                TroupeTheme(dark = true, reducedMotion = still) {
                    ComposerScreen(
                        state,
                        onEvent = {
                            if (it is ComposerEvent.Picker) events += it.event
                            state = state.reduce(it)
                        },
                        opening = rememberComposerOpening(open = true),
                    )
                }
            }
        }
        composeRule.waitForIdle()
    }

    private fun node(tag: String) = composeRule.onNodeWithTag(tag, useUnmergedTree = true)

    private fun place(tag: String): Rect = node(tag).fetchSemanticsNode().boundsInRoot

    private fun there(tag: String) = composeRule.onAllNodes(hasTestTag(tag), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()

    /** A word of the effort: the chip under the sheet says it too. */
    private fun level(word: String) = composeRule.onNode(hasText(word) and hasAnyAncestor(hasTestTag("picker-effort")))

    private fun tapWord(word: String) = composeRule.onNodeWithText(word).performClick()

    private fun keyboard(dp: Int) {
        composeRule.runOnIdle {
            ViewCompat.dispatchApplyWindowInsets(
                view,
                WindowInsetsCompat.Builder()
                    .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, dp * 2))
                    .setVisible(WindowInsetsCompat.Type.ime(), dp > 0)
                    .build(),
            )
        }
        composeRule.waitForIdle()
    }

    @Test
    fun withTwoHundredModelsTheEffortIsThereWithoutScrolling() {
        show(ModelSheetFakes.twoHundred)
        node("picker-effort").assertIsDisplayed()
        level("High").assertIsDisplayed().assertIsSelected()
        node("picker-model-m150").assertIsDisplayed()
        val list = place("picker-models")
        val picked = (place("picker-model-m150").center.y - list.top) / list.height
        assertTrue("the picked one stands at $picked of the list", picked in 0.25f..0.5f)
    }

    @Test
    fun aModelLeavesTheSheetOpenAndAnEffortClosesIt() {
        show(ModelSheetFakes.devin)
        node("picker-model-SWE-2").performClick()
        assertTrue(state.picker.sheetOpen)
        node("picker-model-SWE-2").assertIsSelected()
        node("picker-effort").assertIsDisplayed()

        level("Max").performClick()
        composeRule.waitForIdle()
        assertFalse(state.picker.sheetOpen)
        assertEquals(listOf(ModelPickerEvent.SelectModel("SWE-2"), ModelPickerEvent.SetOption("effort", "max"), ModelPickerEvent.Close), events)
    }

    @Test
    fun anEffortIsSeenToMoveBeforeTheSheetGoes() {
        show(ModelSheetFakes.devin, still = false)
        composeRule.mainClock.autoAdvance = false
        level("Max").performClick()
        composeRule.mainClock.advanceTimeBy(200)
        assertTrue("after 200 ms it is still there", state.picker.sheetOpen)
        composeRule.mainClock.advanceTimeBy(200)
        assertFalse("after 400 ms it is gone", state.picker.sheetOpen)
    }

    @Test
    fun aTapAfterTheEffortKeepsTheSheet() {
        show(ModelSheetFakes.devin, still = false)
        composeRule.mainClock.autoAdvance = false
        level("Max").performClick()
        composeRule.mainClock.advanceTimeBy(100)
        node("picker-model-SWE-2").performClick()
        composeRule.mainClock.advanceTimeBy(1_000)
        assertTrue(state.picker.sheetOpen)
    }

    @Test
    fun whatIsPickedAlreadyClosesTheSheet() {
        show(ModelSheetFakes.devin)
        node("picker-model-SWE-2.1").performClick()
        composeRule.runOnIdle { state = state.copy(picker = ModelSheetFakes.devin) }
        composeRule.waitForIdle()
        level("High").performClick()
        composeRule.waitForIdle()
        assertEquals(listOf<ModelPickerEvent>(ModelPickerEvent.Close, ModelPickerEvent.Close), events)
    }

    @Test
    fun otherSettingsKeepTheSheet() {
        show(ModelSheetFakes.moreSettings)
        composeRule.onNodeWithText("Ultracode off, Agent Default").assertIsDisplayed()
        node("picker-more-settings").performClick()
        node("picker-toggle-ultracode").performClick()
        tapWord("Reviewer")
        composeRule.runOnIdle { back.onBackPressed() }
        composeRule.onNodeWithText("Ultracode on, Agent Reviewer").assertIsDisplayed()
        assertTrue(state.picker.sheetOpen)
        assertEquals(
            listOf(
                ModelPickerEvent.OpenSettings,
                ModelPickerEvent.ToggleOption("ultracode", true),
                ModelPickerEvent.SetOption("agent", "reviewer"),
                ModelPickerEvent.Back,
            ),
            events,
        )
    }

    @Test
    fun aLongChoiceOpensItsValuesBesideTheAgents() {
        val style = ModelSheetFakes.choice("style", "Output style", "default", "Default", "Explanatory", "Learning", "Concise")
        show(ModelSheetFakes.claude.copy(settings = ModelSettings.Offered(ModelSheetFakes.effort("high", "Low", "High"), listOf(style))))
        val rail = place("picker-agent-claude")
        node("picker-option-style").performClick()
        assertEquals(rail, place("picker-agent-claude"))
        composeRule.onNodeWithText("Output style").assertIsDisplayed()
        node("picker-choice-concise").performClick()
        node("picker-option-style").assertIsDisplayed()
        assertEquals("concise", (state.picker.settings.otherSettings.single() as AgentOption.Choice).value)
    }

    @Test
    fun theFrameTheAgentsTheHeaderAndTheEffortNeverMove() {
        show(ModelSheetFakes.devin)
        fun still() = listOf("picker-agents", "picker-header", "picker-effort", "picker-agent-claude", "picker-agent-opencode", "picker-recent").associateWith(::place)
        val before = still()
        val sheet = composeRule.onNodeWithContentDescription("Close").fetchSemanticsNode().boundsInRoot
        (ModelSheetFakes.all - "failed").forEach { (name, picker) ->
            composeRule.runOnIdle { state = ComposerUiState(picker = picker) }
            composeRule.waitForIdle()
            assertEquals(name, before, still())
            assertEquals(name, sheet, composeRule.onNodeWithContentDescription("Close").fetchSemanticsNode().boundsInRoot)
        }
        assertEquals("72% of 915 dp is more than the 600 dp it may be", 915f - 600f, sheet.top / 2, 1f)
    }

    @Test
    fun theFrameAndTheAgentsStandForAnAgentThatHasNoModelsToShow() {
        show(ModelSheetFakes.claude)
        val tabs = listOf("picker-agents", "picker-agent-claude", "picker-header").associateWith(::place)
        listOf(ModelSheetFakes.armed, ModelSheetFakes.failed, ModelSheetFakes.claude.copy(path = listOf(ModelSheetRoute.MoreAgents))).forEach {
            composeRule.runOnIdle { state = ComposerUiState(picker = it) }
            composeRule.waitForIdle()
            assertEquals(tabs, tabs.keys.associateWith(::place))
            assertFalse("nothing to set without models", there("picker-effort"))
        }
    }

    @Test
    fun theAnswerForAModelMovesNothing() {
        // The chip under the sheet says the model too, so it keeps one word here.
        fun of(picker: ModelPickerState) = ComposerUiState(picker = picker.copy(label = "Any model"))
        show(of(ModelSheetFakes.asking).picker)
        assertEquals(emptyList<String>(), composeRule.shiftsWhen { state = of(ModelSheetFakes.devinThreeLevels) })
        assertEquals(emptyList<String>(), composeRule.shiftsWhen { state = of(ModelSheetFakes.devinNothing) })
    }

    @Test
    fun whileAModelIsAskedItsOtherSettingStaysToLookAt() {
        show(ModelSheetFakes.devin)
        assertEquals(emptyList<String>(), composeRule.shiftsWhen(except = { it.startsWith("SWE-2") }) { state = ComposerUiState(picker = ModelSheetFakes.asking) })
        composeRule.onNodeWithText("Speed").assertIsDisplayed()
        composeRule.onNodeWithText("Ultrafast").assertIsNotEnabled().performClick()
        assertEquals(emptyList<ModelPickerEvent>(), events)
        composeRule.runOnIdle { state = ComposerUiState(picker = ModelSheetFakes.devinThreeLevels) }
        composeRule.onNodeWithText("Ultrafast").assertIsEnabled()
    }

    @Test
    fun aModelWithoutLevelsSaysSoAndSoDoesAnAgentWithoutAny() {
        show(ModelSheetFakes.openCode)
        composeRule.onNodeWithText("This model has no effort levels").assertIsDisplayed()
        composeRule.runOnIdle { state = ComposerUiState(picker = ModelSheetFakes.cursor) }
        composeRule.onNodeWithText("Cursor sets the effort itself").assertIsDisplayed()
        composeRule.runOnIdle { state = ComposerUiState(picker = ModelSheetFakes.settingsFailed) }
        composeRule.onNodeWithText("The computer did not answer.").assertIsDisplayed()
        tapWord("Try again")
        assertEquals(listOf<ModelPickerEvent>(ModelPickerEvent.AskSettings), events)
    }

    @Test
    fun sevenLevelsOpenWithThePickedOneInView() {
        show(ModelSheetFakes.openCodeSevenLevels)
        level("Default").assertIsDisplayed().assertIsSelected()
        val word = level("Default").fetchSemanticsNode().boundsInRoot
        assertTrue("$word", word.right <= place("picker-effort").right)
    }

    @Test
    fun aRecentPickTakesOneTapAndSetsAllThree() {
        show(ModelSheetFakes.devin)
        val tab = place("picker-recent")
        node("picker-recent").performClick()
        node("picker-recent").assertIsSelected()
        assertEquals(tab, place("picker-recent"))
        assertFalse("each line has its level", there("picker-effort"))
        node("picker-recent-claude-Haiku 5.5").performClick()
        composeRule.waitForIdle()
        assertEquals(listOf(ModelPickerEvent.PickRecent(state.picker.recent[3]), ModelPickerEvent.Close), events)
    }

    @Test
    fun whatIsSetNowIsMarkedAmongTheRecentPicksAndATapOnItOnlyCloses() {
        show(ModelSheetFakes.devin)
        node("picker-recent").performClick()
        node("picker-recent-devin-SWE-2.1").assertIsSelected().assertContentDescriptionEquals("SWE-2.1, High, Devin")
        node("picker-recent-claude-Opus 5.6").assertIsNotSelected()
        node("picker-recent-devin-SWE-2.1").performClick()
        assertEquals(listOf<ModelPickerEvent>(ModelPickerEvent.Close), events)
    }

    @Test
    fun aNameIsDrawnWithoutItsEffortAndSpokenWhole() {
        val glm = ModelChoice("glm", "GLM-5.2 High", drawn = "GLM-5.2", lastEffort = "Low")
        show(ModelSheetFakes.devin.copy(models = ModelListState.Loaded(listOf(ModelChoice("swe", "SWE-2.1"), glm), "swe")))
        composeRule.onNodeWithText("GLM-5.2").assertIsDisplayed()
        node("picker-model-glm").assertContentDescriptionEquals("GLM-5.2 High, Low")
    }

    @Test
    fun theClockIsNotThereForOneThing() {
        show(ModelSheetFakes.devin.copy(recent = ModelSheetFakes.devin.recent.take(1)))
        assertFalse(there("picker-recent"))
    }

    @Test
    fun theSearchTakesTheHeadersPlaceAndFindsFoldedNames() {
        show(ModelSheetFakes.devin)
        val header = place("picker-header")
        node("picker-find").performClick()
        composeRule.waitForIdle()
        assertEquals(header.height, place("picker-header").height, 0.5f)
        node("picker-search").performTextInput("glm gemini")
        node("picker-model-Fusion (Gemini 4 Neon + GLM-5.2)").assertIsDisplayed()
        assertFalse(there("picker-model-SWE-2"))
        node("picker-effort").assertIsDisplayed()

        composeRule.runOnIdle { back.onBackPressed() }
        composeRule.waitForIdle()
        assertTrue("Back ends the search first", state.picker.sheetOpen)
        assertEquals("", state.picker.query)
        node("picker-model-SWE-2.1").assertIsDisplayed()
        composeRule.runOnIdle { back.onBackPressed() }
        assertFalse(state.picker.sheetOpen)
    }

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun withLittleRoomTheSettingsMakePlaceForTheHitsWhileTheKeyboardIsUp() {
        show(ModelSheetFakes.devin)
        node("picker-effort").assertIsDisplayed()
        node("picker-find").performClick()
        keyboard(300)
        assertFalse(there("picker-effort"))
        node("picker-search").performTextInput("gpt")
        listOf("GPT-6.3 Astra", "GPT-6.2 Astra", "GPT-6 Astra").forEach { node("picker-model-$it").assertIsDisplayed() }
        keyboard(0)
        node("picker-effort").assertIsDisplayed()
    }

    @Test
    fun namesThatAreNearlyTheSameFoldIntoOneLine() {
        show(ModelSheetFakes.devin)
        node("picker-models").performScrollToNode(hasTestTag("picker-family-Fusion"))
        composeRule.onNodeWithText("21", useUnmergedTree = true).assertIsDisplayed()
        node("picker-family-Fusion").performClick()
        node("picker-models").performScrollToNode(hasTestTag("picker-model-Fusion (Gemini 4 Neon + SWE-2 Flash)"))
        node("picker-model-Fusion (Gemini 4 Neon + SWE-2 Flash)").assertIsDisplayed()
    }

    @Test
    fun anAgentThatCannotStartOffersItsSetupInTheListsPlace() {
        show(ModelSheetFakes.openCode)
        val tabs = listOf("picker-agent-claude", "picker-agent-opencode", "picker-more-agents").associateWith(::place)
        composeRule.runOnIdle { state = ComposerUiState(picker = ModelSheetFakes.notSetUp) }
        composeRule.onNodeWithText("Set up Goose").assertIsDisplayed()
        assertEquals("the others stay, and so does the plus", tabs, tabs.keys.associateWith(::place))
        assertTrue(place("picker-recent").bottom <= place("picker-agent-goose").top)
        node("picker-agent-goose").assertIsSelected()
        assertFalse(there("picker-effort"))
    }

    @Test
    fun theHeaderSaysWhatIsLeftOfTheAccountAndLeadsThere() {
        show(ModelSheetFakes.claude)
        composeRule.onNodeWithText("5-hour limit, 71% used, resets 18:40", useUnmergedTree = true).assertIsDisplayed()
        node("picker-account").performClick()
        assertEquals(listOf<ModelPickerEvent>(ModelPickerEvent.OpenAccounts), events)
    }

    @Test
    @Config(qualifiers = "w360dp-h740dp-xhdpi")
    fun withLessRoomTheHeaderLeavesOutTheNameOfTheLimit() {
        show(ModelSheetFakes.claude)
        composeRule.onNodeWithText("71% used, resets 18:40", useUnmergedTree = true).assertIsDisplayed()
    }

    @Test
    fun aRunningChatHasItsContextOverTheSettings() {
        show(ModelSheetFakes.claude, context = ContextMeter(used = 62_000, size = 200_000, canCompact = true))
        composeRule.onNodeWithText("62k of 200k used", useUnmergedTree = true).assertIsDisplayed()
        assertTrue(place("picker-context").bottom <= place("picker-toggle-ultracode").top)
        composeRule.onNodeWithText("Compact").performClick()
        assertFalse(state.picker.sheetOpen)
    }

    @Test
    fun atTwiceTheTextSizeEverythingIsStillThere() {
        show(ModelSheetFakes.claude, text = 2f)
        listOf("picker-effort", "picker-model-Opus 5.6", "picker-toggle-ultracode", "picker-more-agents", "picker-find").forEach { node(it).assertIsDisplayed() }
        level("High").assertIsDisplayed()
    }

    @Test
    @Config(qualifiers = "w360dp-h480dp-xhdpi")
    fun aShortWindowShowsThreeModelsAndEverythingUnderThem() {
        show(ModelSheetFakes.devin)
        listOf("Adaptive", "SWE-2.1", "SWE-2.1 Priority").forEach { node("picker-model-$it").assertIsDisplayed() }
        node("picker-effort").assertIsDisplayed()
        composeRule.onNodeWithText("Speed").assertIsDisplayed()
        node("picker-agent-devin").assertIsDisplayed()
    }

    @Test
    fun anotherAgentIsOneTapAndEndsTheSearch() {
        show(ModelSheetFakes.devin)
        node("picker-find").performClick()
        node("picker-search").performTextInput("gpt")
        node("picker-agent-codex").performClick()
        composeRule.runOnIdle { state = ComposerUiState(picker = ModelSheetFakes.codex) }
        composeRule.onNodeWithText("Codex").assertIsDisplayed()
        assertFalse(there("picker-search"))
        assertTrue(ModelPickerEvent.PickAgent("codex") in events)
        level("Medium").assertIsSelected()
    }
}
