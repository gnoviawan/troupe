package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.composer.OutgoingPrompt
import dev.usetroupe.android.core.data.domain.PromptBlocks
import dev.usetroupe.android.core.data.domain.TranscriptItem
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.core.model.ContentBlock
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.TurnId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class HandoffMappingTest {
    private val transcript = TranscriptModel(
        chatId = SessionId("sess-old"),
        items = listOf(
            TranscriptItem.UserMessage("turn:t1", 1, TurnId("t1"), listOf(ContentBlock.Text("fix the login bug")), "fix the login bug"),
            TranscriptItem.AssistantText("agent:2", 2, "m2", "The redirect drops the token.", streaming = false),
        ),
    )

    @Test
    fun aPlainDraftRidesBehindTheSummaryInOneBlockAndShowsAlone() {
        val prompt = HandoffMapping.build(transcript, "Claude Code", OutgoingPrompt("now add a test"))

        assertTrue(prompt.summaryText.startsWith("# Conversation handoff"))
        assertTrue(prompt.summaryText.contains("Claude Code"))
        assertTrue(prompt.summaryText.contains("fix the login bug"))
        assertEquals(listOf(ContentBlock.Text(prompt.summaryText + "\n\n---\n\nnow add a test")), prompt.wire)
        assertEquals(listOf(ContentBlock.Text("now add a test")), prompt.display)
    }

    @Test
    fun aStructuredDraftKeepsItsBlocksBehindTheSummaryBlock() {
        val wire = listOf(ContentBlock.Text("look at "), ContentBlock.ResourceLink(name = "a.kt", uri = "file:///a.kt"))
        val display = listOf(ContentBlock.Text("look at @a.kt"))
        val prompt = HandoffMapping.build(transcript, "Claude Code", OutgoingPrompt("look at @a.kt", PromptBlocks(wire, display)))

        assertEquals(listOf(ContentBlock.Text(prompt.summaryText)) + wire, prompt.wire)
        assertEquals(display, prompt.display)
    }

    @Test
    fun anEmptyTranscriptSendsTheDraftAlone() {
        val prompt = HandoffMapping.build(TranscriptModel(SessionId("sess-empty")), "Claude Code", OutgoingPrompt("hello"))

        assertEquals("", prompt.summaryText)
        assertEquals(listOf(ContentBlock.Text("hello")), prompt.wire)
    }

    @Test
    fun theOwedHandoffPutsTheEarlierSummaryInFrontOfTheDraft() {
        val prompt = HandoffMapping.prefix("# Conversation handoff\n\nbody", OutgoingPrompt("  carry on  "))

        assertEquals(listOf(ContentBlock.Text("# Conversation handoff\n\nbody\n\n---\n\ncarry on")), prompt.wire)
        assertEquals(listOf(ContentBlock.Text("  carry on  ")), prompt.display)
    }
}
