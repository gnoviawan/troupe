package dev.usetroupe.android.feature.chat.composer

import android.os.SystemClock
import android.view.View
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import dev.usetroupe.android.core.design.PageHeader
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptScreen
import dev.usetroupe.android.feature.chat.transcript.TranscriptFakes
import dev.usetroupe.android.feature.chat.work.ChatWorkScreen
import dev.usetroupe.android.feature.chat.work.ChatWorkUiState
import dev.usetroupe.android.feature.chat.work.PlanItem
import dev.usetroupe.android.feature.chat.work.PlanStatus
import dev.usetroupe.android.feature.chat.work.WorkFakes
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Whatever an agent asks and however little room there is, the buttons that answer it and the input
 * are whole on the screen. The chat is laid out as the app does it, one dp to a pixel.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h1200dp-mdpi")
class DecisionRoomTest {
    @get:Rule
    val composeRule = createComposeRule()

    /** [height] is what a person sees: the window is taller by the keyboard when that is open. */
    private data class Room(val width: Int, val height: Int, val text: Float, val keyboard: Boolean)

    /**
     * [buttons] must be whole in every room, outside whatever scrolls, by the words a screen reader says, and
     * as tall as a thumb. So must [others], a little lower. The tray also shows what it asks about: a line of
     * one of the tags in [shows], and [question], which says what a yes would be to.
     */
    private data class Ask(
        val name: String,
        val composer: ComposerUiState,
        val buttons: List<String>,
        val work: ChatWorkUiState = WorkFakes.liveTurn.state,
        val listening: VoicePhase.Listening? = null,
        val shows: List<String> = emptyList(),
        val others: List<String> = listOf("Cancel turn"),
        val question: String? = null,
    )

    private val rooms = listOf(300, 420, 640, 915).flatMap { height ->
        listOf(360, 412).flatMap { width ->
            (if (height < 640) listOf(1f, 1.3f) else listOf(1f, 1.3f, 2f)).flatMap { text ->
                listOf(false, true).map { Room(width, height, text, keyboard = it) }
            }
        }
    }

    private var room by mutableStateOf(rooms.first())
    private var ask by mutableStateOf(Ask("nothing", ComposerFakes.working, emptyList()))
    private val events = mutableListOf<ComposerEvent>()
    private var opened = false
    private var still = true
    private lateinit var view: View

