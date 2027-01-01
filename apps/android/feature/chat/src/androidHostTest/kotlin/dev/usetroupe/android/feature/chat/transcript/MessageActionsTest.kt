package dev.usetroupe.android.feature.chat.transcript

import dev.usetroupe.android.core.data.composer.SentAttachment
import dev.usetroupe.android.core.data.composer.SentMedia
import dev.usetroupe.android.feature.chat.transcript.markdown.markdownPlainText
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

/** Which actions the long-press menu offers, where it opens, and what Copy, Copy as Markdown and Share hand over. */
class MessageActionsTest {
    private val reply = TranscriptRow.Assistant(
        key = "a1",
        messageId = "a1",
        markdown = "I replaced the sleep with `waitForSession()`.\n\n- passes **ten** runs",
        lastReply = true,
        retryOffered = true,
    )
    private val prompt = TranscriptRow.User(key = "u1", messageId = "t1", text = "Why does the login test fail?")

    @Test
    fun aReplyOffersCopyAndRetryAboveTheDividerAndSelectTextBelow() {
        val actions = sheetActions(reply, notesEnabled = false)
        assertEquals(
            listOf(SheetAction.Copy, SheetAction.CopyMarkdown, SheetAction.Retry, SheetAction.SelectText, SheetAction.Share),
            actions,
        )
        assertEquals(listOf(SheetAction.SelectText, SheetAction.Share), actions.filter { it.belowDivider })
        assertEquals(listOf("Copy", "Copy as Markdown", "Retry from here", "Select text", "Share"), actions.map { it.label })
    }

    @Test
    fun wordsAmongTheStepsOfATurnCannotBeSelected() {
        assertEquals(
            listOf(SheetAction.Copy, SheetAction.CopyMarkdown, SheetAction.Retry, SheetAction.Share),
            sheetActions(reply.copy(amongSteps = true), notesEnabled = false),
        )
    }

    @Test
    fun aPromptOffersEditAndResendAndNoMarkdownCopy() {
        assertEquals(
            listOf(SheetAction.Copy, SheetAction.Edit, SheetAction.SelectText, SheetAction.Share),
            sheetActions(prompt, notesEnabled = false, editEnabled = true),
        )
        assertEquals("Edit and resend", SheetAction.Edit.label)
    }

    @Test
    fun aPhotoWithNoWordsOffersOnlyWhatWorksWithoutThem() {
        val photo = prompt.copy(text = "", attachments = listOf(SentAttachment.Image("Image", SentMedia.bytes("image/png", "AAAA"))))
        assertEquals(listOf(SheetAction.Edit), sheetActions(photo, notesEnabled = true, editEnabled = true))
        assertEquals(listOf(SheetAction.Edit, SheetAction.Retry), sheetActions(photo.copy(retryOffered = true), notesEnabled = true, editEnabled = true))
    }

    @Test
    fun theMenuOpensAboveTheMessageOnItsSideElseBelow() {
        val message = androidx.compose.ui.geometry.Rect(0f, 1200f, 1000f, 1400f)
        assertEquals(MenuPosition(x = 1080 - 48 - 720, y = 1200 - 24 - 600), menuPosition(1080, 2400, 720, 600, message, alignEnd = true, gap = 24, margin = 48))
        assertEquals(MenuPosition(x = 48, y = 1200 - 24 - 600), menuPosition(1080, 2400, 720, 600, message, alignEnd = false, gap = 24, margin = 48))
        val nearTop = androidx.compose.ui.geometry.Rect(0f, 100f, 1000f, 300f)
        assertEquals(MenuPosition(x = 48, y = 300 + 24), menuPosition(1080, 2400, 720, 600, nearTop, alignEnd = false, gap = 24, margin = 48))
    }

