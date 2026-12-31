package dev.usetroupe.android.feature.chat.composer

import android.content.ClipboardManager
import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onChild
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.withKeyDown
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptScreen
import dev.usetroupe.android.feature.chat.transcript.StandInChatHeader
import dev.usetroupe.android.feature.chat.transcript.TranscriptFakes
import dev.usetroupe.android.feature.chat.work.ChatWorkScreen
import dev.usetroupe.android.feature.chat.work.ChatWorkUiState
import dev.usetroupe.android.feature.chat.work.WorkFakes
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The cards over the input when what they hold is long, named after the version 3 screens (`d-long`, `d-review`, ...), at 412x915dp. */
@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class LongDecisionTest {
    @get:Rule
    val composeRule = createComposeRule()

    private var fontScale = 1f
    private var composer by mutableStateOf(ComposerFakes.approval)
    private val events = mutableListOf<ComposerEvent>()

    private fun show(state: ComposerUiState, dark: Boolean = true, work: ChatWorkUiState = ChatWorkUiState(), reduced: Boolean = true) {
        composer = state
        val onEvent: (ComposerEvent) -> Unit = {
            events += it
            composer = composer.reduce(it)
        }
        composeRule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                TroupeTheme(dark = dark, reducedMotion = reduced) { Screen(onEvent, work) }
            }
        }
    }

    @Composable
    private fun Screen(onEvent: (ComposerEvent) -> Unit, work: ChatWorkUiState) {
        Box(Modifier.fillMaxSize().background(TroupeTheme.colors.terminalBg)) {
            Column(Modifier.fillMaxSize()) {
                StandInChatHeader("Check every link on the landing page", TranscriptFakes.LoginTestReply.agent, "Needs you", warning = true)
                ChatWorkScreen(work, onEvent = {}, modifier = Modifier.weight(1f)) { strip ->
                    ChatTranscriptScreen(TranscriptFakes.LoginTestReply, onEvent = {}, composer = { ChatComposer(composer, onEvent, dock = strip) })
                }
            }
            ComposerOverlays(composer, onEvent)
        }
    }

    @Test
    fun anAnswerAfterTheGuardIsTakenAndADoubleTapIsNot() {
        fun form(id: String) = ComposerFakes.elicitationForm.copy(elicitation = ComposerFakes.elicitationForm.elicitation!!.copy(requestId = id))
        show(ComposerFakes.approval)
        SystemClock.sleep(500)
        composeRule.onNodeWithText("Reject").performClick()
        composer = composer.copy(permission = null, question = ComposerFakes.question.question)
        composeRule.onNodeWithText("Skip").performClick()
        composer = composer.copy(question = null, elicitation = form("next").elicitation)
        composeRule.onNodeWithText("Skip").performClick()
        composer = composer.copy(elicitation = null, install = ComposerFakes.install.install)
        composeRule.waitForIdle()
        SystemClock.sleep(500)
        composeRule.onNodeWithText("Decline").performClick()
        assertEquals("only the first tap was meant", listOf<ComposerEvent>(ComposerEvent.RespondPermission("perm-approval", "reject-once")), events)
        SystemClock.sleep(300)
        composeRule.onNodeWithText("Decline").performClick()
        assertEquals(ComposerEvent.Install(InstallEvent.Decline), events.last())
    }

    /** The finger was on its way to Queue when the request came. */
    @Test
    fun sendWaitsWhileARequestIsNewAndSoDoesTheEnterKey() {
        val typed = ComposerDraft("Then run the tests")
        show(ComposerFakes.working.copy(draft = typed))
        val field = composeRule.onNodeWithContentDescription("Message")
        SystemClock.sleep(500)
        composer = ComposerFakes.approval.copy(draft = typed)
        composeRule.onNodeWithTag("composer-send").performClick()
        field.performClick().performKeyInput { withKeyDown(Key.CtrlLeft) { pressKey(Key.Enter) } }
        assertEquals("the tap was not meant for the request", 0, events.count { it == ComposerEvent.Send })
        SystemClock.sleep(500)
        composeRule.onNodeWithTag("composer-send").performClick()
        field.performKeyInput { withKeyDown(Key.CtrlLeft) { pressKey(Key.Enter) } }
        assertEquals(2, events.count { it == ComposerEvent.Send })
    }

    @Test
    fun anAnswerOnItsWaySaysSoAndTurnsTheButtonsOff() {
        val approval = ComposerFakes.approval.permission!!
        show(ComposerFakes.approval.copy(permission = approval.copy(sent = PermissionAnswer("allow-once")), answering = true))
        SystemClock.sleep(500)
        listOf("Sending…", "Always", "Reject").forEach { composeRule.onNodeWithText(it).assertIsDisplayed().assertIsNotEnabled() }
        composeRule.onNodeWithText("Allow once").assertDoesNotExist()
        capture("d-sending", dark = true)
    }

    @Test
    fun charactersThatShowNothingAreSpelledOutAndTheCopyHoldsThem() {
        val hidden = "rm -rf ~/\u202Efdp.eman"
        val approval = command(hidden).permission!!
        show(ComposerFakes.approval.copy(permission = approval.copy(options = approval.options + PermissionChoice("odd", "Allow\u200B it", PermissionKind.Other))))
        composeRule.onNodeWithTag("decision-command").onChild().assertTextEquals("rm -rf ~/\\u202Efdp.eman")
        composeRule.onNodeWithText("Allow\\u200B it").assertExists()
        composer = composer.copy(sheet = ComposerSheet.Command("perm-approval"))
        composeRule.onNodeWithTag("command-lines").assertTextEquals("rm -rf ~/\\u202Efdp.eman")
        composeRule.onNodeWithContentDescription("Copy the command").performClick()
        val clipboard = RuntimeEnvironment.getApplication().getSystemService(ClipboardManager::class.java)
        assertEquals(hidden, clipboard.primaryClip!!.getItemAt(0).text.toString())
        composer = composer.reduce(ComposerEvent.AskAlways("perm-approval", "allow-always", "Always allow", hidden))
        composeRule.onAllNodesWithText("rm -rf ~/\\u202Efdp.eman").onLast().assertIsDisplayed()
    }

    @Test
    fun aSpaceThatIsNoneIsSpelledOutInTheCommandAndTheSheet() {
        val odd = "rm -rf ~/a\u00A0b\u2800c  d"
        show(ComposerFakes.approval.copy(permission = command(odd).permission!!))
        composeRule.onNodeWithTag("decision-command").onChild().assertTextEquals("rm -rf ~/a\\u00A0b\\u2800c  d")
        composer = composer.copy(sheet = ComposerSheet.Command("perm-approval"))
        composeRule.onNodeWithTag("command-lines").assertTextEquals("rm -rf ~/a\\u00A0b\\u2800c  d")
    }

    @Test
    fun whatAnInstallWarnsOfStandsOverWhatItRuns() {
        val state = ComposerFakes.installProgram
        val card = state.install!!.card
        show(state.copy(install = state.install!!.copy(card = card.copy(title = "Files\u202E")), sheet = ComposerSheet.Install(card.requestId)))
        composeRule.onNodeWithText("Add Files\\u202E?").assertIsDisplayed()
        val warning = composeRule.onNodeWithText("That gives it control of Studio.", substring = true).assertIsDisplayed().getUnclippedBoundsInRoot()
        val runs = composeRule.onNodeWithText("Runs on Studio").getUnclippedBoundsInRoot()
        assertTrue("$warning is over $runs", warning.bottom <= runs.top)
    }

    @Test
    fun oneThingIsAskedAtATimeAndTheNextOneWaitsForItsTurn() {
        show(ComposerFakes.approval.copy(question = ComposerFakes.question.question, install = ComposerFakes.install.install))
        composeRule.onNodeWithTag("decision-card").assertIsDisplayed()
        composeRule.onNodeWithTag("question-card").assertDoesNotExist()
        composer = composer.copy(permission = null)
        composeRule.onNodeWithTag("question-card").assertIsDisplayed()
        composeRule.onNodeWithTag("install-card").assertDoesNotExist()
        composer = composer.copy(question = null)
        composeRule.onNodeWithText("Add the Linear connector?").assertIsDisplayed()
    }

    @Test
    fun wordsUnderACommandFoldItAndTheFoldedRowStillOpensIt() {
        show(command(LONG))
        composeRule.onNodeWithTag("decision-command").assertIsDisplayed()
        composer = composer.copy(draft = ComposerDraft("Only check the pages I changed"))
        composeRule.onNodeWithTag("decision-command").assertIsNotDisplayed()
        composeRule.onNodeWithTag("composer-send").assertIsDisplayed()
        composeRule.onNodeWithText("Allow once").assertIsDisplayed()
        composeRule.onNodeWithText("37 lines", useUnmergedTree = true).assertIsDisplayed()
        composeRule.onNodeWithTag("decision-brief").performClick()
        composeRule.onNodeWithTag("command-lines").assertIsDisplayed()
    }

    @Test
    fun alwaysAllowLeavesWhenItsRequestIsAnsweredElsewhere() {
        show(command(LONG))
        SystemClock.sleep(500)
        composeRule.onNodeWithText("Always").performClick()
        composeRule.onNodeWithText("Always allow this?").assertIsDisplayed()
        composer = composer.copy(permission = ComposerFakes.approval.permission!!.copy(requestId = "next", toolTitle = "ls"))
        composeRule.onNodeWithText("Always allow this?").assertDoesNotExist()
        assertEquals(listOf<ComposerEvent>(ComposerEvent.AskAlways("perm-approval", "allow-always", "Always allow", LONG)), events)
    }

    @Test
    fun aKeyInTheAddressOfAnInstallIsUnderDotsUntilItIsTapped() {
        val ask = ComposerFakes.install.install!!
        val review = ask.card.review!!
        val withKey = review.copy(view = review.view.copy(url = "https://mcp.linear.app/mcp?key=abc"))
        show(ComposerFakes.install.copy(install = ask.copy(card = ask.card.copy(review = withKey))))
        composeRule.onNodeWithText("mcp.linear.app/mcp?•••••••").assertIsDisplayed()
        composer = composer.copy(sheet = ComposerSheet.Install(ask.requestId))
        composeRule.onNodeWithText("https://mcp.linear.app/mcp?key=abc").assertDoesNotExist()
        composeRule.onNodeWithText("https://mcp.linear.app/mcp?•••••••").performClick()
        composeRule.onNodeWithText("https://mcp.linear.app/mcp?key=abc").assertIsDisplayed()
    }

    @Test
    fun anInstallIsReadBeforeItIsInstalled() {
        show(ComposerFakes.install)
        SystemClock.sleep(800)
        composeRule.onNodeWithText("Install").assertDoesNotExist()
        composeRule.onNodeWithText("Review").performClick()
        composeRule.onNodeWithText("https://mcp.linear.app/mcp").assertIsDisplayed()
        composeRule.onNodeWithText("Every agent on Studio, from the next chat on").assertIsDisplayed()
        composeRule.onNodeWithText("This sends data from your chats to another server.").assertIsDisplayed()
        composeRule.onNodeWithText("Install").performClick()
        assertEquals("a tap right after the sheet opens is no answer", listOf<ComposerEvent>(ComposerEvent.ShowInstall("install-linear")), events)
        SystemClock.sleep(800)
        composeRule.onNodeWithText("Install").performClick()
        assertEquals(ComposerEvent.Install(InstallEvent.Install), events.last())
        composeRule.onNodeWithText("Installing…").assertIsDisplayed()
        composer = composer.copy(install = null)
        composeRule.onNodeWithText("Installing…").assertDoesNotExist()
    }

    @Test
    fun aSecretIsNeverOnTheScreen() {
        show(ComposerFakes.installFields.copy(sheet = ComposerSheet.Install("install-postgres")))
        composeRule.onNodeWithContentDescription("Password field").performTextInput("hunter2")
        assertEquals("hunter2", composer.install!!.values["password"])
        composeRule.onNodeWithContentDescription("Password field").assert(SemanticsMatcher.expectValue(SemanticsProperties.EditableText, AnnotatedString("•••••••")))
        composeRule.onNodeWithText("Saved on Studio. It does not go into the chat.").assertIsDisplayed()
    }

    @Test
    fun theBrowserQuestionOpensAtItsFirstLineAndWaitsLonger() {
        show(ComposerFakes.browserConsent)
        composeRule.onNodeWithText("The agent can see and click in this browser while the chat runs. You can close it any time.").assertIsDisplayed()
        SystemClock.sleep(600)
        composeRule.onNodeWithText("Allow").performClick()
        assertTrue("600 ms is too soon for the computer", events.isEmpty())
        SystemClock.sleep(200)
        composeRule.onNodeWithText("Allow").performClick()
        assertEquals(listOf<ComposerEvent>(ComposerEvent.RespondPermission("host:browser-1", "allow_session")), events)
    }

    private fun capture(name: String, dark: Boolean) =
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/long-decision/${name}_${if (dark) "dark" else "light"}.png")

    private fun command(words: String) = ComposerFakes.approval.copy(permission = ComposerFakes.approval.permission!!.copy(toolTitle = words))

    private fun long(dark: Boolean) {
        show(command(LONG), dark)
        capture("d-long", dark)
    }

    @Test fun longDark() = long(dark = true)

    @Test fun longLight() = long(dark = false)

    private fun review(dark: Boolean) {
        show(command(LONG), dark)
        composeRule.onNodeWithText("Show all 37 lines").performClick()
        composeRule.waitForIdle()
        capture("d-review", dark)
    }

    @Test fun reviewDark() = review(dark = true)

    @Test fun reviewLight() = review(dark = false)

    @Test
    @Config(qualifiers = "w360dp-h800dp-xxhdpi")
    fun onASmallPhoneTheCommandAndTheButtonsStartAtTheSamePlace() {
        show(command(LONG))
        composeRule.onNodeWithText("Show all 37 lines").performClick()
        composeRule.waitForIdle()
        val lines = composeRule.onNodeWithTag("command-lines").getUnclippedBoundsInRoot()
        val allow = composeRule.onAllNodesWithText("Allow once").onLast().getUnclippedBoundsInRoot()
        assertEquals(20f, lines.left.value, 0.5f)
        assertEquals(20f, allow.left.value, 0.5f)
        capture("d-review-360", dark = true)
    }

    @Test
    fun shortDark() {
        show(command("rm -rf dist .turbo"))
        capture("d-short", dark = true)
    }

    private fun typed(dark: Boolean) {
        show(command(LONG).copy(draft = ComposerDraft("Only check the pages I changed")), dark)
        capture("d-type", dark)
    }

    @Test fun typedDark() = typed(dark = true)

    @Test fun typedLight() = typed(dark = false)

    @Test
    @Config(qualifiers = "w412dp-h400dp-xxhdpi")
    fun inALowRoomTheQuestionAndTheCommandShareARow() {
        show(command(LONG))
        capture("d-low", dark = true)
    }

    @Test fun longLargeText() = large("d-long-200", command(LONG))

    @Test fun questionLargeText() = large("d-question-200", ComposerFakes.question)

    @Test fun installLargeText() = large("p-agent-200", ComposerFakes.install)

    private fun large(name: String, state: ComposerUiState) {
        fontScale = 2f
        show(state)
        capture(name, dark = true)
    }

    @Test
    @Config(qualifiers = "w360dp-h800dp-xxhdpi")
    fun longOnANarrowPhone() {
        show(command(LONG))
        capture("d-long-360", dark = true)
    }

    private fun install(dark: Boolean) {
        show(ComposerFakes.install, dark)
        capture("p-agent", dark)
        SystemClock.sleep(800)
        composeRule.onNodeWithText("Review").performClick()
        composeRule.waitForIdle()
        capture("p-agent-review", dark)
    }

    @Test fun installDark() = install(dark = true)

    @Test fun installLight() = install(dark = false)

    private fun installSheet(name: String, state: ComposerUiState) {
        show(state.copy(sheet = ComposerSheet.Install(state.install!!.requestId)))
        capture(name, dark = true)
    }

    @Test fun installFieldsDark() = installSheet("p-agent-fields", ComposerFakes.installFields.reduce(ComposerEvent.Install(InstallEvent.Review)))

    @Test fun installProgramDark() = installSheet("p-agent-program", ComposerFakes.installProgram)

    @Test
    fun installDoneDark() {
        show(ComposerFakes.installDone)
        capture("p-agent-done", dark = true)
    }

    @Test
    fun browserDark() {
        show(ComposerFakes.browserConsent)
        capture("d-browser", dark = true)
    }

    @Test
    fun alwaysDark() {
        show(command(LONG).reduce(ComposerEvent.AskAlways("perm-approval", "allow-always", "Always allow", LONG)))
        composeRule.onAllNodesWithText("Always allow").onLast().assertIsDisplayed()
        composeRule.onNodeWithText("Cancel").assertIsDisplayed()
        capture("d-always", dark = true)
    }

    @Test
    fun questionDark() {
        show(ComposerFakes.question)
        capture("d-question", dark = true)
    }

    @Test
    fun formDark() {
        show(ComposerFakes.elicitationForm)
        capture("d-form", dark = true)
    }

    @Test
    fun planDark() {
        show(ComposerFakes.working, work = WorkFakes.chatWorking.state)
        capture("d-plan", dark = true)
    }

    @Test
    fun theWholeCommandOpensOverTheSameButtonsAndOneOfThemAnswers() {
        show(command(LONG))
        composeRule.onNodeWithText("Show all 37 lines").performClick()
        composeRule.onNodeWithTag("command-lines").assertIsDisplayed()
        val inSheet = composeRule.onAllNodesWithText("Allow once").onLast()
        inSheet.performClick()
        assertEquals("a tap right after the sheet opens is a double tap", listOf<ComposerEvent>(ComposerEvent.ShowCommand("perm-approval")), events)
        SystemClock.sleep(500)
        inSheet.performClick()
        assertEquals(ComposerEvent.RespondPermission("perm-approval", "allow-once"), events.last())
        composeRule.onNodeWithTag("command-lines").assertDoesNotExist()
    }

    @Test
    fun theSheetLeavesWithItsRequest() {
        show(command(LONG))
        composeRule.onNodeWithText("Show all 37 lines").performClick()
        composer = composer.copy(permission = ComposerFakes.approval.permission!!.copy(requestId = "next", toolTitle = LONG))
        composeRule.onNodeWithTag("command-lines").assertDoesNotExist()
        composeRule.onNodeWithText("Allow once").assertIsDisplayed()
    }

    @Test
    fun aCommandThatFitsHasNoShowAll() {
        show(command(List(6) { "echo ${it + 1}" }.joinToString("\n")))
        composeRule.onNodeWithTag("decision-command").assertIsDisplayed()
        composeRule.onNode(hasText("Show", substring = true) and hasAnyAncestor(hasTestTag("decision-card"))).assertIsNotDisplayed()
    }

    @Test
    fun oneEndlessLineSaysShowItAll() {
        show(command("x".repeat(5_000)))
        composeRule.onNodeWithText("Show it all").assertIsDisplayed()
    }

    private fun scrollIn(card: String) = composeRule.onNode(hasScrollAction() and (hasTestTag(card) or hasAnyAncestor(hasTestTag(card))))

    private fun SemanticsNodeInteraction.toTheEnd() = apply {
        performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, 100_000f) }
        composeRule.waitForIdle()
        assertTrue("it scrolled", scrolled() > 0f)
    }

    private fun SemanticsNodeInteraction.scrolled() = fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange].value()

    @Test
    fun theThreeAnswersAreEquallyWideWhileWordsStandUnderThem() {
        show(ComposerFakes.approval)
        fun widths() = listOf("Allow once", "Always", "Reject").map { label -> composeRule.onNodeWithText(label).getUnclippedBoundsInRoot().let { it.right - it.left }.value }
        assertTrue("the primary is the widest: ${widths()}", widths()[0] > widths()[1])
        composer = composer.copy(draft = ComposerDraft("Only the build folder"))
        composeRule.waitForIdle()
        widths().forEach { assertEquals("${widths()}", widths()[0], it, 0.5f) }
    }

    @Test
    fun theNextCommandOpensAtItsFirstLine() {
        show(command(LONG))
        scrollIn("decision-command").toTheEnd()
        composer = composer.copy(permission = composer.permission!!.copy(requestId = "next", toolTitle = "rm -rf ~/photos\n$LONG"))
        composeRule.waitForIdle()
        assertEquals(0f, scrollIn("decision-command").scrolled())
    }

    @Test
    fun theWholeCommandCanBeCopied() {
        show(command(LONG))
        composeRule.onNodeWithText("Show all 37 lines").performClick()
        composeRule.onNodeWithContentDescription("Copy the command").performClick()
        val clipboard = RuntimeEnvironment.getApplication().getSystemService(ClipboardManager::class.java)
        assertEquals(LONG, clipboard.primaryClip!!.getItemAt(0).text.toString())
    }

    @Test
    fun theNextWholeCommandOpensAtItsFirstLine() {
        show(command(List(200) { "echo $it" }.joinToString("\n")))
        composeRule.onNodeWithText("Show all 200 lines").performClick()
        composeRule.onNode(hasScrollAction() and hasAnyDescendant(hasTestTag("command-lines"))).toTheEnd()
        composer = composer.copy(permission = composer.permission!!.copy(requestId = "next"), sheet = ComposerSheet.Command("next"))
        composeRule.waitForIdle()
        assertEquals(0f, composeRule.onNode(hasScrollAction() and hasAnyDescendant(hasTestTag("command-lines"))).scrolled())
    }

    private fun step(heading: String) = QuestionStep(heading, List(12) { QuestionOption("o$it", "Choice ${it + 1}") }, selected = setOf("o0"))

    @Test
    fun theNextQuestionOpensAtItsHeading() {
        show(ComposerFakes.working.copy(question = AgentQuestion("q1", listOf(step("Which footer?"), step("Which header?")))))
        scrollIn("question-card").toTheEnd()
        SystemClock.sleep(500)
        composeRule.onNodeWithText("Next").performClick()
        composeRule.onNodeWithText("Which header?").assertIsDisplayed()
        scrollIn("question-card").toTheEnd()
        composer = composer.copy(question = AgentQuestion("q2", listOf(step("Which font?"), step("Which colour?")), index = 1))
        composeRule.onNodeWithText("Which colour?").assertIsDisplayed()
    }

    /** Twelve choices with the recommended one under the fold. */
    private val outOfSight = List(12) { QuestionOption("o$it", if (it == 10) "Choice 11 (Recommended)" else "Choice ${it + 1}") }
        .let { ComposerFakes.working.copy(question = AgentQuestion("q1", listOf(QuestionStep("Which footer?", it).preselect()))) }

    private fun aPickOutOfSight(reduced: Boolean) {
        show(outOfSight, reduced = reduced)
        val pick = composeRule.onNodeWithText("Choice 11")
        val answer = composeRule.onNodeWithText("Answer")
        pick.assertIsNotDisplayed()
        SystemClock.sleep(500)
        answer.performClick()
        composeRule.waitForIdle()
        val fade = scrollIn("question-card").getUnclippedBoundsInRoot().bottom - 34.dp
        val bottom = pick.assertIsDisplayed().getUnclippedBoundsInRoot().bottom
        assertTrue("$bottom is over the fade at $fade", bottom <= fade + 1.dp)

        answer.performClick()
        assertEquals("the second tap of a double tap sends nothing", emptyList<ComposerEvent>(), events)
        SystemClock.sleep(500)
        answer.performClick()
        assertEquals(listOf<ComposerEvent>(ComposerEvent.Question(QuestionEvent.Submit)), events)
    }

    @Test
    fun aPickTheReaderHasNotSeenIsShownBeforeItIsSent() = aPickOutOfSight(reduced = false)

    @Test
    fun aPickTheReaderHasNotSeenIsShownBeforeItIsSentWithoutAnimations() = aPickOutOfSight(reduced = true)

    @Test
    fun theAnswerButtonSaysWhatItSends() {
        show(outOfSight)
        fun says(state: String) = composeRule.onNodeWithText("Answer").assert(SemanticsMatcher.expectValue(SemanticsProperties.StateDescription, state))
        says("Picked: Choice 11. The first tap shows it.")
        SystemClock.sleep(500)
        composeRule.onNodeWithText("Answer").performClick()
        composeRule.waitForIdle()
        says("Picked: Choice 11")
    }

    @Test
    fun aQuestionThatTakesOnlyWordsHasNoAnswerButton() {
        show(ComposerFakes.working.copy(question = AgentQuestion("q1", listOf(QuestionStep("What is the new name?", emptyList(), allowFreeText = true).preselect()))))
        composeRule.onNodeWithText("Skip").assertIsDisplayed()
        composeRule.onNodeWithText("Answer").assertDoesNotExist()
    }

    @Test
    fun oneQuestionDark() {
        show(ComposerFakes.working.copy(question = ComposerFakes.questionSingle))
        capture("d-question-one", dark = true)
    }

    @Test
    fun oneQuestionLight() {
        show(ComposerFakes.working.copy(question = ComposerFakes.questionSingle), dark = false)
        capture("d-question-one", dark = false)
    }

    @Test
    fun theNextFormOpensAtItsMessage() {
        fun form(id: String, message: String) = ElicitationForm(id, message, List(9) { FormFieldUi("f$it", "Field ${it + 1}", FieldKind.Text) })
        show(ComposerFakes.working.copy(elicitation = form("f1", "Connect the first service")))
        scrollIn("elicitation-card").toTheEnd()
        composer = composer.copy(elicitation = form("f2", "Connect the second service"))
        composeRule.onNodeWithText("Connect the second service").assertIsDisplayed()
    }

    private companion object {
        val LONG = """
        cd ~/code/troupe-web/apps/landing && python3 - <<'PY'
        import json, re
        from pathlib import Path

        root = Path("content/pages")
        seen, broken = {}, []

        for page in sorted(root.glob("**/*.mdx")):
            text = page.read_text()
            front = re.match(r"---\n(.*?)\n---", text, re.S)
            if not front:
                broken.append((page, "no front matter"))
                continue
            meta = dict(
                line.split(":", 1)
                for line in front.group(1).splitlines()
                if ":" in line
            )
            slug = meta.get("slug", page.stem).strip()
            if slug in seen:
                broken.append((page, f"same slug as {seen[slug]}"))
            seen[slug] = page
            for link in re.findall(r"\]\((/[^)#]+)", text):
                if not (root / f"{link.strip('/')}.mdx").exists():
                    broken.append((page, f"dead link {link}"))

        for page, why in broken:
            print(f"{page}: {why}")

        Path("dist/links.json").write_text(
            json.dumps({k: str(v) for k, v in seen.items()}, indent=2)
        )
        if broken:
            raise SystemExit(f"{len(broken)} problems")
        print("all links are good")
        PY
        bun run build && bun run test:links
        """.trimIndent()
    }
}
