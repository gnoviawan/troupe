package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import dev.usetroupe.android.feature.chat.transcript.TranscriptEvent
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What a reader sees and does with a card in a reply. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xhdpi")
class ReplyCardTest : CardsTestBase() {
    private fun fence(program: String, closed: Boolean = true) = "Before.\n\n```openui\n$program" + if (closed) "\n```\n\nAfter." else ""

    private fun sees(words: String) = rule.onNodeWithText(words, substring = true).assertIsDisplayed()

    private fun doesNotSee(words: String) = rule.onNodeWithText(words, substring = true).assertDoesNotExist()

    private val people = $$"""
        $people = 2
        root = Card([Slider($people, 1, 8, 1, "People"), Text("For " + $people + " people"), Button("Plan it", @ToAssistant("Plan for " + $people))])
    """.trimIndent()

    /** Moves the slider of [people], whose track goes from 1 to 8. */
    private fun drag(to: Int) =
        rule.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo)).performSemanticsAction(SemanticsActions.SetProgress) { it((to - 1) / 7f) }

    @Test
    fun `a card draws in place of its code and the words around it stay`() {
        show(fence(people))
        sees("For 2 people")
        sees("Before.")
        sees("After.")
        doesNotSee("root =")
    }

    @Test
    fun `with the setting off the reply shows the code and turning it on draws the card`() {
        on = false
        show(fence(people))
        sees("root =")
        doesNotSee("For 2 people")
        on = true
        sees("For 2 people")
        doesNotSee("root =")
    }

    @Test
    fun `other code stays code`() {
        show("```rust\nroot = Card([Text(\"Hi\")])\n```")
        sees("root =")
    }

    @Test
    fun `a program that draws nothing is code`() {
        show(fence("this is not a program"))
        sees("this is not a program")
    }

    @Test
    fun `while the reply arrives the card grows and never shows its code`() {
        streaming = true
        show(fence("root = Ca", closed = false))
        sees("Drawing the card")
        doesNotSee("root =")
        reply = fence("root = Card([one, two])\none = Text(\"First line\")\ntwo = Te", closed = false)
        sees("First line")
        doesNotSee("two =")
        reply = fence("root = Card([one, two])\none = Text(\"First line\")\ntwo = Text(\"Second line\")")
        streaming = false
        sees("First line")
        sees("Second line")
    }

    @Test
    fun `a message waits until the reply is complete`() {
        streaming = true
        show(fence(people))
        rule.onNodeWithText("Plan it").assertIsNotEnabled()
        streaming = false
        rule.onNodeWithText("Plan it").performClick()
        assertEquals(listOf("Plan for 2"), sent)
    }

    @Test
    fun `a control changes the card and its button sends what it says once`() {
        show(fence(people))
        drag(to = 5)
        sees("For 5 people")
        rule.onNodeWithText("Plan it").performTouchInput { doubleClick() }
        assertEquals(listOf("Plan for 5"), sent)
    }

    @Test
    fun `a card is as the reader left it when they come back to the chat`() {
        show(fence(people))
        drag(to = 7)
        inChat = false
        doesNotSee("For 7 people")
        inChat = true
        sees("For 7 people")
    }

    @Test
    fun `a card above the screen is ready before the reader scrolls to it`() {
        older = listOf(fence(people)) + List(40) { "Reply $it" }
        show("The last one.")
        doesNotSee("Plan it")
        assertNotNull(store.card("host/chat/o0/1").drawn?.root)
    }

    @Test
    fun `a typed word is in the message`() {
        show(fence($$"""
            $city = ""
            root = Card([Input($city, "City", "text", "Where to?"), Button("Go", @ToAssistant("Go to " + $city))])
        """.trimIndent()))
        rule.onNodeWithContentDescription("City").performTextReplacement("Solo")
        rule.onNodeWithText("Go").performClick()
        assertEquals(listOf("Go to Solo"), sent)
    }

    /** The message the card sent, and then a long answer that comes before a second is over. */
    private fun answered(last: String) {
        val message = TranscriptRow.User(key = "u2", messageId = "u2", text = sent.single(), pending = true)
        newer = listOf(message)
        rule.waitForIdle()
        val answer = (List(40) { "Step $it" } + last).joinToString("\n\n")
        newer = listOf(message.copy(pending = false), TranscriptRow.Assistant(key = "a2", messageId = "a2", markdown = answer))
        rule.waitForIdle()
    }

    @Test
    fun `the answer to a message from a card comes into view`() {
        show(fence(people))
        rule.onNodeWithText("Plan it").performClick()
        answered(last = "That is the plan.")
        sees("That is the plan.")
    }

    @Test
    fun `the answer comes into view while a field of the card has the keyboard`() {
        show(fence($$"""
            $city = ""
            root = Card([Input($city, "City", "text", "Where to?"), Button("Go", @ToAssistant("Go to " + $city))])
        """.trimIndent()))
        rule.onNodeWithContentDescription("City").performTextReplacement("Solo")
        rule.onNodeWithText("Go").performClick()
        answered(last = "That is the way to Solo.")
        sees("That is the way to Solo.")
    }

    @Test
    fun `a card that grows under a finger stays in place after it sent a message too`() {
        show(fence($$"""
            $more = false
            root = Card([Text("Top of the card"), Button("Go", @ToAssistant("Go on")), Button("More", @Set($more, true)), days])
            days = $more ? Col(@Each($${List(60) { it }}, "day", Text("Day " + day))) : null
        """.trimIndent()))
        rule.onNodeWithText("Go").performClick()
        rule.onNodeWithText("More").performClick()
        sees("Top of the card")
        rule.onNodeWithText("After.").assertIsNotDisplayed()
    }

    @Test
    fun `a pick from a list goes to the card`() {
        show(fence($$"""
            $room = "dbl"
            root = Card([Select($room, [{value: "sgl", label: "Single"}, {value: "dbl", label: "Double"}], "Room"), Caption("Picked " + $room)])
        """.trimIndent()))
        rule.onNodeWithText("Double").performClick()
        rule.onNodeWithText("Single").performClick()
        sees("Picked sgl")
        rule.onNodeWithText("Double").assertDoesNotExist()
    }

    @Test
    fun `a link asks first as every link in a reply does`() {
        show(fence("""root = Card([Button("Read the rules", @OpenUrl("https://example.com/rules"))])"""))
        rule.onNodeWithText("Read the rules").performClick()
        sees("https://example.com/rules")
        assertEquals(emptyList<TranscriptEvent>(), events)
        rule.onNodeWithText("Open").performClick()
        assertEquals(listOf<TranscriptEvent>(TranscriptEvent.OpenExternalLink("https://example.com/rules")), events)
    }

    @Test
    fun `a drawing with a group in it is drawn whole`() {
        show(fence("""root = Card([Svg([Circle(5, 5, 4), G([Line(0, 0, 9, 9)])], "0 0 10 10"), Text("Still here")])"""))
        rule.onAllNodesWithText("cannot be drawn", substring = true).assertCountEquals(0)
        sees("Still here")
    }
}
