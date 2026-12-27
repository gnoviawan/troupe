package dev.usetroupe.android.core.data.domain

import dev.usetroupe.android.core.model.ChatAsk
import dev.usetroupe.android.core.model.PermissionOption

/** What became of an answer given from a chat list. */
sealed interface ListAnswer {
    /** The agent has it. */
    data object Done : ListAnswer

    /** The request waits no more: another device answered it, or its turn ended. */
    data object Gone : ListAnswer

    /** This device may not answer: it is view-only, or approving is off for it. */
    data object NotAllowed : ListAnswer

    /** No answer came back, so nobody knows whether it arrived. The request leaves the list when it did. */
    data object Lost : ListAnswer

    /** The computer said no, in its own words; the request still waits. */
    data class Refused(val message: String?) : ListAnswer
}

/**
 * Answers a request of a chat that is not open, by its request id, with the same requests an open
 * chat sends ([ChatActions]). A form and an install need more than a list can show: open the chat.
 */
class ListAnswers(private val actions: ChatActions) {
    /** Picks [option] ([ChatAsk.allowOption], [ChatAsk.rejectOption] or another of its options). Null cancels the request. */
    suspend fun permission(ask: ChatAsk, option: PermissionOption?): ListAnswer =
        when (val result = actions.answerPermission(ask.requestId, ask.agentId, option?.optionId)) {
            PermissionResult.Answered -> ListAnswer.Done
            PermissionResult.AlreadyResolved -> ListAnswer.Gone
            is PermissionResult.Failed -> refusal(result.code, result.message)
        }

    /** Answers a question with [values], the picked options or a typed answer. Null dismisses it. */
    suspend fun question(ask: ChatAsk, values: List<String>?): ListAnswer =
        when (val result = actions.answerQuestion(ask.requestId, ask.agentId, values)) {
            QuestionResult.Answered -> ListAnswer.Done
            QuestionResult.AlreadyResolved -> ListAnswer.Gone
            is QuestionResult.Failed -> refusal(result.code, result.message)
        }

    private fun refusal(code: String?, message: String?): ListAnswer = when (code) {
        null -> ListAnswer.Lost
        in NOT_ALLOWED -> ListAnswer.NotAllowed
        in NOT_WAITING -> ListAnswer.Gone
        else -> ListAnswer.Refused(message)
    }

    private companion object {
        /** View-only (`ws/access.rs` `forbidden_reply`), or approving turned off (`auth/devices.rs`). */
        val NOT_ALLOWED = setOf("forbidden", "APPROVE_NOT_ALLOWED")

        /** A ticket the host dropped, or one this device already answered (`permissions.rs` `RespondError`). */
        val NOT_WAITING = setOf("stale", "duplicate")
    }
}
