package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.height
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.TroupeTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The chat's top bar in each state of the chat UI v2 mockup's `header()`: the logo, `project ·
 * branch`, then the status. Reduced motion holds the spinner still.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(qualifiers = "w412dp-h915dp-xxhdpi")
class ChatTopBarScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val chat = ShellUiState(
        title = "Fix footer overlap on login",
        place = "troupe-web",
        agentName = "Claude Code",
        agentLogo = AgentLogoSpec(templateId = "claude-acp"),
        chatOnScreen = "footer",
        chats = listOf(HomeChat(id = "footer", title = "Fix footer overlap on login", open = true)),
    )

    private fun capture(
        name: String,
        status: ChatHeaderStatus? = null,
        state: ShellUiState = chat,
        branch: String? = "main",
        dark: Boolean = true,
        fontScale: Float = 1f,
        onEvent: (ShellEvent) -> Unit = {},
    ) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale)) {
                    Box(Modifier.fillMaxWidth().background(TroupeTheme.colors.background).testTag(TAG)) {
                        ChatTopBar(state = state, onBack = {}, onEvent = onEvent, status = status, branch = branch)
                    }
                }
            }
        }
        composeRule.onNodeWithTag(TAG).captureRoboImage("build/outputs/roborazzi/chat-header/$name.png")
    }

    @Test
    fun idle() {
        capture("idle")
        composeRule.onNodeWithText("troupe-web \u00B7 main").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Claude Code").assertIsDisplayed()
        ChatHeaderStatus.entries.forEach { composeRule.onAllNodesWithText(it.label).assertCountEquals(0) }
    }

    private val events = mutableListOf<ShellEvent>()

    /** `c-chat`: how many others wait. One tap goes to the next of them. */
    @Test
    fun othersWait() {
        capture("c-chat_dark", state = chat.copy(title = "Add dark mode to settings", attentionCount = 3, nextWaiting = "c-footer"), onEvent = events::add)
        composeRule.onNodeWithContentDescription("3 more waiting").performClick()
        composeRule.onNodeWithContentDescription("Back").assertIsDisplayed()
        composeRule.onNodeWithContentDescription("Chat menu").performClick()
        assertEquals(listOf(ShellEvent.SelectChat("c-footer"), ShellEvent.OpenChatMenu()), events)
    }

    @Test
    fun othersWaitLight() = capture("c-chat_light", state = chat.copy(title = "Add dark mode to settings", attentionCount = 3), dark = false)

    @Test
    @Config(qualifiers = "w360dp-h800dp-xxhdpi")
    fun othersWaitLargeText() =
        capture("c-chat_dark-font2", ChatHeaderStatus.NeedsYou, state = chat.copy(title = "Add dark mode to settings", attentionCount = 112), fontScale = 2f)

    /** Both lines are whole: the header grows with the text. */
    @Test
    @Config(qualifiers = "w360dp-h800dp-xxhdpi")
    fun atTwiceTheTextSizeNoLineIsCutThroughItsLetters() {
        capture("font2", ChatHeaderStatus.Working, fontScale = 2f)
        val header = composeRule.onNodeWithTag(TAG).getUnclippedBoundsInRoot()
        val title = composeRule.onNodeWithText(chat.title).getUnclippedBoundsInRoot()
        val place = composeRule.onNodeWithText("troupe-web \u00B7 main").getUnclippedBoundsInRoot()
        assertTrue("letters of 30 and 28sp are 36 and 34dp high: $title, $place", title.height >= 35.dp && place.height >= 33.dp)
        assertTrue("$title over $place in $header", title.top >= header.top && title.bottom <= place.top && place.bottom <= header.bottom)
        composeRule.onNodeWithText("Working").assertIsDisplayed()
    }

    /** Until the computer lists a new chat, none of the menu's rows could do what it says. */
    @Test
    fun aChatThatIsStartingHasNoMenu() {
        capture("starting", ChatHeaderStatus.Working, state = chat.copy(chatOnScreen = "new:1", chats = emptyList()))
        composeRule.onNodeWithContentDescription("Chat menu").assertDoesNotExist()
        composeRule.onNodeWithContentDescription("Back").assertIsDisplayed()
    }

    @Test
    fun idleLight() = capture("idle_light", dark = false)

    @Test
    fun working() {
        capture("working", ChatHeaderStatus.Working)
        composeRule.onNodeWithText("Working").assertIsDisplayed()
    }

    @Test
    fun needsYou() {
        capture("needs-you", ChatHeaderStatus.NeedsYou)
        composeRule.onNodeWithText("Needs you").assertIsDisplayed()
    }

    @Test
    fun needsYouLight() = capture("needs-you_light", ChatHeaderStatus.NeedsYou, dark = false)

    @Test
    @Config(qualifiers = "w320dp-h740dp-xxhdpi")
    fun waitsForAnswerOnANarrowPhone() {
        capture("waits-for-answer_320", ChatHeaderStatus.WaitsForAnswer)
        composeRule.onNodeWithText("Waiting for an answer").assertIsDisplayed()
    }

    @Test
    fun stopped() {
        capture("stopped", ChatHeaderStatus.Stopped)
        composeRule.onNodeWithText("Stopped").assertIsDisplayed()
    }

    @Test
    fun failed() {
        capture("failed", ChatHeaderStatus.Failed)
        composeRule.onNodeWithText("Failed").assertIsDisplayed()
    }

    @Test
    fun reconnecting() {
        capture("reconnecting", ChatHeaderStatus.Reconnecting)
        composeRule.onNodeWithText("Reconnecting").assertIsDisplayed()
    }

    @Test
    fun noBranch() {
        capture("no-branch", branch = null)
        composeRule.onNodeWithText("troupe-web").assertIsDisplayed()
    }

    /** A long title and a long branch fade at the end; the status word keeps its room. */
    @Test
    fun longTextFades() {
        val long = chat.copy(title = "Fix the footer overlap on the login and signup pages on small phones in landscape")
        capture("long-fade", ChatHeaderStatus.Working, state = long, branch = "chat/fix-footer-overlap-on-login-and-signup-pages")
        composeRule.onNodeWithText("Working").assertIsDisplayed()
        composeRule.onNodeWithText(long.title).assertIsDisplayed()
    }

    /** No logo known: the agent's first letter, or the Bot when the agent is unknown too. */
    @Test
    fun unknownAgent() = capture("unknown-agent", state = chat.copy(agentName = null, agentLogo = null))

    private companion object {
        const val TAG = "chat-header"
    }
}
