package dev.usetroupe.android.feature.chat.transcript.cards

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.cards.CardCall
import dev.usetroupe.android.core.cards.CardHeld
import dev.usetroupe.android.core.design.TroupeTheme
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowSystemClock
import java.time.Duration

/** What a reader sees of a card's tool calls: the question, and how each call ended. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w360dp-h800dp-xxhdpi")
class CardToolRowsTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val issue = buildJsonObject {
        put("title", "Login footer covers the button on small phones")
        put("labels", kotlinx.serialization.json.JsonArray(listOf(JsonPrimitive("bug"), JsonPrimitive("mobile"))))
        put("priority", 2)
    }

    private fun call(statement: String, tool: String, args: JsonElement = issue, mutation: Boolean = true) =
        CardCall("c/m/0", "", statement, tool, args, mutation)

    private val adds = call("adds", "mcp__tracker__create_issue")
    private val decided = mutableListOf<Pair<CardCall, Boolean>>()
    private val again = mutableListOf<CardCall>()

    private fun show(
        held: List<CardHeld> = emptyList(),
        needed: List<CardCall> = emptyList(),
        running: Int = 0,
        dark: Boolean = true,
        fontScale: Float = 1f,
    ) {
        composeRule.setContent {
            Framed(dark, fontScale) {
                CardToolRows(held, needed, running, waits = { false }, onAgain = { again += it }, onDecide = { call, allow -> decided += call to allow })
            }
        }
    }

    @Composable
    private fun Framed(dark: Boolean, fontScale: Float, content: @Composable () -> Unit) {
        TroupeTheme(dark = dark, reducedMotion = true) {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                Column(
                    Modifier.width(360.dp).testTag("frame").background(TroupeTheme.colors.terminalBg).padding(16.dp),
                    Arrangement.spacedBy(8.dp),
                ) { content() }
            }
        }
    }

    private fun shoot(name: String) = composeRule.onNodeWithTag("frame").captureRoboImage("build/outputs/roborazzi/cards/$name.png")

    private fun afterAMoment() {
        ShadowSystemClock.advanceBy(Duration.ofSeconds(1))
    }

    @Test
    fun `the question shows the tool and every argument`() {
        show(listOf(CardHeld.Asks(adds)))
        composeRule.onNodeWithText("Allow create_issue on tracker?").assertIsDisplayed()
        composeRule.onNodeWithTag("card-tool-args")
            .assertTextEquals("title: Login footer covers the button on small phones\nlabels: [\"bug\",\"mobile\"]\npriority: 2")
        composeRule.onNodeWithText("Allow once").assertHeightIsAtLeast(48.dp)
        shoot("tool-approval-dark")
    }

    @Test
    fun approvalInLight() {
        show(listOf(CardHeld.Asks(adds)), dark = false)
        shoot("tool-approval-light")
    }

    @Test
    fun approvalWithLargeText() {
        show(listOf(CardHeld.Asks(adds)), fontScale = 2f)
        composeRule.onNodeWithText("Don't allow").assertIsDisplayed()
        shoot("tool-approval-dark-font2")
    }

    @Test
    fun `Allow allows the call that is shown`() {
        show(listOf(CardHeld.Asks(adds)))
        afterAMoment()
        composeRule.onNodeWithText("Allow once").performClick()
        assertEquals(listOf(adds to true), decided)
    }

    @Test
    fun `Don't allow turns it down`() {
        show(listOf(CardHeld.Asks(adds)))
        afterAMoment()
        composeRule.onNodeWithText("Don't allow").performClick()
        assertEquals(listOf(adds to false), decided)
    }

    @Test
    fun `a tap already on its way when the question appears decides nothing`() {
        show(listOf(CardHeld.Asks(adds)))
        composeRule.onNodeWithText("Allow once").performClick()
        assertEquals(emptyList<Pair<CardCall, Boolean>>(), decided)
    }

    @Test
    fun `arguments that do not fit cannot be allowed`() {
        val long = buildJsonObject { put("body", "All of this would be written to the tracker. ".repeat(120)) }
        show(listOf(CardHeld.Asks(call("adds", "mcp__tracker__create_issue", long))))
        composeRule.onNodeWithText("Allow once").assertDoesNotExist()
        composeRule.onNodeWithText("That is too much to check here, so this card cannot run it.").assertExists()
        composeRule.onNodeWithText("Don't allow").assertExists()
    }

    @Test
    fun `one question at a time`() {
        val second = call("closes", "mcp__tracker__close_issue")
        show(listOf(CardHeld.Asks(adds), CardHeld.Asks(second)))
        composeRule.onAllNodesWithText("Allow once").assertCountEquals(1)
        composeRule.onNodeWithText("Allow create_issue on tracker?").assertExists()
    }

    @Test
    fun `how each call ended`() {
        val reads = call("issues", "mcp__tracker__list_issues", mutation = false)
        show(
            held = listOf(
                CardHeld.Declined(adds),
                CardHeld.Failed(call("closes", "mcp__tracker__close_issue"), "No answer came back, so it may have run. Check before you try again."),
                CardHeld.Failed(reads, "This computer cannot run tools for cards yet."),
            ),
            running = 1,
        )
        composeRule.onNodeWithText("create_issue on tracker did not run. You did not allow it.").assertExists()
        composeRule.onNodeWithText("list_issues on tracker did not finish. This computer cannot run tools for cards yet.").assertExists()
        composeRule.onNodeWithText("Working…").assertExists()
        shoot("tool-ended-dark")

        // Only the read can be asked again from here.
        composeRule.onNodeWithText("Try again").performClick()
        assertEquals(listOf(reads), again)
    }

    @Test
    fun `a card that reads says what`() {
        show(needed = listOf(call("issues", "mcp__tracker__list_issues", mutation = false), call("people", "mcp__crm__find", mutation = false)))
        composeRule.onNodeWithText("Reading find on crm, list_issues on tracker…").assertExists()
        shoot("tool-reading-dark")
    }

    @Test
    fun `a value cannot pass for another argument or hide a part of itself`() {
        val sly = buildJsonObject {
            put("note", "hello\nlabels: none")
            put("path", "a\u202Etxt.exe\u200B")
            put("na\nme", "x")
        }
        val shown = argsToCheck(call("adds", "t", sly))
        assertEquals("note: hello\n    labels: none\npath: a\\u202Etxt.exe\\u200B\nna\\nme: x", shown.text)
        assertFalse(shown.text.contains('\u202E'))
    }
}
