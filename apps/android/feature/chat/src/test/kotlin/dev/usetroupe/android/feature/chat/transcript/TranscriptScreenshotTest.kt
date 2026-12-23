package dev.usetroupe.android.feature.chat.transcript

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.hairlineBottom
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The transcript at the PWA's 412x915dp phone viewport (xxhdpi: 1236x2745 images), reduced motion
 * on so captures are still. Names match the PWA screenshot they mirror when there is one.
 *
 * The header and composer here are stand-ins drawn by this test so a capture lines up with the
 * PWA screenshot; the shell and composer units own the real ones.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class TranscriptScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private fun setScreen(dark: Boolean = true, title: String = "Why does token refresh fail after a reconnect?", content: @Composable () -> Unit) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                Column(Modifier.fillMaxSize().background(TroupeTheme.colors.terminalBg)) {
                    StandInHeader(title)
                    Box(Modifier.weight(1f)) { content() }
                }
            }
        }
    }

    private fun capture(name: String) {
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/$name.png")
    }

    private fun screen(state: ChatTranscriptUiState, dark: Boolean = true, title: String = "Why does token refresh fail after a reconnect?") =
        setScreen(dark, title) {
            ChatTranscriptScreen(state = state, onEvent = {}, composer = { StandInComposer() })
        }

    @Test
    fun markdownCodeDark() {
        screen(TranscriptFakes.MarkdownCode)
        capture("06_transcript_markdown_code_dark")
    }

    @Test
    fun markdownCodeLight() {
        screen(TranscriptFakes.MarkdownCode, dark = false)
        capture("06_transcript_markdown_code_light")
    }

    @Test
    fun markdownKitchenSinkDark() {
        screen(TranscriptFakes.KitchenSink, title = "Session refresh")
        capture("transcript_markdown_kitchen_sink_dark")
    }

    @Test
    fun streamingDark() {
        screen(TranscriptFakes.Streaming, title = "Fix the flaky reconnect test")
        capture("transcript_streaming_handoff_dark")
    }

    @Test
    fun firstTokenCaretDark() {
        screen(TranscriptFakes.WaitingFirstToken, title = "Summarise the open PRs")
        capture("transcript_first_token_caret_dark")
    }

    @Test
    fun emptyHeroDark() {
        screen(TranscriptFakes.Empty, title = "New chat")
        capture("chat_empty_hero_dark")
    }

    @Test
    fun emptyHeroQuickLight() {
        screen(TranscriptFakes.EmptyQuick, dark = false, title = "Quick chat")
        capture("chat_empty_hero_quick_light")
    }

    @Test
    fun actionsSheetDark() {
        screen(TranscriptFakes.MarkdownCode.copy(notesEnabled = true))
        composeRule.onNodeWithText("persist token", substring = true).performTouchInput { longClick() }
        capture("transcript_reply_actions_sheet_dark")
    }

    @Test
    fun selectTextDark() {
        screen(TranscriptFakes.MarkdownCode.copy(notesEnabled = true))
        composeRule.onNodeWithText("persist token", substring = true).performTouchInput { longClick() }
        composeRule.onNodeWithText("Select text").performClick()
        capture("transcript_select_text_dark")
    }

    @Test
    fun fullscreenTableDark() {
        val wide = TranscriptFakes.KitchenSink.copy(
            rows = listOf(TranscriptRow.Assistant(key = "a1", messageId = "a1", markdown = WIDE_TABLE, lastReply = true)),
        )
        screen(wide)
        composeRule.onNodeWithContentDescription("Markdown table").performClick()
        capture("transcript_table_fullscreen_dark")
    }

    @Test
    fun olderLoadingDark() {
        screen(TranscriptFakes.longHistory(OlderHistoryPhase.Loading, atHead = false), title = "Schema migration")
        capture("transcript_older_loading_dark")
    }

    @Test
    fun olderErrorDark() {
        screen(TranscriptFakes.longHistory(OlderHistoryPhase.Error, atHead = false), title = "Schema migration")
        capture("transcript_older_error_dark")
    }

    /** The reader scrolled up: "Start of this chat" and the jump button with 3 unread rows. */
    @Test
    fun scrolledUpJumpDark() {
        setScreen(title = "Schema migration") {
            Box(Modifier.fillMaxSize()) {
                ChatTranscriptScreen(
                    state = TranscriptFakes.longHistory(OlderHistoryPhase.Idle, atHead = true),
                    onEvent = {},
                    composer = { StandInComposer() },
                )
                OlderHistoryBanner(OlderBanner.StartOfChat, onRetry = {}, modifier = Modifier.align(Alignment.TopCenter))
                JumpToLatest(
                    visible = true,
                    unread = 3,
                    onClick = {},
                    modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 16.dp + 108.dp),
                )
            }
        }
        capture("transcript_scrolled_up_jump_dark")
    }

    @Test
    fun longLinkDark() {
        val reply = "Release link: https://github.com/gnoviawan/troupe/releases/tag/v0.7.0-nightly-build-315\n\n" +
            "Docs: https://github.com/troupe-e2e/alpha-app/blob/main/docs/a-very-long-path/that-keeps-going/session-refresh-retry-behaviour.md#retry-once"
        screen(
            TranscriptFakes.MarkdownCode.copy(
                rows = listOf(
                    TranscriptRow.User(key = "u1", messageId = "u1", text = "Where is the release?"),
                    TranscriptRow.Assistant(key = "a1", messageId = "a1", markdown = reply, lastReply = true, retryOffered = true),
                ),
            ),
            title = "Where is the release?",
        )
        capture("transcript_long_link_dark")
    }

    @Test
    fun restoringDark() {
        screen(ChatTranscriptUiState(phase = ChatPhase.Restoring), title = "Restoring")
        capture("chat_restoring_dark")
    }

    @Test
    fun restoreFailedDark() {
        screen(ChatTranscriptUiState(phase = ChatPhase.RestoreFailed("The host closed the connection.")), title = "Restore failed")
        capture("chat_restore_failed_dark")
    }

    @Test
    fun sessionGoneDark() {
        screen(ChatTranscriptUiState(phase = ChatPhase.SessionGone), title = "Unavailable")
        capture("chat_session_gone_dark")
    }
}

