package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.AgentLogo
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeRadii
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetLayer
import dev.usetroupe.android.feature.chat.composer.ChatComposer
import dev.usetroupe.android.feature.chat.composer.ComposerFakes
import dev.usetroupe.android.feature.chat.composer.ComposerNotice
import dev.usetroupe.android.feature.chat.composer.ComposerOverlays
import dev.usetroupe.android.feature.chat.composer.ComposerUiState
import dev.usetroupe.android.feature.chat.work.LocalWorkEnvironment
import dev.usetroupe.android.feature.chat.work.WorkEnvironment
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The redesign's chat states at 412x915dp (mockup `c-thinking`, `c-message-actions`,
 * `c-chat-error` and the in-chat error notice), dark and light, reduced motion on so captures are
 * still. The header is a stand-in for the shell's; the composer is the real one.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class TranscriptStatesScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun screen(
        state: ChatTranscriptUiState,
        dark: Boolean,
        title: String,
        status: String? = null,
        composer: ComposerUiState? = ComposerFakes.composerEmpty,
    ) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalWorkEnvironment provides WorkEnvironment(nowMs = TranscriptFakes.THINKING_STARTED_AT + 3_000)) {
                    SheetLayer(Modifier.background(TroupeTheme.colors.terminalBg)) {
                        Column(Modifier.fillMaxSize()) {
                            StandInChatHeader(title, state.agent, status)
                            Box(Modifier.weight(1f)) {
                                ChatTranscriptScreen(
                                    state = state,
                                    onEvent = {},
                                    composer = { composer?.let { ChatComposer(it, onEvent = {}) } },
                                )
                            }
                        }
                        composer?.let { ComposerOverlays(it, onEvent = {}) }
                    }
                }
            }
        }
    }

    private fun capture(name: String) {
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/transcript-states/$name.png")
    }

    private fun thinking(dark: Boolean) {
        screen(TranscriptFakes.ThinkingTurn, dark, "Retry uploads on network drops", composer = ComposerFakes.composerBusy)
        capture("c-thinking_${theme(dark)}")
    }

    @Test fun thinkingDark() = thinking(dark = true)

    @Test fun thinkingLight() = thinking(dark = false)

    private fun messageActions(dark: Boolean) {
        screen(TranscriptFakes.LoginTestReply, dark, "Fix the flaky login test")
        composeRule.onNodeWithText("waits for the redirect", substring = true).performTouchInput { longClick() }
        capture("c-message-actions_${theme(dark)}")
    }

    @Test fun messageActionsDark() = messageActions(dark = true)

    @Test fun messageActionsLight() = messageActions(dark = false)

    @Test
    fun promptActionsDark() {
        screen(TranscriptFakes.LoginTestReply, dark = true, title = "Fix the flaky login test")
        composeRule.onNodeWithText("fails one run in five", substring = true).performTouchInput { longClick() }
        capture("c-message-actions_prompt_dark")
    }

    private fun send(name: String, state: ChatTranscriptUiState, dark: Boolean, composer: ComposerUiState = ComposerFakes.composerSending) {
        screen(state, dark, title = "Fix the flaky login test", composer = composer)
        capture("send_${name}_${theme(dark)}")
    }

    @Test fun sendPendingDark() = send("pending", TranscriptFakes.SendingTurn, dark = true, ComposerFakes.composerBusy)

    @Test fun sendPendingLight() = send("pending", TranscriptFakes.SendingTurn, dark = false, ComposerFakes.composerBusy)

    @Test fun sendStartingAgentDark() = send("starting_agent", TranscriptFakes.StartingAgentTurn, dark = true)

    @Test fun sendStartingAgentLight() = send("starting_agent", TranscriptFakes.StartingAgentTurn, dark = false)

    @Test fun sendWaitingForConnectionDark() = send("waiting_connection", TranscriptFakes.WaitingForConnectionTurn, dark = true)

    @Test fun sendFailedDark() = send("failed", TranscriptFakes.LoginTestReply, dark = true, ComposerFakes.composerSendFailed)

    @Test fun sendFailedLight() = send("failed", TranscriptFakes.LoginTestReply, dark = false, ComposerFakes.composerSendFailed)

    private fun failed(dark: Boolean) {
        screen(TranscriptFakes.RestoreFailed, dark, "Fix the flaky login test", status = "Couldn't open")
        capture("c-chat-error_failed_${theme(dark)}")
    }

    @Test fun failedDark() = failed(dark = true)

    @Test fun failedLight() = failed(dark = false)

    @Test
    fun failedDetailsDark() {
        screen(TranscriptFakes.RestoreFailed, dark = true, title = "Fix the flaky login test", status = "Couldn't open")
        composeRule.onNodeWithText("Show details").performClick()
        capture("c-chat-error_failed_details_dark")
    }

    private fun gone(dark: Boolean) {
        screen(TranscriptFakes.SessionGone, dark, "Fix the flaky login test", status = "Ended")
        capture("c-chat-error_gone_${theme(dark)}")
    }

    @Test fun goneDark() = gone(dark = true)

    @Test fun goneLight() = gone(dark = false)

    private fun notice(dark: Boolean, detailsOpen: Boolean) {
        val error = ComposerFakes.composerError.copy(
            notice = (ComposerFakes.composerError.notice as ComposerNotice.TurnError).copy(detailsOpen = detailsOpen),
        )
        screen(TranscriptFakes.LoginTestReply, dark, "Fix the flaky login test", composer = error)
        capture("c-chat-error_notice${if (detailsOpen) "_details" else ""}_${theme(dark)}")
    }

    @Test fun noticeDark() = notice(dark = true, detailsOpen = false)

    @Test fun noticeLight() = notice(dark = false, detailsOpen = false)

    @Test fun noticeDetailsDark() = notice(dark = true, detailsOpen = true)

    @Test fun noticeDetailsLight() = notice(dark = false, detailsOpen = true)

    private fun theme(dark: Boolean) = if (dark) "dark" else "light"
}

/**
 * Stand-in for the shell's chat header (mockup `.ab`): back, the title over "<agent> · <status>"
 * with the agent's logo, then More. The shell owns the real one.
 */
@Composable
internal fun StandInChatHeader(title: String, agent: TranscriptAgent?, status: String?, warning: Boolean = false) {
    val colors = TroupeTheme.colors
    val tone = if (warning) colors.warning else colors.destructive
    Row(
        Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        TroupeIconButton(TroupeIcons.ArrowLeft, "Back", onClick = {}, iconSize = 20.dp)
        Column(Modifier.weight(1f)) {
            Text(title, style = TroupeTheme.typography.sheetTitle, color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                agent?.let { AgentLogo(it.logo, size = 13.dp, placeholder = {}) }
                Text(agent?.name ?: "Agent", style = TroupeTheme.typography.caption, color = colors.mutedForeground)
                Text("·", style = TroupeTheme.typography.caption, color = colors.mutedForeground)
                if (status != null) {
                    Box(Modifier.size(6.dp).background(tone, TroupeRadii.Full))
                    Text(status, style = TroupeTheme.typography.caption, color = tone)
                } else {
                    Text("troupe-web", style = TroupeTheme.typography.caption, color = colors.mutedForeground)
                }
            }
        }
        TroupeIconButton(TroupeIcons.MoreHorizontal, "More", onClick = {}, iconSize = 20.dp)
    }
}