    @Test
    fun theMenuKeepsOutOfTheBarsAndStaysWhereItFits() {
        fun y(top: Float, bottom: Float, topBar: Int, bottomBar: Int = 0) =
            menuPosition(1080, 2400, 720, 600, androidx.compose.ui.geometry.Rect(0f, top, 1000f, bottom), alignEnd = false, gap = 24, margin = 48, topBar, bottomBar).y
        assertEquals("above, right under the bar", 180, y(804f, 1000f, topBar = 180))
        assertEquals("a pixel of it would be behind the bar", 1000 + 24, y(803f, 1000f, topBar = 180))
        assertEquals("below, right over the bar", 1700, y(300f, 1676f, topBar = 180, bottomBar = 100))
        assertEquals("below, a pixel of it behind the buttons", 1700, y(300f, 1677f, topBar = 180, bottomBar = 100))
        assertEquals("below, as deep behind the buttons as it ever was", 1700, y(300f, 1728f, topBar = 180, bottomBar = 100))
        assertEquals("no room on either side", 180, y(300f, 1729f, topBar = 180, bottomBar = 100))
        assertEquals("above, behind the clock, and no room below", 180, y(700f, 1729f, topBar = 180, bottomBar = 100))
        listOf(672f to 800f, 1200f to 1400f, 100f to 300f).forEach { (top, bottom) ->
            assertEquals("bars smaller than the margin move nothing", y(top, bottom, topBar = 0), y(top, bottom, topBar = 48, bottomBar = 48))
        }
    }

    @Test
    fun aViewOnlyOrRunningChatHidesRetryAndEdit() {
        // The mapping turns both off on a view-only link and while a turn runs.
        val replyActions = sheetActions(reply.copy(retryOffered = false), notesEnabled = false)
        val promptActions = sheetActions(prompt, notesEnabled = false, editEnabled = false)
        assertFalse(SheetAction.Retry in replyActions)
        assertFalse(SheetAction.Edit in promptActions)
        assertEquals(listOf(SheetAction.Copy, SheetAction.SelectText, SheetAction.Share), promptActions)
        assertFalse(SheetAction.Retry in sheetActions(prompt.copy(retryOffered = false), notesEnabled = false))
    }

    @Test
    fun aPlainReplyHasNoSeparateMarkdownCopy() {
        val plain = reply.copy(markdown = "The test passed ten runs in a row.", turnText = "The test passed ten runs in a row.")
        assertFalse(SheetAction.CopyMarkdown in sheetActions(plain, notesEnabled = false))
    }

    @Test
    fun copyHandsOverPlainTextAndCopyAsMarkdownTheSource() {
        assertEquals("I replaced the sleep with waitForSession().\n\n• passes ten runs", plainTextOf(reply))
        assertEquals(reply.markdown, copyTextOf(reply))
        assertEquals(prompt.text, plainTextOf(prompt))
    }

    @Test
    fun theQuoteIsThePlainTextOnOneLine() {
        assertEquals("I replaced the sleep with waitForSession(). • passes ten runs", quoteTextOf(reply))
    }

    @Test
    fun plainTextKeepsCodeTablesAndListsReadable() {
        val source = "## Steps\n\n1. Run `bun test`\n2. Read the **log**\n\n```sh\nbun test login\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n---\n\n> Done."
        assertEquals("Steps\n\n1. Run bun test\n2. Read the log\n\nbun test login\n\na\tb\n1\t2\n\nDone.", markdownPlainText(source))
    }

    @Test
    fun theErrorScreenSaysWhatHappenedAndOffersTheWayForward() {
        val failed = chatErrorCopy(ChatPhase.RestoreFailed("connection closed"), hostName = "Studio", hasDraft = true)!!
        assertEquals("This chat couldn't be opened", failed.title)
        assertEquals("Try again", failed.primary)
        assertEquals("Start a new chat with this context", failed.secondary)
        assertEquals("connection closed", failed.details)

        val gone = chatErrorCopy(ChatPhase.SessionGone, hostName = null, hasDraft = false)!!
        assertEquals("This chat ended on your computer", gone.title)
        assertEquals("Back to chats", gone.primary)
        assertEquals("Start a new chat", gone.secondary)
        assertNull(gone.details)
        assertNull(chatErrorCopy(ChatPhase.Restoring, hostName = null, hasDraft = false))
    }

    @Test
    fun theThinkingLineNamesTheAgentAndCountsFromThePrompt() {
        val thinking = Thinking(startedAtMs = 10_000)
        assertEquals("Claude Code is thinking", thinkingLabel(TranscriptFakes.ClaudeCode))
        assertEquals("The agent is thinking", thinkingLabel(null))
        assertEquals("Waiting for the list of connectors…", thinkingLabel(null, ThinkingStep.ReadingConnectors))
        assertEquals("3s", thinkingElapsed(thinking, nowMs = 13_000))
        assertEquals("1m 12s", thinkingElapsed(thinking, nowMs = 82_000))
        assertNull("no clock yet", thinkingElapsed(thinking, nowMs = 0))
        assertNull("unknown start", thinkingElapsed(Thinking(startedAtMs = null), nowMs = 13_000))
    }
}
