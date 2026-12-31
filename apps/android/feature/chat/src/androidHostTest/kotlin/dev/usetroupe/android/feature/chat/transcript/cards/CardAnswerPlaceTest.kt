package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeDown
import dev.usetroupe.android.core.cards.CardReply
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import java.time.Duration
import kotlinx.coroutines.CompletableDeferred
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowSystemClock

/** Where the list goes when an answer grows under a card: to its end, or nowhere while the reader is at work in a card. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xhdpi")
class CardAnswerPlaceTest : CardsTestBase() {
    /** Holds the answer of an allowed tool back. */
    private var gate = CompletableDeferred(Unit)
    private var failure: String? = null

    private fun withTools() {
        tools = CardTools { _, call, approved ->
            val why = failure
            when {
                why != null -> CardReply.Failed(why)
                call.mutation && !approved -> CardReply.Asks
                else -> {
                    gate.await()
                    CardReply.Done(Json.parseToJsonElement("""{"rows":["One"]}"""))
                }
            }
        }
    }

    private fun fence(program: String) = "```openui\n${program.trimIndent()}\n```"

    private val trip = fence($$"""
        $city = ""
        $day = ""
        root = Card([Input($city, "City", "text", "Where to?"), Input($day, "Day", "text", "When?"), Button("Go", @ToAssistant("Go to " + $city))])
    """)

    private val close = fence("""
        close = Mutation("mcp__tracker__close_issue", {number: 7})
        root = Card([Title("Crash on rotate"), Button("Close it", Action([@Run(close), @ToAssistant("Closed it.")])), Button("Go", @ToAssistant("Go on"))])
    """)

    /** More than a screen of it. */
    private val lines = List(40) { "Line $it" }.joinToString("\n\n")

    private fun field(name: String) = rule.onNodeWithContentDescription(name)

    /** A tap after the time in which a new question takes none. */
    private fun press(label: String) {
        ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
        rule.onNodeWithText(label).performClick()
        rule.waitForIdle()
    }

    private val message get() = TranscriptRow.User(key = "u2", messageId = "u2", text = sent.last(), pending = true)

    private fun theMessageShows() {
        newer = listOf(message)
        rule.waitForIdle()
    }

    /** More than a screen of it, within a second. */
    private fun theAnswerGrows() {
        val answer = (List(60) { "Step $it" } + END).joinToString("\n\n")
        newer = listOf(message.copy(pending = false), TranscriptRow.Assistant(key = "a2", messageId = "a2", markdown = answer))
        rule.waitForIdle()
    }

    private fun theEndShows() = rule.onNodeWithText(END).assertIsDisplayed()

    @Test
    fun `a second tap that sends nothing leaves the reader waiting for the answer`() {
        show(trip)
        rule.onNodeWithText("Go").performTouchInput { doubleClick() }
        assertEquals(1, sent.size)
        theMessageShows()
        theAnswerGrows()
        theEndShows()
    }

    @Test
    fun `a tool turned down after a message keeps the card in place`() {
        withTools()
        show(close)
        press("Close it")
        press("Go")
        theMessageShows()
        press("Don't allow")
        theAnswerGrows()
        rule.onNodeWithText("did not run", substring = true).assertIsDisplayed()
    }

    @Test
    fun `a read tried again after a message keeps the card in place`() {
        withTools()
        failure = "No connection."
        show(fence("""
            open = Query("mcp__tracker__list_issues", {}, {rows: []}, 30)
            root = Card([Title("Open issues"), Text(@Count(open.rows) + " open"), Button("Go", @ToAssistant("Go on"))])
        """))
        press("Go")
        theMessageShows()
        failure = null
        press("Try again")
        theAnswerGrows()
        rule.onNodeWithText("Open issues").assertIsDisplayed()
    }

    @Test
    fun `a tap in the field that still has the focus keeps the card in place`() {
        show(trip)
        field("City").performTextReplacement("Solo")
        press("Go")
        theMessageShows()
        field("City").performClick()
        theAnswerGrows()
        field("City").assertIsDisplayed()
    }

    @Test
    fun `typing on in the same field keeps the card in place`() {
        show(trip)
        field("City").performTextReplacement("Solo")
        press("Go")
        theMessageShows()
        field("City").performTextReplacement("Solo and Yogya")
        theAnswerGrows()
        field("City").assertIsDisplayed()
    }

    @Test
    fun `going on to another field keeps the card in place`() {
        show(trip)
        field("City").performTextReplacement("Solo")
        press("Go")
        theMessageShows()
        field("Day").performClick()
        // Past the time a touch counts: the field alone holds the card.
        ShadowSystemClock.advanceBy(Duration.ofSeconds(2))
        theAnswerGrows()
        field("Day").assertIsDisplayed()
    }

    @Test
    fun `the answer to a message that a tool's result sent comes into view`() {
        withTools()
        show(close)
        press("Close it")
        press("Allow once")
        assertEquals(listOf("Closed it."), sent)
        theMessageShows()
        theAnswerGrows()
        theEndShows()
    }

    @Test
    fun `the question of a tool comes into view under the button that asked for it`() {
        withTools()
        show("$lines\n\n$close")
        press("Close it")
        rule.onNodeWithText("Allow once").assertIsDisplayed()
        press("Allow once")
        assertEquals(listOf("Closed it."), sent)
    }

    @Test
    fun `a tool that answers late leaves a reader who types in another card where they are`() {
        withTools()
        show("$trip\n\n$lines\n\n$close")
        press("Close it")
        gate = CompletableDeferred()
        press("Allow once")
        repeat(4) { rule.onRoot().performTouchInput { swipeDown() } }
        field("City").performClick()
        ShadowSystemClock.advanceBy(Duration.ofSeconds(2))
        gate.complete(Unit)
        rule.waitForIdle()
        assertEquals(listOf("Closed it."), sent)
        theMessageShows()
        field("City").assertIsDisplayed()
        theAnswerGrows()
        field("City").assertIsDisplayed()
    }

    private companion object {
        const val END = "That is all of it."
    }
}
