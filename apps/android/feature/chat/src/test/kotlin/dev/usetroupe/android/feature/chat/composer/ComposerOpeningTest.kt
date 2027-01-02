package dev.usetroupe.android.feature.chat.composer

import android.os.SystemClock
import android.view.View
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusManager
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertContentDescriptionEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.click
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.isDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpRect
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import androidx.compose.ui.unit.width
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import dev.usetroupe.android.core.data.composer.FileMention
import dev.usetroupe.android.core.design.TroupeMotion
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** One quiet line that opens, and closes with the draft kept. One dp is one pixel here. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-mdpi")
class ComposerOpeningTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var state by mutableStateOf(PickerFakes.idle)
    private var fontScale by mutableStateOf(1f)
    private var height by mutableIntStateOf(915)
    private lateinit var view: View
    private lateinit var back: () -> Unit
    private lateinit var focus: FocusManager
    private var pageTaps = 0
    private val voice = object : VoiceInput {
        override var phase: VoicePhase by mutableStateOf(VoicePhase.Idle)
        override val languages = PickerFakes.dictationLanguages
        override fun start() { phase = VoicePhase.Listening(text = "run the tests") }
        override fun cancel() { phase = VoicePhase.Idle }
        override fun use(): String = "run the tests".also { phase = VoicePhase.Idle }
        override fun allow() = Unit
        override fun retry() = Unit
        override fun showLanguages() = Unit
        override fun pick(tag: String) = Unit
        override fun download(tag: String) = Unit
    }

    private fun chat(page: @Composable () -> Unit = {}) = composeRule.setContent {
        view = LocalView.current
        val dispatcher = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher
        back = dispatcher::onBackPressed
        focus = LocalFocusManager.current
        CompositionLocalProvider(LocalDensity provides Density(1f, fontScale)) {
            TroupeTheme(dark = true, reducedMotion = true) {
                val opening = rememberComposerOpening()
                Column(Modifier.fillMaxWidth().height(height.dp).closesComposer(opening, take = false)) {
                    Box(Modifier.weight(1f).fillMaxWidth().testTag("page")) { page() }
                    Apart { ChatComposer(state, onEvent = { state = state.reduce(it) }, voice = voice, opening = opening) }
                }
            }
        }
    }

    /** Reads the state in a scope of its own, as the app's composer slot does. */
    @Composable
    private fun Apart(content: @Composable () -> Unit) = content()

    private fun home() = composeRule.setContent {
        TroupeTheme(dark = true, reducedMotion = true) {
            val opening = rememberComposerOpening()
            Column(Modifier.fillMaxSize().closesComposer(opening, take = true)) {
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    TextButton(onClick = { pageTaps++ }) { Text("A chat") }
                }
                HomeComposer(PickerFakes.newChat.copy(draft = state.draft, branch = "main"), onEvent = {}, voice = voice, opening = opening)
            }
        }
    }

    private fun field() = composeRule.onNode(hasSetTextAction())
    private fun place(tag: String): DpRect = composeRule.onNodeWithTag(tag, useUnmergedTree = true).getUnclippedBoundsInRoot()
    private fun isOpen(): Boolean {
        composeRule.waitForIdle()
        return composeRule.onAllNodes(hasTestTag("agent-picker"), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
    }

    private fun keyboard(height: Int) {
        composeRule.runOnIdle {
            ViewCompat.dispatchApplyWindowInsets(
                view,
                WindowInsetsCompat.Builder()
                    .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, height))
                    .setVisible(WindowInsetsCompat.Type.ime(), height > 0)
                    .build(),
            )
        }
        composeRule.waitForIdle()
    }

    @Test
    fun atRestItIsOneLineWithAddThePlaceholderAndTheMicrophone() {
        chat()
        assertTrue(!isOpen())
        composeRule.onNodeWithText("Message Claude Code", useUnmergedTree = true).assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Add to chat").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Dictate").assertIsDisplayed()
        composeRule.onNodeWithTag("composer-send").assertDoesNotExist()
        assertEquals("the line ends 8dp over the bottom and is 52dp high", 915f - 8 - 26, middle("composer-add"), 0.5f)
    }

    private fun middle(tag: String): Float = place(tag).let { (it.top.value + it.bottom.value) / 2 }

    @Test
    fun addAndTheMicrophoneKeepTheirPlaceWhileADraftOpens() {
        state = state.copy(draft = ComposerDraft("Fix the footer"))
        chat()
        val add = place("composer-add")
        val microphone = place("composer-mic")
        val send = place("composer-send")
        field().performClick()
        assertTrue(isOpen())
        assertEquals(add, place("composer-add"))
        assertEquals(microphone, place("composer-mic"))
        assertEquals(send, place("composer-send"))
    }

    @Test
    fun withNothingToSendTheMicrophoneMakesRoomForSendAndStaysOnItsRow() {
        chat()
        val add = place("composer-add")
        val microphone = place("composer-mic")
        field().performClick()
        assertTrue(isOpen())
        assertEquals(add, place("composer-add"))
        assertEquals(microphone.top, place("composer-mic").top)
        assertEquals("one button and its gap", 42.dp, microphone.left - place("composer-mic").left)
        composeRule.onNodeWithTag("composer-send").assertIsNotEnabled()
    }

    @Test
    fun sendIsThereOnlyWithSomethingToSendAndStopIsAnotherButton() {
        chat()
        field().performClick()
        composeRule.onNodeWithContentDescription("Send message").assertIsNotEnabled()
        field().performTextInput("Fix the footer")
        composeRule.onNodeWithContentDescription("Send message").assertIsEnabled()
        composeRule.onNodeWithContentDescription("Cancel turn").assertDoesNotExist()
        composeRule.runOnIdle { state = state.copy(busy = true, canSteer = true) }
        composeRule.onNodeWithContentDescription("Queue message").assertIsEnabled()
        composeRule.onNodeWithText("Steer").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Cancel turn").assertDoesNotExist()
        composeRule.runOnIdle { back() }
        composeRule.onNodeWithText("Steer").assertDoesNotExist()
        composeRule.onNodeWithContentDescription("Cancel turn").assertIsDisplayed()
        field().performClick()
        composeRule.runOnIdle { state = state.copy(canSteer = false) }
        composeRule.onNodeWithContentDescription("Cancel turn").assertIsDisplayed()
        composeRule.runOnIdle { state = state.copy(draft = ComposerDraft()) }
        composeRule.onNodeWithTag("composer-send").assertDoesNotExist()
        composeRule.onNodeWithContentDescription("Cancel turn").assertIsDisplayed()
    }

    @Test
    fun underARequestThereIsOnlySend() {
        state = ComposerFakes.question.copy(busy = true, canSteer = true, draft = ComposerDraft("Keep both"))
        chat()
        field().performClick()
        assertTrue(isOpen())
        composeRule.onNodeWithContentDescription("Send message").assertIsEnabled()
        composeRule.onNodeWithText("Steer").assertDoesNotExist()
        composeRule.onNodeWithContentDescription("Cancel turn").assertDoesNotExist()
    }

    /** Its answers are read and tapped while words are typed. */
    @Test
    fun aTapOnTheRequestLeavesTheCardOpen() {
        state = ComposerFakes.question.copy(busy = true)
        chat()
        field().performClick()
        composeRule.onNodeWithTag("question-card").performTouchInput { click(Offset(width / 2f, 4f)) }
        assertTrue(isOpen())
    }

    private fun opensThenCloses(close: () -> Unit) {
        chat()
        field().performClick()
        keyboard(300)
        field().performTextInput("Fix the footer\non every page")
        assertTrue(isOpen())
        close()
        assertTrue("closed", !isOpen())
        assertEquals("Fix the footer\non every page", state.draft.text)
        assertEquals("the line shows how the draft starts", 24.dp, place("composer-input").height)
        val focused = field().fetchSemanticsNode().config.getOrNull(SemanticsProperties.Focused)
        assertEquals("the field let go of the keyboard", false, focused)
    }

    @Test
    fun backClosesItAndKeepsTheDraft() = opensThenCloses { composeRule.runOnIdle { back() } }

    @Test
    fun theKeyboardLeavingClosesIt() = opensThenCloses { keyboard(0) }

    @Test
    fun aTapOnThePageClosesIt() = opensThenCloses { composeRule.onNodeWithTag("page").performClick() }

    /** A sheet takes the focus, then the keyboard. */
    @Test
    fun itStaysOpenUnderASheet() {
        chat()
        field().performClick()
        keyboard(300)
        composeRule.runOnIdle { focus.clearFocus() }
        keyboard(0)
        assertTrue(isOpen())
    }

    @Test
    fun onHomeATapOnTheDimmedListOnlyCloses() {
        home()
        composeRule.onNodeWithText("A chat").performClick()
        assertEquals("a chat opens while the composer is closed", 1, pageTaps)
        field().performClick()
        assertTrue(isOpen())
        composeRule.onNodeWithText("A chat").performClick()
        assertTrue(!isOpen())
        assertEquals(1, pageTaps)
        composeRule.onNodeWithText("A chat").performClick()
        assertEquals(2, pageTaps)
    }

    @Test
    fun onHomeTheOpenCardSaysWhereTheChatGoes() {
        home()
        composeRule.onNodeWithTag("launcher-project").assertDoesNotExist()
        field().performClick()
        composeRule.onNodeWithTag("launcher-project").assertIsDisplayed()
        composeRule.onNodeWithTag("launcher-branch").assertIsDisplayed()
    }

    @Test
    fun aDraftOfFilesSaysSoInTheLine() {
        state = MenuFakes.attachments.copy(draft = MenuFakes.attachments.draft.copy(text = "", selectionStart = 0, selectionEnd = 0))
        chat()
        composeRule.onNodeWithText("2 files", useUnmergedTree = true).assertIsDisplayed()
        composeRule.onNodeWithTag("composer-attachments").assertDoesNotExist()
        field().performClick()
        composeRule.onNodeWithTag("composer-attachments").assertIsDisplayed()
        composeRule.onNodeWithText("2 files", useUnmergedTree = true).assertIsNotDisplayed()
    }

    @Test
    fun aPickedFileOpensItAndADraftThatComesBackDoesNot() {
        chat()
        val files = MenuFakes.attachments.draft.attachments
        composeRule.runOnIdle {
            state = state.copy(draft = ComposerDraft("Fix it", attachments = files.take(1)), assist = state.assist.copy(local = AssistLocal(untouched = true)))
        }
        assertTrue(!isOpen())
        composeRule.runOnIdle { state = state.reduce(ComposerEvent.Assist(AssistEvent.Attach(files.last()))) }
        assertTrue(isOpen())
    }

    @Test
    fun aPickFromTheSheetGoesOnInTheOpenCard() {
        state = state.copy(assist = state.assist.copy(local = AssistLocal(untouched = true)))
        chat()
        assertTrue(!isOpen())
        composeRule.runOnIdle { state = state.reduce(ComposerEvent.Assist(AssistEvent.PickFile(FileMention("docs/guide.md", "/work/docs/guide.md")))) }
        assertTrue(isOpen())
    }

    @Test
    fun aTapOnTheLineGoesOnAtTheEndOfTheDraft() {
        val words = List(12) { "line $it" }.joinToString("\n")
        state = state.copy(draft = ComposerDraft(words, selectionStart = 0, selectionEnd = 0))
        chat()
        field().performClick()
        composeRule.waitForIdle()
        assertEquals(words.length, state.draft.caret)
        val scroll = composeRule.onNodeWithTag("composer-input").fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange]
        assertTrue("its last line shows", scroll.value() > 0f && scroll.value() == scroll.maxValue())
        field().performTextInput(" and on")
        assertEquals("$words and on", state.draft.text)
        // In the open card a tap puts the caret under the finger, as in any field.
        composeRule.runOnIdle { state = state.copy(draft = ComposerDraft("Fix the footer")) }
        field().performTouchInput { click(Offset(1f, centerY)) }
        composeRule.waitForIdle()
        assertEquals(0, state.draft.caret)
    }

    @Test
    fun aFileWithNoRoomForItsStripIsCountedBesideAdd() {
        val files = MenuFakes.attachments.draft.attachments.filterNot { it.mimeType.startsWith("image/") }.take(1)
        state = state.copy(draft = ComposerDraft("Fix the footer", attachments = files))
        height = 150
        chat()
        field().performClick()
        assertTrue(isOpen())
        composeRule.onNodeWithTag("composer-attachments").assertIsNotDisplayed()
        composeRule.onNodeWithText("1 file", useUnmergedTree = true).assertIsDisplayed()
        composeRule.onNodeWithContentDescription("1 file attached").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Send message").assertIsEnabled()
        val count = place("composer-files-count")
        assertTrue("beside +: $count", count.left >= place("composer-add").right && count.right <= place("agent-picker").left)
        composeRule.runOnIdle { height = 915 }
        composeRule.onNodeWithTag("composer-attachments").assertIsDisplayed()
        composeRule.onNodeWithText("1 file", useUnmergedTree = true).assertIsNotDisplayed()
    }

    @Test
    fun backClosesTheSheetFirstAlsoWhenTheComposerCameAfterIt() {
        val open = PickerFakes.agentPicker
        state = open.copy(viewOnly = ViewOnlyCard("Studio"))
        composeRule.setContent {
            back = LocalOnBackPressedDispatcherOwner.current!!.onBackPressedDispatcher::onBackPressed
            TroupeTheme(dark = true, reducedMotion = true) {
                ComposerScreen(state, onEvent = { state = state.reduce(it) }, voice = voice, opening = rememberComposerOpening(open = true))
            }
        }
        composeRule.waitForIdle()
        composeRule.runOnIdle { state = open }
        assertTrue(isOpen())

        composeRule.runOnIdle { back() }
        composeRule.waitForIdle()
        assertTrue("the sheet is closed", !state.picker.sheetOpen)
        assertTrue("the composer under it stays open", isOpen())
        composeRule.runOnIdle { back() }
        assertTrue(!isOpen())
    }

    /** On a short screen the files leave first, and then the words why one was refused leave a few words behind. */
    @Test
    fun aRefusalOutlivesTheStripOfFiles() {
        val files = MenuFakes.attachments.draft.attachments.filterNot { it.mimeType.startsWith("image/") }.take(1)
        val why = "too large.mov is over 10 MB."
        state = state.copy(draft = ComposerDraft("Fix the footer", attachments = files))
        height = 150
        chat()
        composeRule.runOnIdle { state = state.reduce(ComposerEvent.Assist(AssistEvent.Refused(why))) }
        composeRule.waitForIdle()
        assertTrue(isOpen())
        composeRule.onNodeWithTag("composer-attachments").assertIsNotDisplayed()
        composeRule.onNodeWithText(why, useUnmergedTree = true).assertIsDisplayed()
        composeRule.onNodeWithText("1 file", useUnmergedTree = true).assertIsDisplayed()
        val said = place("composer-attach-notice")
        assertTrue("over the draft: $said", said.bottom <= place("composer-input").top)

        composeRule.runOnIdle { height = 100 }
        composeRule.onNodeWithTag("composer-attach-notice").assertIsNotDisplayed()
        composeRule.onNodeWithText("1 file, 1 not added", useUnmergedTree = true).assertIsDisplayed()
        composeRule.onNodeWithTag("composer-refused-one", useUnmergedTree = true).assertContentDescriptionEquals("$why 1 file attached")
        composeRule.onNodeWithTag("composer-refused", useUnmergedTree = true).assertIsNotDisplayed()
        composeRule.onNodeWithTag("composer-send").assertIsDisplayed()

        composeRule.runOnIdle { fontScale = 1.5f }
        composeRule.onNodeWithTag("composer-refused-one", useUnmergedTree = true).assertIsNotDisplayed()
        composeRule.onNodeWithText("Not added", useUnmergedTree = true).assertIsDisplayed()
        composeRule.onNodeWithTag("composer-refused", useUnmergedTree = true).assertContentDescriptionEquals("$why 1 file attached")
        composeRule.runOnIdle { fontScale = 1f }

        composeRule.runOnIdle { state = state.copy(draft = state.draft.copy(attachments = emptyList())) }
        composeRule.onNodeWithTag("composer-refused", useUnmergedTree = true).assertIsDisplayed().assertContentDescriptionEquals(why)
        composeRule.runOnIdle { state = state.copy(draft = state.draft.copy(attachments = files)) }

        composeRule.runOnIdle { height = 915 }
        composeRule.onNodeWithTag("composer-attachments").assertIsDisplayed()
        composeRule.onNodeWithText(why, useUnmergedTree = true).assertIsDisplayed()
        composeRule.onNodeWithTag("composer-refused", useUnmergedTree = true).assertIsNotDisplayed()
        composeRule.onNodeWithTag("composer-refused-one", useUnmergedTree = true).assertIsNotDisplayed()
    }

    /** A word cut in the middle says nothing, so on a narrow phone the effort goes before the model gets shorter. */
    @Test
    @Config(qualifiers = "w360dp-h780dp-mdpi")
    fun theEffortIsWholeOrNotThere() {
        height = 780
        chat()
        field().performClick()
        assertTrue(isOpen())
        val shown = listOf(1f, 1.3f, 1.5f, 2f).associateWith { scale ->
            composeRule.runOnIdle { fontScale = scale }
            composeRule.waitForIdle()
            wholeAt(scale, "Sonnet 4.5")
            composeRule.onNodeWithText("High", useUnmergedTree = true).isDisplayed().also { level ->
                if (level) wholeAt(scale, "High")
                val words = if (level) listOf("Model, Sonnet 4.5, Claude Code", "Effort, High") else listOf("Sonnet 4.5. High. Claude Code")
                words.forEach { composeRule.onNodeWithContentDescription(it).assertIsDisplayed() }
            }
        }
        assertEquals("with room it is there, at 200 % it is not: $shown", listOf(true, false), listOf(shown[1f], shown[2f]))
    }

    private fun wholeAt(scale: Float, word: String) {
        val node = composeRule.onNodeWithText(word, useUnmergedTree = true)
        val drawn = mutableListOf<TextLayoutResult>()
        node.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(drawn) }
        assertTrue("$word is shortened at $scale", !drawn.single().isLineEllipsized(0))
        assertEquals("$word is cut at $scale", node.getUnclippedBoundsInRoot().width.value, node.fetchSemanticsNode().boundsInRoot.width, 0.5f)
    }

    @Test
    fun theDraftGrowsToSixLinesAndThenScrolls() {
        chat()
        field().performClick()
        fun height(lines: Int): Float {
            composeRule.runOnIdle { state = state.copy(draft = ComposerDraft(List(lines) { "line $it" }.joinToString("\n"))) }
            composeRule.waitForIdle()
            return place("composer-input").height.value
        }
        assertEquals(24f, height(1), 0.5f)
        assertEquals(72f, height(3), 0.5f)
        assertEquals(144f, height(6), 0.5f)
        assertEquals(144f, height(20), 0.5f)
    }

    @Test
    fun dictationOpensItAndUsePutsTheWordsInTheField() {
        chat()
        composeRule.onNodeWithContentDescription("Dictate").performClick()
        composeRule.waitForIdle()
        composeRule.onNodeWithText("run the tests", useUnmergedTree = true).assertIsDisplayed()
        SystemClock.sleep(500)
        composeRule.onNodeWithContentDescription("Use dictated text").performClick()
        assertTrue(isOpen())
        assertEquals("run the tests", state.draft.text)
        assertEquals(true, field().fetchSemanticsNode().config.getOrNull(SemanticsProperties.Focused))
    }

    /** Back while it listens leaves the line. The words still go where the caret was, and the card opens for them. */
    @Test
    fun wordsUsedFromTheClosedLineStayInTheDraft() {
        state = state.copy(draft = ComposerDraft("Fix the footer", selectionStart = 3, selectionEnd = 3))
        chat()
        composeRule.onNodeWithContentDescription("Dictate").performClick()
        composeRule.runOnIdle { back() }
        composeRule.waitForIdle()
        SystemClock.sleep(500)
        composeRule.onNodeWithContentDescription("Use dictated text").performClick()
        assertTrue(isOpen())
        assertEquals(ComposerDraft("Fix the footer", selectionStart = 3, selectionEnd = 3).insertDictation("run the tests").text, state.draft.text)
    }

    @Test
    fun whileTheComputerIsAwayADraftOpensToBeRead() {
        val files = MenuFakes.attachments.draft.attachments
        val draft = ComposerDraft("Fix the footer\non every page\nand on Home", attachments = files)
        state = state.copy(draft = draft, enabled = false)
        chat()
        composeRule.onNodeWithTag("composer-input").performClick()
        assertTrue(isOpen())
        assertEquals("all of it shows", 72.dp, place("composer-input").height)
        composeRule.onNodeWithTag("composer-attachments").assertIsDisplayed()
        listOf("composer-send", "composer-mic", "agent-picker").forEach { composeRule.onNodeWithTag(it).assertIsNotEnabled() }
        composeRule.onAllNodesWithTag("composer-attachment-remove")[0].assertIsNotEnabled()
        composeRule.runOnIdle { back() }
        assertTrue(!isOpen())
        assertEquals(draft, state.draft)
    }

    /** The keyboard goes with the connection. What was typed stays open, and goes on when the computer is back. */
    @Test
    fun aComputerThatGoesAwayLeavesTheDraftOpen() {
        chat()
        field().performClick()
        keyboard(300)
        field().performTextInput("Fix the footer")
        composeRule.runOnIdle { state = state.copy(enabled = false) }
        keyboard(0)
        assertTrue(isOpen())
        composeRule.runOnIdle { state = state.copy(enabled = true) }
        field().performTextInput(" now")
        assertEquals("Fix the footer now", state.draft.text)
    }

    @Test
    fun theSameRefusalTwiceIsSaidTwice() {
        chat()
        repeat(2) {
            composeRule.runOnIdle { state = state.reduce(ComposerEvent.Assist(AssistEvent.Refused("too large.mov is too large"))) }
            assertTrue("refusal ${it + 1}", isOpen())
            composeRule.onNodeWithText("too large.mov is too large", useUnmergedTree = true).assertIsDisplayed()
            composeRule.runOnIdle { back() }
            assertTrue(!isOpen())
        }
    }

    @Test
    fun removeHasRoomForAFingerAndATapOnThePhotoStillOpensIt() {
        state = MenuFakes.attachments
        chat()
        field().performClick()
        val remove = composeRule.onAllNodesWithTag("composer-attachment-remove")[0].getUnclippedBoundsInRoot()
        assertTrue("$remove", remove.width >= 44.dp && remove.height >= 44.dp)
        val next = composeRule.onNodeWithContentDescription("File console-log.txt").getUnclippedBoundsInRoot()
        assertTrue("not over the next file: $remove, $next", remove.right <= next.left)
        composeRule.onNodeWithContentDescription("Photo login-error.jpg").performClick()
        composeRule.waitForIdle()
        assertEquals("a1", state.assist.local.openAttachment)
        composeRule.onNodeWithContentDescription("Remove login-error.jpg").performClick()
        composeRule.waitForIdle()
        assertEquals(listOf("a2"), state.draft.attachments.map { it.id })
    }

    @Test
    fun sendStaysOnTheCardAtEveryTextSize() {
        state = state.copy(draft = ComposerDraft("Fix the footer"), busy = true, canSteer = false, picker = state.picker.copy(label = "A model with a very long name indeed"))
        chat()
        field().performClick()
        listOf(1f, 1.3f, 2f).forEach { scale ->
            composeRule.runOnIdle { fontScale = scale }
            composeRule.waitForIdle()
            val send = place("composer-send")
            assertTrue("at $scale: $send", send.right <= 398.dp && send.bottom <= 907.dp && send.left > place("composer-mic").left)
            assertTrue("the draft is over the tools at $scale", place("composer-input").bottom <= place("composer-add").top + 6.dp)
        }
    }

    @Test
    fun theKeyboardsFramesAndTypingComposeNothingOnThePage() {
        val composed = mutableIntStateOf(0)
        var count = 0
        chat {
            count++
            Text("transcript ${composed.intValue}")
        }
        composeRule.waitForIdle()
        val before = count
        field().performClick()
        listOf(60, 140, 300).forEach(::keyboard)
        field().performTextInput("Fix the footer")
        keyboard(0)
        assertEquals(before, count)
    }

    /** The move itself, on a keyboard the test holds. */
    @Test
    fun theCardMovesWithTheKeyboardBothWays() {
        val bottom = mutableIntStateOf(0)
        val target = mutableIntStateOf(0)
        val opening = ComposerOpening(Keyboard({ bottom.intValue }, { target.intValue }), { TroupeMotion.of(reduced = false) }, release = {})
        opening.open()
        assertEquals("it waits for the keyboard", 0f, opening.progress)
        target.intValue = 300
        bottom.intValue = 75
        assertEquals(0.25f, opening.progress)
        bottom.intValue = 150
        assertEquals(0.5f, opening.progress)
        // Half way the reader changes their mind: it goes back from where it is.
        opening.close()
        assertEquals(0.5f, opening.progress)
        target.intValue = 0
        bottom.intValue = 75
        assertEquals(0.25f, opening.progress)
        bottom.intValue = 0
        assertEquals(0f, opening.progress)
    }
}
