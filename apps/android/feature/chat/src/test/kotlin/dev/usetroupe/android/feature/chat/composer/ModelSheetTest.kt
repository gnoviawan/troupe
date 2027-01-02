package dev.usetroupe.android.feature.chat.composer

import android.view.View
import androidx.activity.OnBackPressedDispatcher
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.AccessibilityManager
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.platform.ViewConfiguration
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertContentDescriptionEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.shiftsWhen
import dev.usetroupe.android.feature.chat.composer.ModelSheetFakes.page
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

    /** What the phone was told to give somebody who needs longer. */
    private var moreTime: Long? = null

    /** The other tests tap one thing after another with the clock standing still. */
    private var doubleTapMs = 0L

    private fun show(picker: ModelPickerState, still: Boolean = true, text: Float = 1f, context: ContextMeter? = null) {
        state = ComposerUiState(picker = picker, context = context)
        composeRule.setContent {
            view = LocalView.current
            back = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher
            val usual = LocalAccessibilityManager.current
            val timeouts = moreTime?.let { more ->
                object : AccessibilityManager {
                    override fun calculateRecommendedTimeoutMillis(originalTimeoutMillis: Long, containsIcons: Boolean, containsText: Boolean, containsControls: Boolean) = maxOf(originalTimeoutMillis, more)
                }
            }
            val touch = LocalViewConfiguration.current
            CompositionLocalProvider(
                LocalDensity provides Density(LocalDensity.current.density, text),
                LocalAccessibilityManager provides (timeouts ?: usual),
                LocalViewConfiguration provides remember { object : ViewConfiguration by touch { override val doubleTapTimeoutMillis get() = doubleTapMs } },
            ) {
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

    private fun level(value: String) = node("picker-choice-$value")

    /** What a tap changed is in the composition; the clock has not moved. */
    private fun settled() = composeRule.waitForIdle()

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
    fun withTwoHundredModelsEveryLevelIsThereOneTapAfterTheModel() {
        show(ModelSheetFakes.twoHundred)
        node("picker-model-m150").assertIsDisplayed()
        val list = place("picker-models")
        val picked = (place("picker-model-m150").center.y - list.top) / list.height
        assertTrue("the picked one stands at $picked of the list", picked in 0.25f..0.5f)
        node("picker-model-m152").performClick()
        listOf("low", "medium", "high", "xhigh", "max").forEach { level(it).assertIsDisplayed() }
        composeRule.onNodeWithText("Speed").assertIsDisplayed()
    }

    @Test
    fun aModelShowsItsPageAndALevelClosesTheSheet() {
        show(ModelSheetFakes.devin)
        node("picker-model-SWE-2").performClick()
        assertTrue(state.picker.sheetOpen)
        composeRule.onNode(hasText("SWE-2") and hasAnyAncestor(hasTestTag("picker-header"))).assertIsDisplayed()
        level("high").assertIsSelected()

        level("max").performClick()
        settled()
        assertFalse(state.picker.sheetOpen)
        assertEquals(listOf(ModelPickerEvent.SelectModel("SWE-2"), ModelPickerEvent.SetOption("effort", "max"), ModelPickerEvent.Close), events)
    }

    @Test
    fun aModelWithNothingToSetIsPickedAndDone() {
        show(ModelSheetFakes.devin)
        node("picker-model-Adaptive").performClick()
        settled()
        assertEquals(listOf(ModelPickerEvent.SelectModel("Adaptive"), ModelPickerEvent.Close), events)
        assertFalse(state.picker.sheetOpen)
    }

    @Test
    fun aModelWithNothingToSetIsSeenPickedBeforeTheSheetGoes() {
        show(ModelSheetFakes.devin, still = false)
        composeRule.mainClock.autoAdvance = false
        node("picker-model-Adaptive").performClick()
        settled()
        composeRule.mainClock.advanceTimeBy(200)
        assertTrue("after 200 ms it is still there", state.picker.sheetOpen)
        node("picker-model-Adaptive").assertIsSelected()
        composeRule.mainClock.advanceTimeBy(200)
        assertFalse("after 400 ms it is gone", state.picker.sheetOpen)
    }

    @Test
    fun aModelThatTurnsOutToHaveNothingSaysSoAndTheSheetGoes() {
        show(ModelSheetFakes.devin)
        node("picker-model-SWE-2 Flash").performClick()
        composeRule.runOnIdle { state = ComposerUiState(picker = ModelSheetFakes.asking.page()) }
        node("picker-asking").assertIsDisplayed()
        composeRule.runOnIdle { state = ComposerUiState(picker = ModelSheetFakes.devinNothing.page()) }
        composeRule.onNodeWithText("This model has no effort levels").assertIsDisplayed()
        assertTrue(state.picker.sheetOpen)
        composeRule.mainClock.advanceTimeBy(1_000)
        settled()
        assertEquals(listOf(ModelPickerEvent.SelectModel("SWE-2 Flash"), ModelPickerEvent.Close), events)
    }

    @Test
    fun whoNeedsLongerToReadGetsIt() {
        moreTime = 6_000
        show(ModelSheetFakes.devinNothing.page())
        composeRule.mainClock.advanceTimeBy(5_000)
        settled()
        assertTrue(state.picker.sheetOpen)
        composeRule.mainClock.advanceTimeBy(1_500)
        settled()
        assertFalse(state.picker.sheetOpen)
    }

    @Test
    fun whoTouchesTheSheetMeanwhileKeepsIt() {
        show(ModelSheetFakes.devinNothing.page())
        node("picker-nothing").performClick()
        settled()
        composeRule.mainClock.advanceTimeBy(2_000)
        settled()
        assertTrue(state.picker.sheetOpen)
    }

    @Test
    fun whoWentBackMeanwhileKeepsTheSheet() {
        show(ModelSheetFakes.devinNothing.page())
        composeRule.runOnIdle { back.onBackPressed() }
        settled()
        composeRule.mainClock.advanceTimeBy(2_000)
        settled()
        assertTrue(state.picker.sheetOpen)
        node("picker-model-Adaptive").assertIsDisplayed()
    }

    @Test
    fun anEffortIsSeenToMoveBeforeTheSheetGoes() {
        show(ModelSheetFakes.devin.page(), still = false)
        composeRule.mainClock.autoAdvance = false
        level("max").performClick()
        settled()
        composeRule.mainClock.advanceTimeBy(200)
        assertTrue("after 200 ms it is still there", state.picker.sheetOpen)
        composeRule.mainClock.advanceTimeBy(200)
        assertFalse("after 400 ms it is gone", state.picker.sheetOpen)
    }

    @Test
    fun aTapAfterTheEffortKeepsTheSheet() {
        show(ModelSheetFakes.claude.page(), still = false)
        composeRule.mainClock.autoAdvance = false
        level("max").performClick()
        settled()
        composeRule.mainClock.advanceTimeBy(100)
        node("picker-toggle-ultracode").performClick()
        settled()
        composeRule.mainClock.advanceTimeBy(1_000)
        assertTrue(state.picker.sheetOpen)
    }

    @Test
    fun thePickedModelLeadsToItsPageAndThePickedLevelCloses() {
        show(ModelSheetFakes.devin)
        node("picker-model-SWE-2.1").performClick()
        level("high").performClick()
        settled()
        assertEquals(listOf<ModelPickerEvent>(ModelPickerEvent.OpenModel, ModelPickerEvent.Close), events)
    }

    @Test
    fun thePickedModelWithNothingToSetCloses() {
        show(ModelSheetFakes.openCode)
        node("picker-model-Flint 1.1").performClick()
        assertEquals(listOf<ModelPickerEvent>(ModelPickerEvent.Close), events)
    }

    @Test
    fun backFromThePageIsTheListWhereItWasAndThenTheSheetCloses() {
        show(ModelSheetFakes.twoHundred)
        node("picker-model-m152").performClick()
        composeRule.runOnIdle { back.onBackPressed() }
        node("picker-model-m152").assertIsDisplayed().assertIsSelected()
        assertTrue(state.picker.sheetOpen)
        composeRule.runOnIdle { back.onBackPressed() }
        assertFalse(state.picker.sheetOpen)
    }

    @Test
    fun theListSaysWhichModelsHaveMoreToSet() {
        show(ModelSheetFakes.claude)
        fun words(tag: String) = node(tag).fetchSemanticsNode().children.flatMap { it.config.getOrElse(SemanticsProperties.Text) { emptyList() } }.map { it.text }
        assertEquals("the picked one has the level that is set", listOf("Opus 5.6", "High"), words("picker-model-Opus 5.6"))
        assertEquals("another the one it was last used with", listOf("Haiku 5.5", "Low"), words("picker-model-Haiku 5.5"))
    }

    @Test
    fun otherSettingsKeepThePage() {
        show(ModelSheetFakes.everything.page())
        node("picker-toggle-ultracode").performClick()
        node("picker-option-agent").performClick()
        node("picker-choice-reviewer").performClick()
        node("picker-option-agent").assertIsDisplayed()
        composeRule.onNodeWithText("Reviewer").assertIsDisplayed()
        assertTrue(state.picker.sheetOpen)
        assertEquals(
            listOf(ModelPickerEvent.ToggleOption("ultracode", true), ModelPickerEvent.OpenOption("agent"), ModelPickerEvent.SetOption("agent", "reviewer")),
            events,
        )
    }

    @Test
    fun aShortChoiceIsPickedInItsLine() {
        show(ModelSheetFakes.devin.page())
        composeRule.onNode(hasText("Ultrafast") and hasAnyAncestor(hasTestTag("picker-segment-speed"))).performClick()
        assertEquals(listOf<ModelPickerEvent>(ModelPickerEvent.SetOption("speed", "ultrafast")), events)
        assertTrue(state.picker.sheetOpen)
    }

    @Test
    fun sevenLevelsAndTwoOtherSettingsAreThereWithoutScrolling() {
        show(ModelSheetFakes.everything.page())
        val sheet = place("picker-agents").bottom
        listOf("picker-choice-default", "picker-choice-max", "picker-toggle-ultracode", "picker-option-agent").forEach {
            node(it).assertIsDisplayed()
            assertTrue("$it is over the end of the sheet", place(it).bottom <= sheet)
        }
    }

    @Test
    fun onlyOtherSettingsStandWithoutTheWordEffort() {
        show(ModelSheetFakes.onlyOthers.page())
        composeRule.onNodeWithText("Speed").assertIsDisplayed()
        composeRule.onNodeWithText("Effort").assertDoesNotExist()
    }

    @Test
    fun aLongChoiceOpensItsValuesBesideTheAgents() {
        val style = ModelSheetFakes.choice("style", "Output style", "default", "Default", "Explanatory", "Learning", "Concise")
        show(ModelSheetFakes.claude.copy(settings = ModelSettings.Offered(ModelSheetFakes.effort("high", "Low", "High"), listOf(style))).page())
        val rail = place("picker-agent-claude")
        node("picker-option-style").performClick()
        assertEquals(rail, place("picker-agent-claude"))
        composeRule.onNodeWithText("Output style").assertIsDisplayed()
        node("picker-choice-concise").performClick()
        node("picker-option-style").assertIsDisplayed()
        assertEquals("concise", (state.picker.settings.otherSettings.single() as AgentOption.Choice).value)
    }

    @Test
    fun theFrameTheAgentsAndTheHeaderNeverMove() {
        show(ModelSheetFakes.devin)
        fun still() = listOf("picker-agents", "picker-header", "picker-agent-claude", "picker-agent-opencode", "picker-recent", "picker-more-agents").associateWith(::place)
        val before = still()
        val sheet = composeRule.onNodeWithContentDescription("Close").fetchSemanticsNode().boundsInRoot
        ModelSheetFakes.all.forEach { (name, picker) ->
            listOf(picker, picker.page()).forEach { shown ->
                composeRule.runOnIdle { state = ComposerUiState(picker = shown) }
                composeRule.waitForIdle()
                assertEquals("$name ${shown.path}", before, still())
                assertEquals("$name ${shown.path}", sheet, composeRule.onNodeWithContentDescription("Close").fetchSemanticsNode().boundsInRoot)
            }
        }
        assertEquals("72% of 915 dp is more than the 600 dp it may be", 915f - 600f, sheet.top / 2, 1f)
    }

    @Test
    fun aPageMovesNothingBesideIt() {
        // The name and the level are on the page too, at other places.
        val words = { name: String -> name.startsWith("SWE-2.1") || name.startsWith("High") }
        show(ModelSheetFakes.devin)
        assertEquals(emptyList<String>(), composeRule.shiftsWhen(words) { node("picker-model-SWE-2.1").performClick() })
    }

    @Test
    fun theFrameAndTheAgentsStandForAnAgentThatHasNoModelsToShow() {
        show(ModelSheetFakes.claude)
        val tabs = listOf("picker-agents", "picker-agent-claude", "picker-header").associateWith(::place)
        listOf(ModelSheetFakes.armed, ModelSheetFakes.failed, ModelSheetFakes.claude.copy(path = listOf(ModelSheetRoute.MoreAgents))).forEach {
            composeRule.runOnIdle { state = ComposerUiState(picker = it) }
            composeRule.waitForIdle()
            assertEquals(tabs, tabs.keys.associateWith(::place))
        }
    }

    @Test
    fun theAnswerForAModelMovesNothing() {
        // The chip under the sheet says the model too, so it keeps one word here.
        fun of(picker: ModelPickerState) = ComposerUiState(picker = picker.copy(label = "Any model").page())
        show(of(ModelSheetFakes.asking).picker)
        composeRule.onNodeWithText("Effort").assertIsDisplayed()
        assertEquals(emptyList<String>(), composeRule.shiftsWhen { state = of(ModelSheetFakes.devinThreeLevels) })
        assertEquals(emptyList<String>(), composeRule.shiftsWhen { state = of(ModelSheetFakes.asking) })
        assertEquals(emptyList<String>(), composeRule.shiftsWhen { state = of(ModelSheetFakes.devinNothing) })
    }

    @Test
    fun whileAModelIsAskedThereIsNothingToTapOnItsPage() {
        show(ModelSheetFakes.asking.page())
        node("picker-asking").assertIsDisplayed().performClick()
        assertEquals(emptyList<ModelPickerEvent>(), events)
    }

    @Test
    fun whoCouldNotBeAskedIsAskedAgain() {
        show(ModelSheetFakes.settingsFailed)
        node("picker-model-Flint 1.1").performClick()
        composeRule.onNodeWithText("The computer did not answer.").assertIsDisplayed()
        node("picker-settings-retry").performClick()
        assertEquals(listOf<ModelPickerEvent>(ModelPickerEvent.OpenModel, ModelPickerEvent.AskSettings), events)
    }

    @Test
    fun theNameInTheChipLeadsToTheListAndTheLevelToItsPage() {
        val closed = ModelSheetFakes.devin.copy(sheetOpen = false)
        show(closed)
        node("effort-picker").assertContentDescriptionEquals("Effort, High").performClick()
        level("high").assertIsDisplayed().assertIsSelected()
        composeRule.runOnIdle { back.onBackPressed() }
        node("picker-model-SWE-2.1").assertIsDisplayed()
        composeRule.runOnIdle { state = ComposerUiState(picker = closed) }
        node("agent-picker").assertContentDescriptionEquals("Model, SWE-2.1, Devin").performClick()
        node("picker-model-SWE-2.1").assertIsDisplayed()
        assertEquals(listOf(ModelPickerEvent.OpenModel, ModelPickerEvent.Back, ModelPickerEvent.Open), events)
    }

    @Test
    fun eachTargetOfTheChipTakesTheTapsUpToItsEdge() {
        val closed = ModelSheetFakes.devin.copy(sheetOpen = false)
        show(closed)
        node("effort-picker").performTouchInput { click(centerLeft + Offset(1f, 0f)) }
        composeRule.runOnIdle { state = ComposerUiState(picker = closed) }
        node("agent-picker").performTouchInput { click(centerRight - Offset(2f, 0f)) }
        assertEquals(listOf(ModelPickerEvent.OpenModel, ModelPickerEvent.Open), events)
    }

    @Test
    fun thePageOfTheLevelComesUpWithTheSheet() {
        show(ModelSheetFakes.devin.copy(sheetOpen = false), still = false)
        composeRule.mainClock.autoAdvance = false
        node("effort-picker").performClick()
        settled()
        composeRule.mainClock.advanceTimeBy(80)
        assertFalse("no list goes away first", there("picker-models"))
        val left = place("picker-choice-high").left
        composeRule.mainClock.advanceTimeBy(1_000)
        assertEquals("it does not come from the side", place("picker-choice-high").left, left, 0.5f)
    }

    @Test
    fun bothHalvesOfTheChipAreWideEnoughForAFinger() {
        fun chip(picker: ModelPickerState) = ComposerUiState(picker = picker.copy(sheetOpen = false))
        show(chip(ModelSheetFakes.devin.copy(label = "o3", settings = ModelSettings.Offered(ModelSheetFakes.effort("on", "On", "Off")))).picker)
        val (name, level) = place("agent-picker") to place("effort-picker")
        listOf(name, level).forEach {
            assertTrue("$it", it.width >= 88f)
            assertEquals(96f, it.height, 0.5f)
        }
        assertTrue("$name $level", name.right <= level.left)
        composeRule.runOnIdle { state = chip(ModelSheetFakes.cursor) }
        assertFalse("no level, one target", there("effort-picker"))
        node("agent-picker").assertContentDescriptionEquals("Auto. Cursor")
    }

    @Test
    fun aRecentPickTakesOneTapAndSetsAllThree() {
        show(ModelSheetFakes.devin)
        val tab = place("picker-recent")
        node("picker-recent").performClick()
        node("picker-recent").assertIsSelected()
        assertEquals(tab, place("picker-recent"))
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

        composeRule.runOnIdle { back.onBackPressed() }
        composeRule.waitForIdle()
        assertTrue("Back ends the search first", state.picker.sheetOpen)
        assertEquals("", state.picker.query)
        node("picker-model-SWE-2.1").assertIsDisplayed()
        composeRule.runOnIdle { back.onBackPressed() }
        assertFalse(state.picker.sheetOpen)
    }

    @Test
    fun aHitLeadsToItsPageAndBackToTheWholeList() {
        show(ModelSheetFakes.devin)
        node("picker-find").performClick()
        node("picker-search").performTextInput("gpt")
        node("picker-model-GPT-6.3 Astra").performClick()
        level("high").assertIsDisplayed()
        composeRule.runOnIdle { back.onBackPressed() }
        settled()
        assertEquals("", state.picker.query)
        assertFalse(there("picker-search"))
        node("picker-model-GPT-6.3 Astra").assertIsDisplayed().assertIsSelected()
        node("picker-find").assertIsDisplayed()
    }

    @Test
    fun afterASearchTheSheetComesUpAsEver() {
        show(ModelSheetFakes.devin, still = false)
        fun height() = node("picker-agents").fetchSemanticsNode().size.height
        val usual = height()
        fun find(words: String) {
            node("picker-find").performClick()
            node("picker-search").performTextInput(words)
            assertTrue("a search takes all the room", height() > usual)
        }
        fun ways(chip: String, how: String, close: () -> Unit) {
            composeRule.mainClock.autoAdvance = true
            settled()
            close()
            settled()
            composeRule.mainClock.advanceTimeBy(1_000)
            settled()
            assertFalse(how, state.picker.sheetOpen)
            assertFalse(how, there("picker-agents"))

            composeRule.mainClock.autoAdvance = false
            node(chip).performClick()
            settled()
            val frames = mutableListOf<Pair<Int, Boolean>>()
            repeat(20) {
                if (there("picker-agents")) frames += height() to there("picker-search")
                composeRule.mainClock.advanceTimeByFrame()
                settled()
            }
            assertTrue(how, frames.size > 10)
            assertEquals(how, setOf(usual to false), frames.toSet())
            composeRule.mainClock.advanceTimeBy(1_000)
            settled()
        }
        val pull = {
            find("swe")
            composeRule.onNodeWithContentDescription("Close").performClick()
            Unit
        }
        ways("agent-picker", "closed from the search", pull)
        ways("effort-picker", "closed from the search, opened on the level", pull)
        composeRule.runOnIdle { back.onBackPressed() }
        settled()
        ways("agent-picker", "a hit and its level") {
            find("gpt")
            node("picker-model-GPT-6.3 Astra").performClick()
            level("max").performClick()
            settled()
            assertTrue("a level counts right after its page came", ModelPickerEvent.SetOption("effort", "max") in events)
        }
        ways("agent-picker", "a hit with nothing to set") {
            find("adaptive")
            node("picker-model-Adaptive").performClick()
        }
    }

    /** Taps at [at] twice, 250 ms apart, and once more when everything stands still. */
    private fun doubleTapAndOneLater(at: Offset, between: () -> Unit) {
        fun tap() {
            composeRule.onRoot().performTouchInput { click(at) }
            settled()
        }
        composeRule.mainClock.autoAdvance = false
        tap()
        composeRule.mainClock.advanceTimeBy(250)
        settled()
        tap()
        composeRule.mainClock.advanceTimeBy(300)
        settled()
        between()
        tap()
    }

    @Test
    fun theSecondTapOfADoubleTapOnAModelSetsNoLevel() = doubleTapOnAModel(still = false)

    @Test
    fun norDoesItWhereThePageIsThereAtOnce() = doubleTapOnAModel(still = true)

    @Test
    fun theSecondTapOfADoubleTapOnBackOpensNoAccounts() = doubleTapOnBack(still = false)

    @Test
    fun norDoesItWhereTheListIsThereAtOnce() = doubleTapOnBack(still = true)

    private fun doubleTapOnAModel(still: Boolean) {
        doubleTapMs = 300
        show(ModelSheetFakes.devin, still)
        val picked = ModelPickerEvent.SelectModel("SWE-2 Medium Priority")
        // The lines of the page stand half a line lower than those of the list.
        val at = place("picker-model-SWE-2 Medium Priority").center + Offset(0f, 16f)
        doubleTapAndOneLater(at) { assertEquals(listOf<ModelPickerEvent>(picked), events) }
        assertEquals("a tap a moment later counts", 2, events.size)
        assertTrue("${events.last()}", events.last() is ModelPickerEvent.SetOption)
    }

    private fun doubleTapOnBack(still: Boolean) {
        doubleTapMs = 300
        show(ModelSheetFakes.claude.page(), still)
        val arrow = composeRule.onNodeWithContentDescription("Back").fetchSemanticsNode().boundsInRoot.center
        doubleTapAndOneLater(arrow) { assertEquals(listOf<ModelPickerEvent>(ModelPickerEvent.Back), events) }
        assertEquals("a tap a moment later counts", listOf(ModelPickerEvent.Back, ModelPickerEvent.OpenAccounts), events)
    }

    @Test
    @Config(qualifiers = "w360dp-h640dp-xhdpi")
    fun withLittleRoomThreeHitsStandOverTheKeyboard() {
        show(ModelSheetFakes.devin)
        node("picker-find").performClick()
        keyboard(300)
        node("picker-search").performTextInput("gpt")
        listOf("GPT-6.3 Astra", "GPT-6.2 Astra", "GPT-6 Astra").forEach { node("picker-model-$it").assertIsDisplayed() }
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
        val tabs = listOf("picker-recent", "picker-agent-claude", "picker-agent-opencode", "picker-more-agents").associateWith(::place)
        composeRule.runOnIdle { state = ComposerUiState(picker = ModelSheetFakes.notSetUp) }
        composeRule.onNodeWithText("Set up Goose").assertIsDisplayed()
        assertEquals("the others stay, and so do the clock and the plus", tabs, tabs.keys.associateWith(::place))
        assertTrue(place("picker-agent-goose").bottom <= place("picker-recent").top)
        node("picker-agent-goose").assertIsSelected()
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
    fun aRunningChatHasItsContextUnderTheListAndNotOnAPage() {
        show(ModelSheetFakes.claude, context = ContextMeter(used = 62_000, size = 200_000, canCompact = true))
        composeRule.onNodeWithText("62k of 200k used", useUnmergedTree = true).assertIsDisplayed()
        assertTrue(place("picker-models").bottom <= place("picker-context").top)
        node("picker-model-Opus 5.6").performClick()
        assertFalse(there("picker-context"))
        composeRule.runOnIdle { back.onBackPressed() }
        composeRule.onNodeWithText("Compact").performClick()
        assertFalse(state.picker.sheetOpen)
    }

    @Test
    fun atTwiceTheTextSizeEverythingIsStillThere() {
        show(ModelSheetFakes.claude, text = 2f)
        listOf("picker-model-Opus 5.6", "picker-more-agents", "picker-find").forEach { node(it).assertIsDisplayed() }
        node("picker-model-Opus 5.6").performClick()
        level("default").assertIsDisplayed()
        node("picker-toggle-ultracode").performScrollTo().assertIsDisplayed()
    }

    @Test
    @Config(qualifiers = "w360dp-h480dp-xhdpi")
    fun aShortWindowShowsThreeModels() {
        show(ModelSheetFakes.devin, context = ContextMeter(used = 62_000, size = 200_000, canCompact = true))
        listOf("Adaptive", "SWE-2.1", "SWE-2.1 Priority").forEach { node("picker-model-$it").assertIsDisplayed() }
        node("picker-context").assertIsDisplayed()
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
        node("picker-model-GPT-6.3 Astra").assertIsSelected()
    }

    @Test
    fun anotherAgentIsOneTapFromAPageToo() {
        show(ModelSheetFakes.devin.page())
        node("picker-agent-codex").performClick()
        assertEquals(listOf<ModelPickerEvent>(ModelPickerEvent.PickAgent("codex")), events)
        assertTrue(state.picker.path.isEmpty())
    }
}