/** Stand-in for the shell's chat header in screenshot 06. */
@Composable
private fun StandInHeader(title: String) {
    val colors = TroupeTheme.colors
    Row(
        Modifier
            .fillMaxWidth()
            .height(56.dp)
            .hairlineBottom(colors.border, width = 1.dp)
            .padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        TroupeIconButton(TroupeIcons.Menu, "Menu", onClick = {}, iconSize = 20.dp)
        Column(Modifier.weight(1f)) {
            Text(title, style = TroupeTheme.typography.sheetTitle, color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("webapp-16bf · main", style = TroupeTheme.typography.caption, color = colors.mutedForeground)
        }
        TroupeIconButton(TroupeIcons.ChatEdit, "New chat", onClick = {}, iconSize = 20.dp)
        TroupeIconButton(TroupeIcons.MoreHorizontal, "More", onClick = {}, iconSize = 20.dp)
    }
}

/** Stand-in for the composer card at rest in screenshot 06 (16dp gutter, radius 20). */
@Composable
private fun StandInComposer() {
    val colors = TroupeTheme.colors
    val shape = RoundedCornerShape(20.dp)
    Column(
        Modifier
            .fillMaxWidth()
            .padding(start = 16.dp, end = 16.dp, bottom = 16.dp)
            .background(colors.card, shape)
            .border(1.dp, colors.border, shape)
            .padding(horizontal = 16.dp, vertical = 12.dp),
    ) {
        Text("Ask anything...", style = TroupeTheme.typography.field, color = colors.mutedForeground)
        Spacer(Modifier.height(8.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(TroupeIcons.Plus, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(20.dp))
            Spacer(Modifier.width(20.dp))
            Icon(TroupeIcons.Bot, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
            Spacer(Modifier.width(8.dp))
            Text("Fake Longrun", style = TroupeTheme.typography.row, color = colors.mutedForeground, modifier = Modifier.weight(1f))
            Box(Modifier.size(36.dp).background(colors.muted, RoundedCornerShape(12.dp)), contentAlignment = Alignment.Center) {
                Icon(TroupeIcons.ArrowUp, contentDescription = null, tint = colors.mutedForeground, modifier = Modifier.size(16.dp))
            }
        }
    }
}

/** Wider than the phone: the inline table scrolls and a tap opens it fullscreen. */
private val WIDE_TABLE = """
| Endpoint | Region | p50 latency | p95 latency | Error rate | Requests per minute |
|---|---|---|---|---|---|
| /session/refresh | eu-west-1 | 41 ms | 212 ms | 0.4% | 12,400 |
| /session/create | us-east-1 | 58 ms | 340 ms | 1.2% | 3,100 |
| /token/rotate | ap-south-1 | 77 ms | 510 ms | 2.9% | 860 |
""".trimIndent()
