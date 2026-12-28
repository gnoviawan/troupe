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
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dev.usetroupe.android.core.design.TroupeIconButton
import dev.usetroupe.android.core.design.TroupeIcons
import dev.usetroupe.android.core.design.TroupeTheme
import dev.usetroupe.android.core.design.sheet.SheetLayer
import dev.usetroupe.android.feature.chat.composer.ChatComposer
import dev.usetroupe.android.feature.chat.composer.ComposerDraft
import dev.usetroupe.android.feature.chat.composer.ComposerFakes
import dev.usetroupe.android.feature.chat.composer.ComposerUiState
import dev.usetroupe.android.feature.chat.transcript.markdown.LinkPreview
import dev.usetroupe.android.feature.chat.transcript.markdown.LinkPreviews
import dev.usetroupe.android.feature.chat.transcript.markdown.LocalLinkPreviews
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * v2 E1, E2 and G1-G3 (`mockup-chat-v2`, flows E and G) at the 412x915dp phone viewport, reduced
 * motion on so captures are still. The header is a stand-in for the shell's; the composer is the
 * real one. A fake link preview stands in for the host's `POST /link/preview`.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [34], qualifiers = "w412dp-h915dp-xxhdpi")
class ReadingScreenshotTest {
    @get:Rule
    val composeRule = createComposeRule()

    private object Worked : AgentWorkItem

    private object MdnPreview : LinkPreviews {
        private val preview = LinkPreview(MDN, title = "position - CSS | MDN", siteName = "developer.mozilla.org", icon = null)
        override fun peek(url: String): LinkPreview? = preview.takeIf { url == MDN }
        override suspend fun load(url: String): LinkPreview? = peek(url)
    }

    private fun screen(
        state: ChatTranscriptUiState,
        dark: Boolean = true,
        composer: ComposerUiState = ComposerFakes.composerEmpty,
        overlay: @Composable androidx.compose.foundation.layout.BoxScope.() -> Unit = {},
    ) {
        composeRule.setContent {
            TroupeTheme(dark = dark, reducedMotion = true) {
                CompositionLocalProvider(LocalLinkPreviews provides MdnPreview) {
                    SheetLayer(Modifier.background(TroupeTheme.colors.terminalBg)) {
                        Column(Modifier.fillMaxSize()) {
                            StandInHeader("Login footer on small phones")
                            Box(Modifier.weight(1f)) {
                                ChatTranscriptScreen(
                                    state = state,
                                    onEvent = {},
                                    agentWork = { WorkedLine(WorkedSummary("1m 12s", files = 2, added = 13, removed = 1), onToggle = {}) },
                                    composer = { ChatComposer(composer, onEvent = {}) },
                                )
                                overlay()
                            }
                        }
                    }
                }
            }
        }
    }

    private fun capture(name: String) {
        composeRule.waitForIdle()
        composeRule.onRoot().captureRoboImage("build/outputs/roborazzi/reading/$name.png")
    }

    private fun reply(dark: Boolean) {
        screen(E1, dark)
        composeRule.onNodeWithText("Worked 1m 12s", substring = true).assertIsDisplayed()
        capture("E1-reply_${theme(dark)}")
    }

    @Test fun e1ReplyDark() = reply(dark = true)

    @Test fun e1ReplyLight() = reply(dark = false)

    private fun markdown(dark: Boolean) {
        screen(E2, dark)
        capture("E2-markdown_${theme(dark)}")
    }

    @Test fun e2MarkdownDark() = markdown(dark = true)

    @Test fun e2MarkdownLight() = markdown(dark = false)

    @Test
    fun g1LongPressMenuDark() {
        screen(G1)
        composeRule.onNodeWithText("Also check the signup page", substring = true).performTouchInput { longClick() }
        composeRule.onNodeWithText("Edit and resend").assertIsDisplayed()
        capture("G1-menu_dark")
    }

    @Test
    fun g2EditAndResendDark() {
        screen(
            G2,
            composer = ComposerFakes.composerEmpty.copy(draft = ComposerDraft("Also check the signup page, same footer."), editing = true),
        )
        composeRule.onNodeWithText(EDITING_NOTICE).assertIsDisplayed()
        composeRule.onNodeWithText("Edit message").assertIsDisplayed()
        capture("G2-edit_dark")
    }

