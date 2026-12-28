package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.data.domain.ModeReach.Asks
import dev.usetroupe.android.core.data.domain.ModeReach.NeverAsks
import dev.usetroupe.android.core.data.domain.ModeReach.Partly
import dev.usetroupe.android.core.data.domain.ModeReach.SelfReview
import dev.usetroupe.android.core.data.domain.ModeReach.Unknown
import dev.usetroupe.android.core.model.SessionMode

/** How far a session mode lets an agent act without asking the user, the strictest first. */
enum class ModeReach {
    Asks,

    /** A fixed kind of action, such as edits in the project, runs without asking. */
    Partly,

    /** The agent judges its own requests and asks about some of them. */
    SelfReview,

    /** Neither the agent's list nor the name says. */
    Unknown,
    NeverAsks,
}

/**
 * The host's own list (`src-tauri/src/acp/approval_reach.rs` `AGENT_MODES`), by registry id. One
 * name can mean different things: `auto` never asks in Goose and reviews itself in Claude.
 */
private val AGENT_MODES: Map<String, Map<String, ModeReach>> = mapOf(
    "antigravity-acp" to mapOf("default" to Asks, "accept-edits" to Partly),
    "claude-acp" to mapOf("default" to Asks, "acceptEdits" to Partly, "auto" to SelfReview, "bypassPermissions" to NeverAsks, "dontAsk" to Asks),
    "cline" to mapOf("act" to Asks, "plan" to Asks),
    "codex-acp" to mapOf("read-only" to Asks, "workspace-write" to Partly, "agent" to SelfReview, "agent-full-access" to NeverAsks),
    "cursor" to mapOf("agent" to SelfReview, "ask" to Asks),
    "devin" to mapOf("accept-edits" to Partly, "smart" to SelfReview, "ask" to Asks, "plan" to Asks, "bypass" to NeverAsks),
    "github-copilot-cli" to mapOf("autopilot" to NeverAsks),
    "goose" to mapOf("approve" to Asks, "smart_approve" to SelfReview, "auto" to NeverAsks, "chat" to Asks),
    "kilo" to mapOf("ask" to Asks, "plan" to Asks),
    "nca" to mapOf("plan" to Asks, "ask" to Partly, "dont-ask" to Asks, "accept-edits" to Partly, "bypass" to NeverAsks),
    // It runs commands unasked in every mode, also in one the user made.
    OPENCODE to mapOf("build" to NeverAsks, "plan" to NeverAsks),
).mapValues { (_, modes) -> modes.mapKeys { normalized(it.key) } }

private const val OPENCODE = "opencode"

private val ASKING = setOf("default", "manual", "normal", "onrequest", "untrusted", "readonly", "ask", "plan", "dontask")
private val ACTING = setOf("acceptedits", "autoedit", "workspacewrite", "onfailure")
private val REVIEWING = setOf("auto", "agent", "smart")
private val NEVER_ASKING = setOf("autopilot", "autonomous", "never")
private val NEVER_ASKING_PARTS = listOf("bypass", "yolo", "fullaccess", "autoapprove", "dangerous")

/** Modes that ask because they only answer, plan or read. */
private val CHANGES_NOTHING = setOf("readonly", "ask", "plan", "dontask", "chat")

/**
 * Whether [mode] is known to do less than others of the same reach. Where the agent has a list, the
 * name alone is not enough: `plan` of Claude is missing there, as Claude may judge commands itself in it.
 */
private fun changesNothing(agent: String?, mode: String): Boolean {
    val listed = AGENT_MODES[registryId(agent)]
    val name = normalized(mode)
    return name in CHANGES_NOTHING && (listed == null || name in listed)
}

/** How far [mode] of the agent with the config id [agent] goes: by the agent's own list, else by its name. */
fun modeReach(agent: String?, mode: String): ModeReach {
    val id = registryId(agent)
    val listed = AGENT_MODES[id]
    val name = normalized(mode)
    return when {
        id == OPENCODE -> NeverAsks
        listed != null && name in listed -> listed.getValue(name)
        name in ASKING -> Asks
        name in ACTING -> Partly
        // In an agent nobody listed these words say nothing.
        name in REVIEWING -> if (listed != null) SelfReview else Unknown
        name in NEVER_ASKING || NEVER_ASKING_PARTS.any { it in name } -> NeverAsks
        else -> Unknown
    }
}

/**
 * The mode of [offered] to put a chat in when nobody knows what the agent starts in: one that asks
 * and can still do the work. Null when none is known to.
 */
fun askingMode(agent: String?, offered: List<SessionMode>): SessionMode? =
    offered.filter { modeReach(agent, it.id) == Asks && normalized(it.id) !in CHANGES_NOTHING }.let { asking ->
        asking.firstOrNull { it.id == "default" } ?: asking.firstOrNull()
    }

/**
 * Whether a chat of [agent] that runs in [real] could do more than [shown] tells the user, so that
 * it has to be put on [shown] first. No chat is put on a mode that goes further than its own.
 */
fun goesPast(agent: String?, real: String, shown: String): Boolean {
    if (real == shown) return false
    val order = compareBy<String>({ modeReach(agent, it) }, { !changesNothing(agent, it) }).compare(real, shown)
    // Two modes with one reach can still differ, so the chat gets the one the user saw.
    return if (order == 0) modeReach(agent, shown) != NeverAsks else order > 0
}

/** The registry id in a config id; `opencode-v2` is an older name (`src/shared/acp-agent-aliases.json`). */
private fun registryId(agent: String?): String? = agent?.removePrefix("acp-registry:")?.let { if (it == "opencode-v2") OPENCODE else it }

/** Lowercase, without a URL-style prefix, `-`, `_` and spaces. */
private fun normalized(id: String): String = id.substringAfterLast('#').filterNot { it in "-_ " }.lowercase()
