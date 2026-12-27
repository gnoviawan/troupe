package dev.usetroupe.android.core.data.push

import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.pageTail
import dev.usetroupe.android.core.model.CommandId
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.PermissionOptionKind
import dev.usetroupe.android.core.model.PushMethods
import dev.usetroupe.android.core.model.PushSubscribePayload
import dev.usetroupe.android.core.model.PushSubscription
import dev.usetroupe.android.core.model.PushUnsubscribePayload
import dev.usetroupe.android.core.model.RespondPermissionPayload
import dev.usetroupe.android.core.model.SessionEvent
import dev.usetroupe.android.core.model.SessionId
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.ws.SessionUpdate
import dev.usetroupe.android.core.net.ws.WsResult
import kotlinx.coroutines.flow.first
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

    /** The host's id for this subscription; the same endpoint gets the same id again. */
    suspend fun subscribe(subscription: PushSubscription): PushReply<String> =
        when (val reply = link.request(PushMethods.Subscribe, PushSubscribePayload(subscription, ORIGIN, hideContent = false))) {
            is WsResult.Ok -> PushReply.Ok(reply.value.id)
            else -> reply.refusal()
        }

    suspend fun unsubscribe(id: String): Boolean =
        link.request(PushMethods.Unsubscribe, PushUnsubscribePayload(id)) is WsResult.Ok

    private fun WsResult<*>.refusal(): PushReply<Nothing> = when (this) {
        is WsResult.Err -> if (error.code.value == UNSUPPORTED) PushReply.TooOld else PushReply.Refused(error.code.value)
        else -> PushReply.NoAnswer
    }

    companion object {
        /**
         * The web app's address. The host wants one for the web app's own links, which the phone
         * does not use: it opens a chat by its id. It is never the address of a computer, so the
         * host puts no answer token in the messages.
         */
        const val ORIGIN: String = "https://app.usetroupe.dev"
        private const val UNSUPPORTED = "unsupported"
    }
}

/** How a chat's last turn ended. */
enum class TurnEnd { Finished, Failed, AtLimit }

/**
 * Reads how [chatId]'s last turn ended. The push message for a finished turn is the same for a
 * failed one, so the phone asks. Null when the computer did not answer.
 */
suspend fun HostLink.turnEnd(chatId: SessionId): TurnEnd? {
    val page = pageTail(chatId, limit = 1) ?: return null
    val error = page.metadata.lastTurnError ?: return TurnEnd.Finished
    return if (error.providerCode in LIMIT_CODES) TurnEnd.AtLimit else TurnEnd.Failed
}

private val LIMIT_CODES = setOf("provider_quota_exceeded", "provider_session_limit")

/** The words of a waiting request, as its card shows them; null when it does not wait or the computer did not say. */
suspend fun HostLink.requestTitle(chatId: SessionId, requestId: String, waitMs: Long = 5_000): String? =
    (waitingPermissions(chatId) ?: readWaiting(chatId, waitMs))?.firstOrNull { it.requestId == requestId }?.toolCall?.title

enum class RequestAnswer { AllowOnce, Reject }

enum class AnswerOutcome {
    Answered,

    /** Someone answered before, or the agent stopped waiting. */
    NoLongerWaiting,
    Failed,
}

/**
 * Answers a waiting request over the app's own connection, which works on every route. The options
 * come from the chat's waiting requests, so the phone never guesses an option id.
 */
suspend fun HostLink.answerRequest(
    chatId: SessionId,
    requestId: String,
    answer: RequestAnswer,
    commandId: CommandId,
    waitMs: Long = 5_000,
): AnswerOutcome {
    val waiting = waitingPermissions(chatId) ?: readWaiting(chatId, waitMs) ?: return AnswerOutcome.Failed
    val request = waiting.firstOrNull { it.requestId == requestId } ?: return AnswerOutcome.NoLongerWaiting
    val kind = when (answer) {
        RequestAnswer.AllowOnce -> PermissionOptionKind.AllowOnce
        RequestAnswer.Reject -> PermissionOptionKind.RejectOnce
    }
    val option = request.options.firstOrNull { it.kind == kind } ?: return AnswerOutcome.Failed
    val payload = RespondPermissionPayload(agentId = request.agentId, requestId = requestId, optionId = option.optionId)
    return when (val reply = command(WsMethods.RespondPermission, payload, commandId)) {
        is WsResult.Ok -> AnswerOutcome.Answered
        is WsResult.Err -> if (reply.error.code.value == "already_resolved") AnswerOutcome.NoLongerWaiting else AnswerOutcome.Failed
        is WsResult.Failed -> AnswerOutcome.Failed
    }
}

/** What waits in a chat nobody is subscribed to; null when the host did not say in time. */
private suspend fun HostLink.readWaiting(chatId: SessionId, waitMs: Long): List<SessionEvent.PermissionRequested>? {
    val stream = subscribe(chatId)
    return try {
        when (val end = withTimeoutOrNull(waitMs) { stream.updates.first { it is SessionUpdate.CaughtUp || it is SessionUpdate.Gone } }) {
            is SessionUpdate.CaughtUp -> end.permissions ?: stream.pendingPermissions.value
            is SessionUpdate.Gone -> emptyList()
            else -> null
        }
    } finally {
        stream.close()
    }
}
