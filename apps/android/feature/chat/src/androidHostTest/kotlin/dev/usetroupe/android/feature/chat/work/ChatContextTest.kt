package dev.usetroupe.android.feature.chat.work

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** What an agent reads of a chat that a message names, against the numbers and words of `buildConversationContext` (`handoff-summary.ts`). */
class ChatContextTest {
    private var seq = 0L

    private fun said(role: MessageRole, text: String) = HandoffMessage(role, listOf(MessageBlock.Text(text)), seq = ++seq)

    private fun context(vararg messages: HandoffMessage) = Handoff.chatContext("Fix the login", messages.toList(), emptyList(), "Claude Code")

    private val intro = "Transcript of the Troupe chat \"Fix the login\" with Claude Code, attached by the user as context.\n\n"

    @Test
    fun `the turns follow a line that says what they are`() {
        assertEquals(
            intro + "User: it logs me out\nAgent: The token expires.",
            context(said(MessageRole.User, "it logs\nme out"), said(MessageRole.Agent, "The token expires.")),
        )
    }

    @Test
    fun `a chat without messages and an unknown agent say so`() {
        assertEquals(
            "Transcript of the Troupe chat \"Fix the login\" with an agent, attached by the user as context.\n\n(This chat has no messages yet.)",
            Handoff.chatContext("Fix the\nlogin", emptyList(), emptyList(), null),
        )
    }

    @Test
    fun `only the last reply is whole`() {
        val text = context(said(MessageRole.User, "u"), said(MessageRole.Agent, "a".repeat(3_000)), said(MessageRole.User, "v"), said(MessageRole.Agent, "b".repeat(3_000)))
        assertEquals(intro + "User: u\nAgent: " + "a".repeat(1_500) + "…\n\nUser: v\nAgent: " + "b".repeat(3_000), text)
    }

    /** 12,000 for the transcript, less two cut user lines of 1,507 and 128 for the notes around them. */
    @Test
    fun `a last reply longer than its room is cut like the others`() {
        val room = 12_000 - 2 * 1_507 - 128 - "Agent: ".length
        assertTrue(context(said(MessageRole.Agent, "a".repeat(room))).endsWith("a".repeat(room)))
        assertEquals(intro + "Agent: " + "a".repeat(1_500) + "…", context(said(MessageRole.Agent, "a".repeat(room + 1))))
    }

    @Test
    fun `an old chat keeps its first question and its last twelve turns`() {
        val turns = (1..15).flatMap { listOf(said(MessageRole.User, "question $it"), said(MessageRole.Agent, "answer $it")) }
        val text = context(*turns.toTypedArray())
        assertTrue(text, text.startsWith(intro + "User: question 1\n\n[… 2 earlier turns omitted …]\n\nUser: question 4\nAgent: answer 4"))
        assertTrue(text, text.endsWith("User: question 15\nAgent: answer 15"))
    }
}
