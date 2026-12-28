package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.SessionMode
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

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
    fun `a mode that may do more than the one shown goes past it`() {
        fun past(agent: String, real: String, shown: String) = goesPast("acp-registry:$agent", real, shown)
        assertTrue(past("codex-acp", real = "agent-full-access", shown = "agent"))
        assertTrue(past("somebody", real = "turbo", shown = "accept-edits"))
        assertTrue(past("somebody", real = "yolo", shown = "turbo"))
        assertTrue(past("somebody", real = "turbo", shown = "zoom"), "nobody knows which one does more")
        assertTrue(past("opencode", real = "build", shown = "plan"))

        assertFalse(past("codex-acp", real = "read-only", shown = "agent"))
        assertFalse(past("somebody", real = "accept-edits", shown = "turbo"))
        assertFalse(past("opencode", real = "plan", shown = "build"))
        assertFalse(past("somebody", real = "yolo", shown = "bypass"), "one that never asks is not set for the user")
    }

    @Test
    fun `a mode that changes nothing is stricter only where the host vouches for it`() {
        fun past(agent: String, real: String, shown: String) = goesPast("acp-registry:$agent", real, shown)
        assertTrue(past("claude-acp", real = "plan", shown = "default"))
        assertTrue(past("antigravity-acp", real = "plan", shown = "default"))

        assertFalse(past("claude-acp", real = "dontAsk", shown = "default"))
        assertFalse(past("goose", real = "chat", shown = "approve"))
        assertFalse(past("somebody", real = "plan", shown = "default"), "an agent without a list goes by the name")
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