    @Test
    fun g3HistoryAndJumpDark() {
        screen(G3) {
            JumpToLatest(visible = true, unread = 3, onClick = {}, modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 16.dp + 108.dp))
        }
        composeRule.onNodeWithText("Load more", substring = true).assertIsDisplayed()
        composeRule.onNodeWithText("3 new messages").assertIsDisplayed()
        capture("G3-history_dark")
    }

    private fun theme(dark: Boolean) = if (dark) "dark" else "light"

    private companion object {
        const val MDN = "https://developer.mozilla.org/en-US/docs/Web/CSS/position"

        val E1 = ChatTranscriptUiState(
            rows = listOf(
                TranscriptRow.User(key = "u1", messageId = "u1", text = "The login button overlaps the footer on small phones."),
                TranscriptRow.AgentWork(key = "w1", work = Worked),
                TranscriptRow.Assistant(
                    key = "a1",
                    messageId = "a1",
                    markdown = """
                        The footer is `position: fixed`, so on a 640 px screen it covers the form. I moved it into the page flow in [src/styles/login.css](src/styles/login.css).

                        ```css login.css
                        .footer {
                          position: static;
                          margin-top: auto;
                        }
                        ```

                        Checked against:

                        $MDN
                    """.trimIndent(),
                    lastReply = true,
                    retryOffered = true,
                ),
            ),
        )

        val E2 = ChatTranscriptUiState(
            rows = listOf(
                TranscriptRow.Assistant(
                    key = "a1",
                    messageId = "a1",
                    markdown = """
                        ### Why it broke

                        1. The footer was **fixed** to the bottom.
                        2. Short screens have no room under the form.

                        > Only screens under 700 px tall were hit.

                        ### Test times

                        | Suite | Before | After |
                        |---|---|---|
                        | visual | 41.2 s | 38.9 s |
                        | login | 6.4 s | 6.1 s |

                        Uses `src/styles/login.css` and the `frontend-design` skill.
                    """.trimIndent(),
                    lastReply = true,
                ),
            ),
        )

        val G1 = ChatTranscriptUiState(
            rows = listOf(
                TranscriptRow.User(key = "u1", messageId = "u1", text = "Also check the signup page, same footer.", retryOffered = true),
                TranscriptRow.Assistant(key = "a1", messageId = "a1", markdown = "Signup uses the same layout, so the fix applies there too.", lastReply = true),
                TranscriptRow.AgentWork(key = "w1", work = Worked),
            ),
        )

        val G2 = ChatTranscriptUiState(
            rows = listOf(
                TranscriptRow.User(key = "u1", messageId = "u1", text = "The login button overlaps the footer on small phones."),
                TranscriptRow.Assistant(key = "a1", messageId = "a1", markdown = "Fixed it in `login.css`.", lastReply = true),
            ),
            editing = true,
        )

        val G3 = ChatTranscriptUiState(
            rows = listOf(
                TranscriptRow.User(key = "u1", messageId = "u1", text = "Can you split the audit up?"),
                TranscriptRow.Assistant(
                    key = "a1",
                    messageId = "a1",
                    markdown = "I can split this into three subagents, one per area: auth, settings and marketing. Each gets its own transcript.",
                    lastReply = true,
                ),
            ),
            olderHistory = OlderHistory(phase = OlderHistoryPhase.Idle, atHead = false),
        )
    }
}

/** Stand-in for the shell's chat header (the shell unit owns the real one). */
@Composable
private fun StandInHeader(title: String) {
    val colors = TroupeTheme.colors
    Row(
        Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        TroupeIconButton(TroupeIcons.Menu, "Menu", onClick = {}, iconSize = 20.dp)
        Column(Modifier.weight(1f)) {
            Text(title, style = TroupeTheme.typography.sheetTitle, color = colors.foreground, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("troupe-web · main", style = TroupeTheme.typography.caption, color = colors.mutedForeground)
        }
        TroupeIconButton(TroupeIcons.MoreHorizontal, "More", onClick = {}, iconSize = 20.dp)
    }
}
