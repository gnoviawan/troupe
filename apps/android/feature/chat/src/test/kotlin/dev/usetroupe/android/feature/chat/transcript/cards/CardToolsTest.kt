package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.cards.CardCall
import dev.usetroupe.android.core.cards.CardReply
import kotlinx.coroutines.CompletableDeferred
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration

/** A card that uses the project's tools, in a chat, against tools that keep the host's rule: no word of the reader, no change. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w360dp-h800dp-xxhdpi")
class CardToolsTest : CardsTestBase() {
    /** Each call that came, and whether it said that the reader allowed it. */
    private val asked = mutableListOf<Pair<CardCall, Boolean>>()
    private val reads = setOf("mcp__tracker__list_issues")

    /** Holds every answer back while a test looks at the card before it. */
    private var gate = CompletableDeferred(Unit)
    private var failure: String? = null

    private fun withTools() {
        tools = CardTools { chat, call, approved ->
            assertEquals("host/chat", chat)
            asked += call to approved
            gate.await()
            val why = failure
            when {
                why != null -> CardReply.Failed(why)
                call.tool !in reads && !approved -> CardReply.Asks
                else -> CardReply.Done(Json.parseToJsonElement("""{"rows":["Footer covers the button","Crash on rotate"]}"""))
            }
        }
    }

    private fun fence(program: String) = "```openui\n${program.trimIndent()}\n```"

    private val issues = fence(
        $$"""
        $who = "me"
        open = Query("mcp__tracker__list_issues", {assignee: $who}, {rows: []}, 30)
        root = Card([Title("Open issues"), Text(@Count(open.rows) + " open"), Button("Everyone", @Set($who, "all"))])
        """,
    )

    private val close = fence(
        """
        close = Mutation("mcp__tracker__close_issue", {number: 7, comment: "Fixed in 0.8"})
        root = Card([Title("Crash on rotate"), Button("Close it", Action([@Run(close), @ToAssistant("Closed it.")]))])
        """,
    )

    private fun sees(words: String) = rule.onNodeWithText(words, substring = true).assertIsDisplayed()

    private fun doesNotSee(words: String) = rule.onNodeWithText(words, substring = true).assertDoesNotExist()

    private fun press(label: String) {
        ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
        rule.onNodeWithText(label).performClick()
        rule.waitForIdle()
    }

    private fun pass(seconds: Int) {
        rule.mainClock.advanceTimeBy(seconds * 1_000L)
        rule.waitForIdle()
    }

    private fun shoot(name: String) = rule.onRoot().captureRoboImage("build/outputs/roborazzi/cards/$name.png")

    @Test
    fun `a card reads by itself and shows the answer`() {
        withTools()
        gate = CompletableDeferred()
        show(issues)
        sees("Reading list_issues on tracker…")
        shoot("tools-card-reading")
        gate.complete(Unit)
        sees("2 open")
        doesNotSee("Reading")
        assertEquals(listOf(false), asked.map { it.second })
    }

    @Test
    fun `a read on its way is not asked twice`() {
        withTools()
        gate = CompletableDeferred()
        show(issues)
        inChat = false
        rule.waitForIdle()
        inChat = true
        pass(2)
        assertEquals(1, asked.size)
    }

    @Test
    fun `a card nobody sees stops reading again`() {
        withTools()
        show(issues)
        pass(31)
        assertEquals(2, asked.size)
        inChat = false
        rule.waitForIdle()
        pass(200)
        assertEquals(2, asked.size)
    }

    @Test
    fun `a reply that still arrives calls nothing`() {
        withTools()
        streaming = true
        show(issues)
        pass(1)
        assertTrue(asked.isEmpty())
        streaming = false
        sees("2 open")
    }

    @Test
    fun `a tool that changes something runs once the reader allowed that call`() {
        withTools()
        show(close)
        press("Close it")
        sees("Allow close_issue on tracker?")
        sees("number: 7\ncomment: Fixed in 0.8")
        shoot("tools-card-approval")
        assertEquals(listOf(false), asked.map { it.second })
        assertTrue(sent.isEmpty())

        press("Allow once")
        assertEquals(listOf(false, true), asked.map { it.second })
        assertEquals(asked[0].first, asked[1].first)
        assertEquals(listOf("Closed it."), sent)
        doesNotSee("Allow close_issue")
    }

    @Test
    fun `a tool that the reader turned down does not run`() {
        withTools()
        show(close)
        press("Close it")
        press("Don't allow")
        sees("close_issue on tracker did not run. You did not allow it.")
        shoot("tools-card-declined")
        assertEquals(listOf(false), asked.map { it.second })
        assertTrue(sent.isEmpty())
    }

    @Test
    fun `a question waits while the reader is somewhere else`() {
        withTools()
        show(close)
        press("Close it")
        inChat = false
        rule.waitForIdle()
        inChat = true
        sees("Allow close_issue on tracker?")
        assertEquals(1, asked.size)
    }

    @Test
    fun `a card without its tools still works`() {
        withTools()
        failure = "This computer cannot run tools for cards yet."
        show(issues)
        sees("list_issues on tracker did not finish. This computer cannot run tools for cards yet.")
        sees("0 open")
        shoot("tools-card-no-tools")
        failure = null
        press("Try again")
        pass(1)
        sees("2 open")
    }

    @Test
    fun `while a call runs the card says so`() {
        withTools()
        show(close)
        press("Close it")
        gate = CompletableDeferred()
        press("Allow once")
        sees("Working…")
        shoot("tools-card-running")
        gate.complete(Unit)
        doesNotSee("Working…")
    }
}
