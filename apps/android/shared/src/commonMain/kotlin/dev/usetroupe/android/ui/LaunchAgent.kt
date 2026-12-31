package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.ChatSummary
import dev.usetroupe.android.core.data.domain.ComposerAgentEntry
import dev.usetroupe.android.core.model.SessionId

/** The desktop's order for a reader who never picked an agent (`PREFERRED_DEFAULT_ACP_AGENT_IDS`). */
private val PREFERRED = listOf("codex-acp", "claude-acp", "gemini", "cursor", "opencode", "pi-acp")

/**
 * The agent of a chat in [projectId], null for a quick one, when the reader picked none in this
 * composer. The first of these that is ready:
 * 1. [kept], the last pick in this project;
 * 2. the one of the project's newest chat;
 * 3. [lastPick], the last pick on this computer, then the one of its newest chat;
 * 4. one the reader configured, in the desktop's order;
 * 5. any, when none is configured.
 *
 * Until the computer has listed its agents and chats ([listed]) only [kept] can answer: no agent is
 * better than a wrong one. When none is ready the answer is one that is not, whose banner says why.
 */
internal fun defaultAgent(
    entries: List<ComposerAgentEntry>,
    chats: List<ChatSummary>,
    projectId: String?,
    kept: String?,
    lastPick: String?,
    listed: Boolean,
): ComposerAgentEntry? {
    val ready = entries.filter { it.ready }
    fun of(configId: String?) = ready.firstOrNull { it.configId == configId }
    of(kept)?.let { return it }
    if (!listed) return null
    val here = chats.filter { if (projectId == null) it.quick else !it.quick && it.projectId?.value == projectId }
    val configured = entries.filter { it.stored }
    return of(here.newest?.agentConfigId)
        ?: of(lastPick)
        ?: of(chats.newest?.agentConfigId)
        ?: PREFERRED.firstNotNullOfOrNull { id -> configured.firstOrNull { it.id == id && it.ready } }
        ?: configured.firstOrNull { it.ready }
        ?: configured.firstOrNull()
        ?: ready.firstOrNull()
        ?: entries.firstOrNull()
}

/** The newest chat on [agent]. */
internal fun newestChat(chats: List<ChatSummary>, agent: ComposerAgentEntry?): SessionId? =
    agent?.let { a -> chats.filter { it.agentConfigId == a.configId }.newest?.id }

private val List<ChatSummary>.newest: ChatSummary? get() = maxByOrNull { chat -> chat.updatedAt.takeIf { it > 0L } ?: chat.createdAt }