    @OptIn(ExperimentalLayoutApi::class)
    private fun chat() = composeRule.setContent {
        view = LocalView.current
        CompositionLocalProvider(LocalDensity provides Density(1f, room.text)) {
            TroupeTheme(dark = true, reducedMotion = still) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopStart) {
                    Column(Modifier.requiredSize(room.width.dp, (room.height + if (room.keyboard) KEYBOARD else 0).dp)) {
                        PageHeader(title = "Fix footer overlap on login", line = "troupe-web · main", onBack = {})
                        ChatWorkScreen(ask.work.copy(stripHidden = room.keyboard), onEvent = {}, modifier = Modifier.weight(1f)) { strip ->
                            ChatTranscriptScreen(
                                state = TranscriptFakes.LoginTestReply,
                                onEvent = {},
                                modifier = Modifier.consumeWindowInsets(WindowInsets.ime),
                                composer = {
                                    val listening = ask.listening
                                    // Where a keyboard is up the card is open, and so it is while somebody dictates.
                                    val opening = rememberComposerOpening()
                                    val open = room.keyboard || listening != null
                                    LaunchedEffect(open, opening.isOpen) { if (open) opening.open() else opening.close() }
                                    opened = opening.isOpen
                                    if (listening == null) {
                                        ChatComposer(ask.composer, onEvent = { events += it }, opening = opening, dock = strip)
                                    } else {
                                        ChatComposer(ask.composer, onEvent = {}, opening = opening, dock = strip, voice = StaticVoiceInput(listening))
                                    }
                                },
                            )
                        }
                    }
                }
            }
        }
    }

    private fun check(vararg asks: Ask) = checkIn(rooms, asks.toList()) { problems() }

    private fun checkIn(rooms: List<Room>, asks: List<Ask>, look: () -> List<String>) {
        chat()
        val problems = rooms.flatMap { next ->
            room = next
            composeRule.runOnIdle {
                val keyboard = Insets.of(0, 0, 0, if (next.keyboard) KEYBOARD else 0)
                ViewCompat.dispatchApplyWindowInsets(
                    view,
                    WindowInsetsCompat.Builder()
                        .setInsets(WindowInsetsCompat.Type.ime(), keyboard)
                        .setVisible(WindowInsetsCompat.Type.ime(), next.keyboard)
                        .build(),
                )
            }
            asks.flatMap { asked ->
                ask = asked
                composeRule.waitForIdle()
                assertEquals("the card is open in $next", next.keyboard || asked.listening != null, opened)
                look().map { "${asked.name} in $next: $it" }
            }
        }
        assertEquals("${problems.size} problems in ${rooms.size * asks.size} layouts\n${problems.take(40).joinToString("\n")}\n", 0, problems.size)
    }

    /**
     * In a room lower than [LOWEST_WITH_A_REQUEST] a request may be not there at all, so nobody answers what they
     * cannot read. The composer is whole all the same.
     */
    private fun lowProblems(): List<String> {
        val some = placed().any { node -> ask.buttons.any { node.words().startsWith(it) } }
        return problems(if (some || room.height >= LOWEST_WITH_A_REQUEST) ask else ask.copy(buttons = emptyList(), shows = emptyList(), question = null))
    }

    private fun placed() = composeRule.onAllNodes(SemanticsMatcher("any") { true }).fetchSemanticsNodes().filter { it.layoutInfo.isPlaced }

    private fun problems(ask: Ask = this.ask): List<String> {
        val nodes = placed()
        val tappable = nodes.filter { SemanticsActions.OnClick in it.config }
        val pinned = tappable.filterNot { it.scrolls() }
        val own = if (ask.listening == null) listOf("Add to chat") + ask.others else listOf("Cancel dictation", "Use dictated text") + ask.others
        val wanted = (ask.buttons + own).mapNotNull { words ->
            val button = pinned.firstOrNull { it.words().startsWith(words) }
            when {
                button == null -> "no \"$words\""
                button.size.height < (if (words in ask.buttons) 44 else 32) || !button.whole() -> "\"$words\" is cut: ${button.place()}"
                else -> null
            }
        }
        val input = nodes.firstOrNull { SemanticsActions.SetText in it.config && it.words() == "Message" }
        val typing = ask.listening == null
        val field = if (typing && (input == null || input.boundsInRoot.height < 24)) listOf("the input is cut: ${input?.place()}") else emptyList()
        val others = pinned.filter { !it.whole() }.map { "\"${it.words()}\" is cut: ${it.place()}" }
        val covered = pinned.filter { button -> (ask.buttons + ask.others).any { button.words().startsWith(it) } }.flatMap { button ->
            pinned.filter { it.id != button.id && it.place().deflate(1f).overlaps(button.place()) }.map { "\"${button.words()}\" shares its place with \"${it.words()}\"" }
        }
        val seen = nodes.filter { it.config.getOrNull(SemanticsProperties.TestTag) in ask.shows }
        val blind = if (ask.shows.isEmpty() || seen.any { it.boundsInRoot.height >= 18 }) emptyList() else listOf("nothing of ${ask.shows} is seen: ${seen.map { it.boundsInRoot }}")
        val asked = ask.question?.let { question -> nodes.any { question in it.words() && it.boundsInRoot.height >= 18 } } ?: true
        val mute = if (asked) emptyList() else listOf("\"${ask.question}\" is not on the screen")
        return (wanted + field + others + covered + blind + mute).distinct()
    }

    private fun SemanticsNode.words(): String =
        (config.getOrNull(SemanticsProperties.ContentDescription) ?: config.getOrNull(SemanticsProperties.Text)?.map { it.text }).orEmpty().joinToString(" ")

    private fun SemanticsNode.place() = Rect(positionInRoot, size.toSize())

    /** Nothing cuts it: not the edge of the screen, the keyboard, or what is around it. */
    private fun SemanticsNode.whole(): Boolean {
        val place = place()
        val seen = boundsInRoot
        return place.left >= -1 && place.top >= -1 && place.right <= room.width + 1 && place.bottom <= room.height + 1 &&
            seen.width >= place.width - 1 && seen.height >= place.height - 1
    }

    private fun SemanticsNode.scrolls() = generateSequence(parent) { it.parent }.any { SemanticsProperties.VerticalScrollAxisRange in it.config || SemanticsProperties.HorizontalScrollAxisRange in it.config }

    private fun command(name: String, words: String) =
        ComposerFakes.approval.copy(permission = ComposerFakes.approval.permission!!.copy(requestId = name, toolTitle = words))

    private fun lines(count: Int) = List(count) { "echo \"line ${it + 1} of a script\" >> build/report.txt" }.joinToString("\n")

    private val answers = listOf("Allow once", "Always", "Reject")
    private val oneLine = listOf("decision-command", "decision-brief", "decision-least")
    private val send = listOf("Send message")
    private val queue = listOf("Queue message", "Cancel turn")
    private val failed = listOf("Try again", "Details", "Dismiss error", "Cancel turn")
    private val typed = ComposerDraft("Only check the pages I changed")

    @Test
    fun aCommandOfAnyLength() = check(
        *listOf(1, 6, 37, 400).map { Ask("$it lines", command("c$it", lines(it)), answers, shows = oneLine, question = RUN) }.toTypedArray(),
        Ask("5000 characters", command("wide", "x".repeat(5_000)), answers, shows = oneLine, question = RUN),
        Ask("words under a command", command("typed", lines(37)).copy(draft = typed), answers, shows = oneLine, others = send, question = RUN),
    )

    @Test
    fun aBrowser() = check(
        Ask("a browser", ComposerFakes.browserConsent, listOf("Allow", "Reject"), question = "Open a browser on this computer?"),
        Ask("words under a browser", ComposerFakes.browserConsent.copy(draft = typed), listOf("Allow", "Reject"), others = send, question = "Open a browser on this computer?"),
    )

    @Test
    fun anInstall() = check(
        Ask("an address", ComposerFakes.install, listOf("Review", "Decline"), question = "Add the Linear connector?"),
        Ask("a program and a problem", ComposerFakes.installProgram, listOf("Review", "Decline"), question = "Add the Files connector?"),
        Ask("words under an install", ComposerFakes.installFields.copy(draft = typed), listOf("Review", "Decline"), others = send, question = "Add the Postgres connector?"),
        Ask("an install that ended", ComposerFakes.installDone.copy(busy = true), listOf("Done")),
    )

    private fun question(options: Int, ownWords: Boolean = true) = ComposerFakes.working.copy(
        question = AgentQuestion(
            requestId = "q$options",
            steps = listOf(
                QuestionStep(
                    heading = "Which footer should signup use?",
                    options = List(options) { QuestionOption("o$it", "Footer number ${it + 1}", "Shared component, one place to change") },
                    allowFreeText = ownWords,
                    selected = setOf("o0"),
                ),
            ),
        ),
    )

    @Test
    fun aQuestion() = check(
        *listOf(2, 12).map { Ask("$it options", question(it), listOf("Answer", "Skip")) }.toTypedArray(),
        Ask("words under a question", question(12).copy(draft = typed), listOf("Answer", "Skip"), others = send),
        Ask("words under choices only", question(12, ownWords = false).copy(draft = typed), listOf("Answer", "Skip"), others = queue),
    )

    private fun form(fields: Int) = ComposerFakes.working.copy(
        elicitation = ElicitationForm(
            requestId = "f$fields",
            message = "The GitHub connector needs a few details before it can open the pull request",
            fields = List(fields) { FormFieldUi("f$it", "Field ${it + 1}", if (it % 3 == 2) FieldKind.Bool else FieldKind.Text, description = "Stored on this computer only.") },
        ),
    )

    @Test
    fun aForm() = check(
        *listOf(1, 9).map { Ask("$it fields", form(it), listOf("Save", "Skip")) }.toTypedArray(),
        Ask("words under a form", form(9).copy(draft = typed), listOf("Save", "Skip"), others = send),
    )

    private fun plan(steps: Int) = WorkFakes.chatWorking.state.copy(
        plan = List(steps) { PlanItem("Step ${it + 1} of the plan, with a few words", if (it == 1) PlanStatus.InProgress else PlanStatus.Pending) },
    )

    @Test
    fun aPlan() = check(*listOf(4, 30).map { Ask("$it steps", ComposerFakes.working, emptyList(), plan(it)) }.toTypedArray())

    private val failure = ComposerNotice.TurnError(message = "The provider returned an error. ".repeat(40), code = "-32603", data = "overloaded")

    @Test
    fun severalThingsAtOnce() {
        val queue = List(3) { QueuedPrompt("q$it", "Then do part ${it + 1}") }
        val long = command("both", lines(37))
        check(
            Ask("a command over a queue and a plan", long.copy(queue = queue), answers, plan(30), shows = oneLine),
            Ask("a command and a question", long.copy(question = question(12).question), answers),
            Ask("a command and a long failure", long.copy(notice = failure), answers),
            Ask("a question over a queue", question(12).copy(queue = queue), listOf("Answer", "Skip"), plan(4)),
            Ask("a form and a long failure", form(9).copy(notice = failure), listOf("Save", "Skip")),
            Ask("a long failure over a queue", ComposerFakes.working.copy(notice = failure, queue = queue), emptyList(), plan(30), others = failed),
        )
    }

    @Test
    fun aUsageLimit() {
        fun ask(name: String, state: ComposerUiState, way: String) = Ask(name, state.copy(busy = true), listOf(way, "Other agent"))
        val files = ComposerDraft(attachments = MenuFakes.attachments.draft.attachments)
        check(
            ask("a limit", ComposerFakes.limitReached, "Go on with Personal"),
            ask("a limit with an email for a name", ComposerFakes.limitLongName, "Go on with a.very"),
            ask("a limit over files", ComposerFakes.limitReached.copy(draft = files), "Go on with Personal"),
        )
    }

    @Test
    fun wordsThatChangeWhereThereIsNoRoomForThem() {
        room = Room(360, 300, 1f, keyboard = false)
        ask = Ask("a limit", ComposerFakes.limitReached.copy(busy = true), emptyList())
        chat()
        val long = command("no room", lines(37))
        listOf(
            ComposerFakes.limitLongName.copy(busy = true),
            long.copy(notice = failure),
            long.copy(notice = failure.copy(message = "Another error. ".repeat(40))),
        ).forEach {
            ask = Ask("no room", it, emptyList())
            composeRule.waitForIdle()
            assertEquals(emptyList<String>(), problems())
        }
    }

    @Test
    fun aComposerThatHoldsMore() {
        val files = ComposerDraft(attachments = MenuFakes.attachments.draft.attachments)
        val long = command("full", lines(37))
        val words = VoicePhase.Listening(text = "run the tests again and tell me which of them are slow, then fix the slowest one")
        check(
            Ask("a command over files", long.copy(draft = files), answers, others = send),
            Ask("a question over files", question(12).copy(draft = files), listOf("Answer", "Skip"), others = queue),
            Ask("a question over words and files", question(12).copy(draft = typed.copy(attachments = files.attachments)), listOf("Answer", "Skip"), others = queue),
            Ask("a command over words and files", long.copy(draft = typed.copy(attachments = files.attachments)), answers, others = send),
            Ask("a long failure over files", ComposerFakes.working.copy(notice = failure, draft = files), emptyList(), others = failed),
            Ask("a command over an edited message", long.copy(draft = ComposerDraft("Fix it"), editing = true), answers, others = send),
            Ask("a command over an edited message with files", long.copy(draft = files, editing = true), answers, others = send),
            Ask("a command while dictating", long, answers, listening = words, others = emptyList()),
            Ask("a command while dictation stopped", long, answers, listening = words.copy(problem = VoiceProblem.Microphone), others = listOf("Try again")),
        )
    }

    private val inLowRooms = listOf(
        Ask("a command", command("low", lines(37)), answers, work = ChatWorkUiState(), shows = oneLine, question = RUN),
        Ask("a question", question(12), listOf("Answer", "Skip"), work = ChatWorkUiState()),
        Ask("a form", form(9), listOf("Save", "Skip"), work = ChatWorkUiState()),
        Ask("an install", ComposerFakes.install, listOf("Review", "Decline"), work = ChatWorkUiState(), question = "Add the Linear connector?"),
        Ask("words", ComposerFakes.working.copy(busy = false, draft = typed), emptyList(), work = ChatWorkUiState(), others = send),
    )

    /** A small window beside another one, and a keyboard with a row of its own. */
    @Test
    fun everyRoomBetweenTheLowestAndTheFirst() = checkIn(
        (300 downTo 140 step 10).flatMap { height ->
            listOf(360, 412).flatMap { width -> listOf(false, true).map { Room(width, height, 1f, keyboard = it) } }
        },
        inLowRooms,
    ) { lowProblems() }

    /** Turned, a phone has 330 dp, and about 140 over its keyboard. */
    @Test
    @Config(qualifiers = "w920dp-h1200dp-mdpi")
    fun aTurnedPhone() = checkIn(
        listOf(640, 915).flatMap { width ->
            listOf(300, 330).map { Room(width, it, 1f, keyboard = false) } + listOf(140, 160, 200).map { Room(width, it, 1f, keyboard = true) }
        },
        inLowRooms,
    ) { lowProblems() }

    @Test
    fun theButtonsAreWholeInEveryFrameOfAMove() {
        still = false
        composeRule.mainClock.autoAdvance = false
        room = Room(412, 640, 1f, keyboard = false)
        ask = Ask("nothing", ComposerFakes.working, emptyList())
        chat()
        composeRule.mainClock.advanceTimeBy(1_000)
        val asked = Ask("it arrives", command("moves", lines(37)), answers, others = emptyList())
        val cut = listOf(asked, asked.copy(name = "words fold it", composer = asked.composer.copy(draft = typed)), asked.copy(name = "it opens again")).flatMap { next ->
            ask = next
            composeRule.mainClock.advanceTimeByFrame()
            composeRule.mainClock.advanceTimeByFrame()
            (0 until 30).flatMap { frame -> problems().map { "${next.name}, frame $frame: $it" }.also { composeRule.mainClock.advanceTimeByFrame() } }
        }
        assertEquals(emptyList<String>(), cut)
    }

    /** What went wrong is one tap away as long as the command can still show its least over its answers. */
    @Test
    fun aFailureBehindALongCommandKeepsItsRow() {
        ask = Ask("37 lines", command("behind", lines(37)).copy(notice = failure), answers, plan(30), shows = oneLine, question = RUN)
        room = Room(412, 915, 1f, keyboard = false)
        chat()
        listOf(915, 640, 400, 340).forEach { height ->
            room = room.copy(height = height)
            composeRule.waitForIdle()
            val row = composeRule.onAllNodes(hasText("The agent stopped")).fetchSemanticsNodes().filter { it.layoutInfo.isPlaced }
            assertEquals("the failure at $height", 1, row.size)
            assertEquals("at $height", emptyList<String>(), problems())
        }
    }

    /** Down to a room with no Allow. The lowest ones before it have one row for the question and the first line. */
    @Test
    fun aShortRoomShowsTheFirstLineAndOpensTheRest() {
        ask = Ask("37 lines", command("short", lines(37)), answers, work = ChatWorkUiState(), shows = oneLine, question = RUN)
        room = Room(360, 300, 1f, keyboard = false)
        chat()
        val rows = (300 downTo 200 step 6).mapNotNull { height ->
            room = room.copy(height = height)
            composeRule.waitForIdle()
            val nodes = composeRule.onAllNodes(SemanticsMatcher("any") { true }).fetchSemanticsNodes().filter { it.layoutInfo.isPlaced }
            if (nodes.none { it.words().startsWith("Allow once") }) return@mapNotNull null
            assertEquals("at $height", emptyList<String>(), problems())
            nodes.single { SemanticsActions.OnClick in it.config && "Show all 37 lines" in it.words() }.words()
        }
        assertEquals("$RUN Show all 37 lines: ${lines(37).lines().first()}", rows.last())
    }

    @Test
    fun aRoomTooLowForTheCommandHasNoAllow() {
        room = Room(412, 200, 1f, keyboard = false)
        ask = Ask("37 lines", command("low", lines(37)), emptyList())
        chat()
        val placed = composeRule.onAllNodes(hasText("Allow once")).fetchSemanticsNodes().filter { it.layoutInfo.isPlaced }
        assertEquals(emptyList<SemanticsNode>(), placed)
        SystemClock.sleep(500)
        room = Room(412, 420, 1f, keyboard = false)
        ask = ask.copy(composer = ask.composer.copy(draft = ComposerDraft("Do something else")))
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Allow once").performClick()
        composeRule.onNodeWithTag("composer-send").performClick()
        assertEquals("it came under a finger that was there already", emptyList<ComposerEvent>(), answers())
        SystemClock.sleep(500)
        composeRule.onNodeWithTag("composer-send").performClick()
        composeRule.onNodeWithText("Allow once").performClick()
        assertEquals(listOf(ComposerEvent.Send, ComposerEvent.RespondPermission("low", "allow-once")), answers())
    }

    private fun answers() = events.filterNot { it is ComposerEvent.DraftChanged }

    private companion object {
        const val RUN = "Run this command?"
        const val KEYBOARD = 280

        /** The header and the line of the composer take 126, a question with its buttons about 110. */
        const val LOWEST_WITH_A_REQUEST = 260
    }
}
