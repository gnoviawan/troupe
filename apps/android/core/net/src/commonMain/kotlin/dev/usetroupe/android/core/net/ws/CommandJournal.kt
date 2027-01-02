package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WsReply
import dev.usetroupe.android.core.model.WsRequest
import dev.usetroupe.android.core.model.WsRequestType
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** What the connection gives its registries: the clock, ids and request round trips. */
internal interface LinkHost {
    val timing: WsTiming

    fun nowMs(): Long

    fun nextRequestId(): String

    suspend fun call(link: Link, request: WsRequest, budgetMs: Long?): ReplyOutcome

    /** The socket that answered `authenticate` approved, if it is still up. */
    fun authedLink(): Link?
}

/** A command's final answer, or why it has none. */
internal sealed interface CommandOutcome {
    data class Reply(val reply: WsReply) : CommandOutcome

    data class Failed(val failure: RequestFailure) : CommandOutcome
}

/**
 * Requests that carry a `command_id`, kept until a terminal answer and re-sent with the same
 * id after a reconnect (protocol.md §4.4; host `ws/commands.rs:129-150`). A resend never runs
 * twice on the host: it answers the original outcome or `{"receipt":"accepted"}`, which counts as success.
 *
 * - `{"receipt":"in_progress"}`: the first send still runs. Asked again with the same id until it is
 *   done, however long that takes; only `send_prompt` ends with it, as its turn ends in the stream.
 * - `closed` (socket dropped): re-sent on the next authenticated socket, unbounded.
 * - `timeout`, `agent_crashed`, `unauthorized`, `command_in_progress`: uncertain; re-sent on
 *   the same socket at 1/2/4 s, then the last answer is final (`command-engine.ts:77-80`,
 *   `acp-transport/types.ts:163-187`).
 * - `outcome_unknown` and every other answer are final; auto-resend stops (`command-engine.ts:368-370`).
 * - An entry older than its retention (10 min) fails `Expired` (`command-journal.ts:31-35`).
 */
internal class CommandJournal(private val host: LinkHost, private val scope: CoroutineScope) {
    class Entry(
        val commandId: CommandId,
        val type: WsRequestType,
        val payload: JsonElement,
        val createdAtMs: Long,
    ) {
        val result = CompletableDeferred<CommandOutcome>()
        var inFlightOn: Int? = null
        var retries = 0

        val sessionId: SessionId?
            get() = ((payload as? JsonObject)?.get("sessionId") as? JsonPrimitive)
                ?.takeIf { it.isString }?.content?.let(::SessionId)
    }

    private val entries = LinkedHashMap<CommandId, Entry>()

    /** Adds a command (or joins the open one with the same id) and sends it if a socket is up. */
    fun submit(request: WsRequest): Entry {
        val commandId = requireNotNull(request.commandId) { "a journaled request needs a command id" }
        entries[commandId]?.let { return it }
        val entry = Entry(commandId, request.type, request.payload, host.nowMs())
        entries[commandId] = entry
        host.timing.retentionMs(entry.type)?.let { retention ->
            scope.launch {
                delay(retention)
                finish(entry, CommandOutcome.Failed(RequestFailure.Expired))
            }
        }
        host.authedLink()?.let { dispatch(it, entry) }
        return entry
    }

    /** Sessions with a `send_prompt` still unanswered: the third resubscribe priority (React `acp-store/index.ts:640-653`). */
    fun unconfirmedPromptSessions(): List<SessionId> =
        entries.values.filter { it.type == WsRequestType.SendPrompt }.mapNotNull { it.sessionId }

    /** After a reconnect: every entry not in flight on [link] goes out again with its original id. */
    fun resendAll(link: Link) {
        entries.values.filter { it.inFlightOn != link.id }.forEach { dispatch(link, it) }
    }

    /** The socket dropped: nothing is in flight any more. */
    fun onLinkDown() {
        entries.values.forEach { it.inFlightOn = null }
    }

    fun failAll(failure: RequestFailure) {
        entries.values.toList().forEach { finish(it, CommandOutcome.Failed(failure)) }
    }

    private fun dispatch(link: Link, entry: Entry) {
        if (entry.result.isCompleted) return
        entry.inFlightOn = link.id
        link.scope.launch {
            val request = WsRequest(host.nextRequestId(), entry.type, entry.payload, entry.commandId)
            val outcome = host.call(link, request, host.timing.replyBudgetMs(entry.type))
            if (entry.inFlightOn == link.id) entry.inFlightOn = null
            when (outcome) {
                is ReplyOutcome.Reply -> {
                    val reply = outcome.reply
                    if (entry.type != WsRequestType.SendPrompt && reply.stillRuns) return@launch resend(link, entry, host.timing.receiptRetryMs)
                    val uncertain = reply is WsReply.Err && reply.error.code.value in UNCERTAIN
                    if (uncertain && retryLater(link, entry)) return@launch
                    finish(entry, CommandOutcome.Reply(reply))
                }
                ReplyOutcome.Timeout ->
                    if (!retryLater(link, entry)) finish(entry, CommandOutcome.Failed(RequestFailure.Timeout))
                // Re-sent by resendAll on the next authenticated socket.
                ReplyOutcome.Closed -> Unit
            }
        }
    }

    private suspend fun retryLater(link: Link, entry: Entry): Boolean {
        val ladder = host.timing.commandRetryMs
        if (entry.retries >= ladder.size) return false
        resend(link, entry, ladder[entry.retries++])
        return true
    }

    private suspend fun resend(link: Link, entry: Entry, waitMs: Long) {
        entry.inFlightOn = link.id
        delay(waitMs)
        entry.inFlightOn = null
        if (!link.closed) dispatch(link, entry)
    }

    private val WsReply.stillRuns: Boolean
        get() = this is WsReply.Ok && ((payload as? JsonObject)?.get("receipt") as? JsonPrimitive)?.content == "in_progress"

    private fun finish(entry: Entry, outcome: CommandOutcome) {
        if (entries[entry.commandId] === entry) entries.remove(entry.commandId)
        entry.result.complete(outcome)
    }

    private companion object {
        val UNCERTAIN = setOf("agent_crashed", "unauthorized", "command_in_progress")
    }
}
