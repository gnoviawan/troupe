package dev.usetroupe.android.core.data.push

import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.SessionStream
import dev.usetroupe.android.core.data.domain.pageTail
import dev.usetroupe.android.core.model.ChatActivityRecord
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.PushKind
import dev.usetroupe.android.core.model.PushMethods
import dev.usetroupe.android.core.model.PushSubscribePayload
import dev.usetroupe.android.core.model.PushSubscription
import dev.usetroupe.android.core.model.PushUnsubscribePayload
import dev.usetroupe.android.core.model.RespondPermissionPayload
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WatchUpdate
import dev.usetroupe.android.core.model.WsErrorCode
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.model.WsWatchName
import dev.usetroupe.android.core.net.ws.SessionUpdate
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.flow.filterIsInstance
import kotlinx.coroutines.flow.firstOrNull
import kotlinx.coroutines.withTimeoutOrNull

/** What a computer answers to a push request. */
sealed interface PushReply<out T> {
    data class Ok<T>(val value: T) : PushReply<T>

    /** The computer's Troupe has no push messages yet. */
    data object TooOld : PushReply<Nothing>

    /** The computer said no ([code] is the host's word, `PUSH_LIMIT`). */
    data class Refused(val code: String) : PushReply<Nothing>

    /** No answer: try again on the next connection. */
    data object NoAnswer : PushReply<Nothing>
}

/** `push.config`, `push.subscribe` and `push.unsubscribe` of one computer. */
class PushApi(private val link: HostLink) {
    /** The computer's VAPID public key. */
    suspend fun publicKey(): PushReply<String> = when (val reply = link.request(PushMethods.Config, Empty)) {
        is WsResult.Ok -> if (reply.value.supported) PushReply.Ok(reply.value.publicKey) else PushReply.TooOld
        else -> reply.refusal()
    }

    /**
     * The host's id for this subscription; the same endpoint gets the same id again, and [kinds]
     * replaces what it was asked to send before. An older host ignores [kinds] and sends everything.
     */
    suspend fun subscribe(subscription: PushSubscription, kinds: List<PushKind>): PushReply<String> =
        when (val reply = link.request(PushMethods.Subscribe, PushSubscribePayload(subscription, ORIGIN, hideContent = false, kinds = kinds))) {
            is WsResult.Ok -> PushReply.Ok(reply.value.id)
            else -> reply.refusal()
        }

    suspend fun unsubscribe(id: String): Boolean =
        link.request(PushMethods.Unsubscribe, PushUnsubscribePayload(id)) is WsResult.Ok

    private fun WsResult<*>.refusal(): PushReply<Nothing> = when (this) {
        is WsResult.Err -> if (error.code == WsErrorCode.NotImplemented) PushReply.TooOld else PushReply.Refused(error.code.value)
        else -> PushReply.NoAnswer
    }

    companion object {
        /**
         * The web app's address. The host wants one for the web app's own links, which the phone
         * does not use: it opens a chat by its id. It is never the address of a computer, so the
         * host puts no answer token in the messages.
         */
        const val ORIGIN: String = "https://app.usetroupe.dev"
    }
}

/** How a chat's last turn ended; [word] is `end` in a push message (`push/payload.rs`). */
enum class TurnEnd(private val word: String) {
    Finished("done"),
    Failed("failed"),
    AtLimit("limit"),
    ;

    companion object {
        /** Null for no word, and for one of a newer Troupe. */
        fun of(word: String?): TurnEnd? = entries.firstOrNull { it.word == word }
    }
}

/**
 * Reads how [chatId]'s last turn ended, for a computer whose message does not say it. Null when the
 * computer did not answer, and when the next turn runs already: that one hides the end before it.
 */
suspend fun HostLink.turnEnd(chatId: SessionId): TurnEnd? {
    val page = pageTail(chatId, limit = 1) ?: return null
    val error = page.metadata.lastTurnError ?: return TurnEnd.Finished.takeUnless { activity(2_000)?.get(chatId.value)?.busy == true }
    return if (error.providerCode in LIMIT_CODES) TurnEnd.AtLimit else TurnEnd.Failed
}

