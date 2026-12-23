package dev.usetroupe.android.feature.projects.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.assertIsDisplayed
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.AgentLogoSpec
import dev.usetroupe.android.core.design.TroupeTheme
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
    )

    private fun capture(
        name: String,
        status: ChatHeaderStatus? = null,
        state: ShellUiState = chat,
        branch: String? = "main",
        dark: Boolean = true,
    ) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Box(Modifier.fillMaxWidth().background(TroupeTheme.colors.background).testTag(TAG)) {
                    ChatTopBar(state = state, onBack = {}, onEvent = {}, status = status, branch = branch)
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
