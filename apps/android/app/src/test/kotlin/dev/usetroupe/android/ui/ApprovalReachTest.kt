package dev.usetroupe.android.ui

import dev.usetroupe.android.core.model.SubagentProfile
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The computer's own cases (`src-tauri/src/acp/approval_reach_tests.rs`). */
class ApprovalReachTest {
    private fun asksLess(agent: String, mode: String? = null, options: Map<String, String> = emptyMap()) =
        ApprovalReach.asksLess(SubagentProfile("kind", agent, mode = mode, configOptions = options))

    @Test
    fun aModeThatGoesFurtherThanTheAgentsOwnStartAsksLess() {
        val less = listOf(
            "codex-acp" to "agent-full-access",
            "acp-registry:codex-acp" to "agent-full-access",
            "devin" to "bypass",
            "claude-acp" to "auto",
            "claude-acp" to "acceptEdits",
            "claude-acp" to "bypassPermissions",
            "goose" to "smart_approve",
            "nca" to "ask",
            "somebody-else" to "yolo",
        )
        assertEquals(less, less.filter { (agent, mode) -> asksLess(agent, mode) })
    }

    @Test
    fun aModeTheAgentStartsInAnywayDoesNot() {
        val same = listOf(
            "codex-acp" to "agent",
            "cursor" to "agent",
            "devin" to "accept-edits",
            "opencode" to "build",
            "claude-acp" to "plan",
            "claude-acp" to "default",
            "somebody-else" to "careful",
            "claude-acp" to null,
        )
        assertEquals(emptyList<Any>(), same.filter { (agent, mode) -> asksLess(agent, mode) })
    }

    @Test
    fun aSavedOptionCountsToo() {
        assertTrue(asksLess("claude-acp", options = mapOf("mode" to "bypassPermissions")))
        assertTrue(asksLess("somebody-else", options = mapOf("skip-permissions" to "true")))
        assertTrue(asksLess("somebody-else", options = mapOf("approvals" to "off")))
        assertFalse(asksLess("somebody-else", options = mapOf("approvals" to "on")))
        assertFalse(asksLess("somebody-else", options = mapOf("colour" to "yolo")))
    }

    @Test
    fun aKindThatIsOffStartsNothing() {
        assertFalse(ApprovalReach.asksLess(SubagentProfile("kind", "claude-acp", enabled = false, mode = "bypassPermissions")))
    }
}
