package dev.usetroupe.android.feature.chat.transcript

import dev.usetroupe.android.feature.chat.transcript.markdown.markdownPlainText
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

/** Which actions the long-press sheet offers, and what Copy, Copy as Markdown and Share hand over. */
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
    fun aReplyOffersTheSafeActionsThenRetryUnderTheDivider() {
        val actions = sheetActions(reply, notesEnabled = false)
        assertEquals(
            listOf(SheetAction.Copy, SheetAction.SelectText, SheetAction.CopyMarkdown, SheetAction.Share, SheetAction.Retry),
            actions,
        )
        assertEquals(listOf(SheetAction.Retry), actions.filter { it.changesChat })
    }

    @Test
    fun aPromptOffersEditInsteadOfRetryAndNoMarkdownCopy() {
        assertEquals(
            listOf(SheetAction.Copy, SheetAction.SelectText, SheetAction.Share, SheetAction.Edit),
            sheetActions(prompt, notesEnabled = false, editEnabled = true),
        )
    }

    @Test
    fun aViewOnlyOrRunningChatHidesRetryAndEdit() {
        // The mapping turns both off on a view-only link and while a turn runs.
        val replyActions = sheetActions(reply.copy(retryOffered = false), notesEnabled = false)
        val promptActions = sheetActions(prompt, notesEnabled = false, editEnabled = false)
        assertFalse(SheetAction.Retry in replyActions)
        assertFalse(SheetAction.Edit in promptActions)
        assertEquals(listOf(SheetAction.Copy, SheetAction.SelectText, SheetAction.Share), promptActions)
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
        assertEquals("3s", thinkingElapsed(thinking, nowMs = 13_000))
        assertEquals("1m 12s", thinkingElapsed(thinking, nowMs = 82_000))
        assertNull("no clock yet", thinkingElapsed(thinking, nowMs = 0))
        assertNull("unknown start", thinkingElapsed(Thinking(startedAtMs = null), nowMs = 13_000))
    }
}
