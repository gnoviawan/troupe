package dev.usetroupe.android.ui

import dev.usetroupe.android.core.model.SubagentProfile

/**
 * Whether a kind of subagent asks less than its agent does by itself. The computer refuses to turn such a kind on
 * for a phone that may not approve. This is its rule (`src-tauri/src/acp/approval_reach.rs` `setup_asks_less`)
 * for a kind that starts, so the page can say it before the tap. The computer still has the last word.
 */
internal object ApprovalReach {
    private const val ASKS = 0
    private const val PARTLY = 1
    private const val REVIEWS_ITSELF = 2
    private const val NEVER_ASKS = 3

    fun asksLess(profile: SubagentProfile): Boolean =
        profile.enabled && (!profile.asksFirst || reach(profile) > start(agent(profile)))

    private fun agent(profile: SubagentProfile) = profile.agentId.removePrefix("acp-registry:")

    /** How far an agent goes on its own when nobody sets a mode. */
    private fun start(agent: String): Int = when (agent) {
        "codex-acp", "cursor" -> REVIEWS_ITSELF
        "devin" -> PARTLY
        "opencode", "opencode-v2" -> NEVER_ASKS
        else -> ASKS
    }

    private fun reach(profile: SubagentProfile): Int {
        val (modes, others) = profile.configOptions.entries.partition { plain(it.key) == "mode" }
        val byMode = (modes.map { it.value } + listOfNotNull(profile.mode)).map { modeOn(agent(profile), it) }
        val byOption = others.filter { (id, _) -> APPROVAL.any { it in plain(id) } }.map { (id, value) -> option(id, value) }
        return (byMode + byOption).maxOrNull() ?: ASKS
    }

    /** The two agents where a mode's name says less than it does. */
    private fun modeOn(agent: String, mode: String): Int = when (agent to plain(mode)) {
        "goose" to "smartapprove" -> REVIEWS_ITSELF
        "nca" to "ask" -> PARTLY
        else -> named(mode)
    }

    private fun named(name: String): Int {
        val mode = plain(name)
        return when {
            mode in listOf("acceptedits", "autoedit", "workspacewrite", "onfailure") -> PARTLY
            mode in listOf("auto", "agent", "smart") -> REVIEWS_ITSELF
            mode in listOf("autopilot", "autonomous", "never") -> NEVER_ASKS
            listOf("bypass", "yolo", "fullaccess", "autoapprove", "dangerous").any { it in mode } -> NEVER_ASKS
            else -> ASKS
        }
    }

    /** A switch like `skip-permissions` asks less when it is on, one like `approvals` when it is off. */
    private fun option(id: String, value: String): Int {
        val on = when (plain(value)) {
            "true", "on", "enabled" -> true
            "false", "off", "disabled", "none" -> false
            else -> return named(value)
        }
        val shortcut = listOf("auto", "skip", "bypass", "allow", "disable").any { it in plain(id) }
        return if (on == shortcut) NEVER_ASKS else ASKS
    }

    private fun plain(id: String): String = id.substringAfterLast('#').filterNot { it in "-_ " }.lowercase()

    private val APPROVAL = listOf("permission", "approv", "sandbox")
}
