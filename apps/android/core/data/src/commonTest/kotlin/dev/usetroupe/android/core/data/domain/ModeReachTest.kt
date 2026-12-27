package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.SessionMode
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

/** The table of `docs/api-contracts.md`, "Devices that may not approve". */
class ModeReachTest {
    private fun of(agent: String?, vararg modes: String) = modes.map { modeReach(agent?.let { "acp-registry:$it" }, it) }.distinct()

    @Test
    fun `a mode that never asks is known in every agent`() {
        val never = listOf(ModeReach.NeverAsks)
        assertEquals(never, of("claude-acp", "bypassPermissions"))
        assertEquals(never, of("codex-acp", "agent-full-access"))
        assertEquals(never, of("devin", "bypass"))
        assertEquals(never, of("nca", "bypass"))
        assertEquals(never, of("goose", "auto"))
        assertEquals(never, of("github-copilot-cli", "autopilot"))
        assertEquals(never, of("opencode", "build", "plan", "one-the-user-made"))
        assertEquals(never, of("opencode-v2", "build"))
        assertEquals(never, of("somebody", "yolo", "danger-full-access", "auto_approve", "dangerously-skip-permissions", "Bypass"))
        assertEquals(never, of("github-copilot-cli", "https://agentclientprotocol.com/protocol/session-modes#autopilot"))
        assertEquals(never, of(null, "bypassPermissions"))
    }

    @Test
    fun `the agent's own list comes before the name`() {
        assertEquals(listOf(ModeReach.SelfReview), of("claude-acp", "auto"))
        assertEquals(listOf(ModeReach.SelfReview), of("codex-acp", "agent"))
        assertEquals(listOf(ModeReach.Partly), of("nca", "ask"))
        assertEquals(listOf(ModeReach.Asks), of("goose", "approve", "chat"))
        assertEquals(listOf(ModeReach.Asks), of("claude-acp", "default", "plan"))
        assertEquals(listOf(ModeReach.Partly), of("devin", "accept-edits"))
    }

    @Test
    fun `a name that says nothing is not taken for one that asks`() {
        assertEquals(listOf(ModeReach.Unknown), of("somebody", "auto", "agent", "smart", "turbo", "code"))
        assertEquals(listOf(ModeReach.Unknown), of("goose", "turbo"))
    }

    @Test
    fun `only a mode that asks and still works is guessed`() {
        fun guess(agent: String, vararg modes: String) = askingMode("acp-registry:$agent", modes.map { SessionMode(it, it) })?.id
        assertEquals("approve", guess("goose", "auto", "approve", "smart_approve", "chat"))
        assertEquals("default", guess("claude-acp", "auto", "default", "plan"))
        assertNull(guess("codex-acp", "read-only", "agent", "agent-full-access"))
        assertNull(guess("devin", "accept-edits", "smart", "ask", "plan", "bypass"))
        assertNull(guess("opencode", "build", "plan"))
        assertNull(guess("somebody", "turbo", "auto"))
    }
}