private val LIMIT_CODES = setOf("provider_quota_exceeded", "provider_session_limit")

/** Whether a request or question waits in [chatId]; null when the computer did not say. */
suspend fun HostLink.needsYou(chatId: SessionId, waitMs: Long = 5_000): Boolean? {
    val now = activity(waitMs) ?: return null
    return now[chatId.value]?.needsYou ?: false
}

/** What each chat of the computer does now, by id; null when it did not say. */
private suspend fun HostLink.activity(waitMs: Long): Map<String, ChatActivityRecord>? = withTimeoutOrNull(waitMs) {
    watch(WsWatchName.ChatActivity).filterIsInstance<WatchUpdate.ChatActivity>().firstOrNull()?.state?.sessions
}

/** The words of a waiting request, as its card shows them; null when it does not wait or the computer did not say. */
suspend fun HostLink.requestTitle(chatId: SessionId, requestId: String, waitMs: Long = 5_000): String? =
    waiting(chatId, waitMs)?.firstOrNull { it.requestId == requestId }?.toolCall?.title

sealed interface RejectOutcome {
    /** The request does not wait any more, by this answer or an earlier one. [others] in the chat still do. */
    data class Settled(val others: List<SessionEvent.PermissionRequested>) : RejectOutcome

    /** The computer did not take the answer, so the request still waits. */
    data object NotSent : RejectOutcome

    /** No reply in time. The answer is kept and sent again, so it may count or have counted. */
    data object NotSure : RejectOutcome
}

/**
 * Rejects a waiting request over the app's own connection, which works on every route. The options
 * come from the chat's waiting requests, so the phone never guesses an option id.
 */
suspend fun HostLink.rejectRequest(chatId: SessionId, requestId: String, commandId: CommandId, waitMs: Long = 5_000): RejectOutcome {
    val waiting = waiting(chatId, waitMs) ?: return RejectOutcome.NotSent
    // Read again after the answer: another one may have been given meanwhile, also on this phone.
    suspend fun settled() = RejectOutcome.Settled(
        if (waiting.all { it.requestId == requestId }) emptyList() else waiting(chatId, waitMs).orEmpty().filterNot { it.requestId == requestId },
    )
    val request = waiting.firstOrNull { it.requestId == requestId } ?: return RejectOutcome.Settled(waiting)
    val option = request.options.firstOrNull { it.kind == PermissionOptionKind.RejectOnce } ?: return RejectOutcome.NotSent
    val payload = RespondPermissionPayload(agentId = request.agentId, requestId = requestId, optionId = option.optionId)
    return when (val reply = command(WsMethods.RespondPermission, payload, commandId)) {
        is WsResult.Ok -> settled()
        is WsResult.Err -> if (reply.error.code == WsErrorCode.AlreadyResolved) settled() else RejectOutcome.NotSent
        is WsResult.Failed -> RejectOutcome.NotSure
    }
}

/** What waits in a chat, open on this phone or not; null when the host did not say in time. */
private suspend fun HostLink.waiting(chatId: SessionId, waitMs: Long): List<SessionEvent.PermissionRequested>? =
    withTimeoutOrNull(waitMs) {
        var waiting: List<SessionEvent.PermissionRequested>? = null
        // The person may open or close the chat meanwhile, so look at theirs first, then on its own.
        while (waiting == null && isOpen) waiting = waitingPermissions(chatId) ?: subscribeIfFree(chatId)?.let { readWaiting(it) }
        waiting
    }

/** Null when the chat was opened meanwhile, which ends [stream]. */
private suspend fun readWaiting(stream: SessionStream): List<SessionEvent.PermissionRequested>? {
    return try {
        val answer = stream.updates.firstOrNull { it is SessionUpdate.CaughtUp || it is SessionUpdate.Reset || it is SessionUpdate.Gone }
        when (answer) {
            is SessionUpdate.CaughtUp -> answer.permissions ?: stream.pendingPermissions.value
            is SessionUpdate.Reset -> stream.pendingPermissions.value
            is SessionUpdate.Gone -> emptyList()
            else -> null
        }
    } finally {
        stream.close()
    }
}
