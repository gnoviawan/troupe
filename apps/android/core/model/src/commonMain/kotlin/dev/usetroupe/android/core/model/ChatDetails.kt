package dev.usetroupe.android.core.model

import kotlinx.serialization.Serializable
import kotlin.jvm.JvmInline

// The `chat_details` watch: what each chat asks, does and last said, for a chat list. The host
// sends data, never finished copy, and leaves out what it does not know.

/** What one chat says about itself. Every part may be missing. */
@Serializable
data class ChatDetail(
    val ask: ChatAsk? = null,
    val step: ChatStep? = null,
    val failure: ChatFailure? = null,
    val last: ChatLastMessage? = null,
) {
    val isEmpty: Boolean get() = ask == null && step == null && failure == null && last == null
}

/** The oldest request of a chat that waits for an answer. */
@Serializable
data class ChatAsk(
    val kind: ChatAskKind,
    val requestId: String,
    /** The agent that asks; absent when the host itself does. */
    val agentId: AgentId? = null,
    /** What a permission's tool call is. */
    val tool: ToolKind? = null,
    /** The command, the question or the title. */
    val text: String? = null,
    /** [text] was longer than the host sends. */
    val cut: Boolean = false,
    /** A permission's answers; empty for every other kind. */
    val options: List<PermissionOption> = emptyList(),
    /** How many requests of the chat wait, this one included. */
    val count: Int = 1,
    /** When it was asked, epoch millis. */
    val since: Long? = null,
) {
    /** The option "Allow" picks: `allow_once`, else the first allow. Null: draw no Allow. */
    val allowOption: PermissionOption?
        get() = options.firstOrNull { it.kind == PermissionOptionKind.AllowOnce }
            ?: options.firstOrNull { it.kind.value.startsWith("allow") }

    /** The option "Reject" picks: `reject_once`, else the first reject. Null rejects by cancelling the request. */
    val rejectOption: PermissionOption?
        get() = options.firstOrNull { it.kind == PermissionOptionKind.RejectOnce }
            ?: options.firstOrNull { it.kind.value.startsWith("reject") }
}

/** What kind of request a [ChatAsk] is. */
@JvmInline
@Serializable
value class ChatAskKind(val value: String) {
    override fun toString(): String = value

    companion object {
        val Permission = ChatAskKind("permission")
        val Question = ChatAskKind("question")

        /** An MCP elicitation: a form or a link. */
        val Form = ChatAskKind("form")

        /** An MCP server to install. */
        val Install = ChatAskKind("install")
    }
}

/** What a busy chat does now: its newest running tool call, or the active step of its plan. */
@Serializable
data class ChatStep(val text: String, val tool: ToolKind? = null, val since: Long? = null)

/** Why the last turn failed, in one line, until the next turn starts. */
@Serializable
data class ChatFailure(val text: String, val code: String? = null)

/** The first line of the agent's last message of a finished turn, and how many [files] that turn changed. */
@Serializable
data class ChatLastMessage(val text: String? = null, val files: Int? = null)

/** `chat_details` state by session id. A chat with nothing to say is not in it. */
@Serializable
data class ChatDetailsState(val sessions: Map<String, ChatDetail>)

/** `chat_details` delta: one chat's detail as it stands, flattened with its id. With every part null the chat has nothing to say. */
@Serializable
data class ChatDetailsDelta(
    val sessionId: SessionId,
    val ask: ChatAsk? = null,
    val step: ChatStep? = null,
    val failure: ChatFailure? = null,
    val last: ChatLastMessage? = null,
) {
    val detail: ChatDetail get() = ChatDetail(ask, step, failure, last)
}
