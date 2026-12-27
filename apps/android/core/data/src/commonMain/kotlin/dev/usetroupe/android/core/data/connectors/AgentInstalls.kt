package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.InstallCard
import dev.usetroupe.android.core.data.domain.errOrNull
import dev.usetroupe.android.core.data.domain.failureText
import dev.usetroupe.android.core.data.domain.okOrNull
import dev.usetroupe.android.core.model.AnswerInstallPayload
import dev.usetroupe.android.core.model.InstallDecision
import dev.usetroupe.android.core.model.WsMethods

/** What the reader chose on an agent's install request. */
sealed interface InstallAnswer {
    data object Decline : InstallAnswer

    /** Show what will run with [values]. The card comes back with a fresh [InstallCard.review]. */
    data class Review(val values: InstallValues) : InstallAnswer

    /** Install what the card's review shows. */
    data class Approve(val values: InstallValues) : InstallAnswer
}

/** What came of an answer to an agent's install request. */
sealed interface InstallAnswerResult {
    /** The computer has it. The card changes or leaves by its own event. */
    data object Sent : InstallAnswerResult

    /** Another device answered first, or the request ended. The card is gone. */
    data object AlreadyAnswered : InstallAnswerResult

    /** Too soon after the card came or changed, which guards against a tap meant for something else. Try again. */
    data object TooEarly : InstallAnswerResult

    /** Nothing was sent: these required fields are blank. */
    data class Missing(val fieldIds: Set<String>) : InstallAnswerResult

    /** Nothing was sent: the card has no review yet, so ask for one first. */
    data object NotReviewed : InstallAnswerResult

    /** This phone may not approve on this computer (`APPROVE_NOT_ALLOWED`). */
    data class NotAllowed(val message: String?) : InstallAnswerResult

    data class Failed(val code: String?, val message: String?) : InstallAnswerResult
}

/** Answers the install requests of agents ([dev.usetroupe.android.core.data.domain.TranscriptModel.pendingInstalls]). */
class AgentInstalls(private val link: HostLink, private val onGone: (requestId: String) -> Unit) {
    /**
     * `answer_mcp_install`. The first decline or approval wins. A review that expired or no longer
     * matches is no failure here: the computer keeps the request open and sends the card again with
     * [InstallCard.error] and a fresh review. It is a plain request, never a journaled one, since an
     * approval carries secrets.
     */
    suspend fun answer(card: InstallCard, answer: InstallAnswer): InstallAnswerResult {
        val payload = when (answer) {
            InstallAnswer.Decline -> AnswerInstallPayload(card.requestId, card.sessionId, InstallDecision.Decline)
            is InstallAnswer.Review -> {
                answer.values.missing(secretsToo = false).ifEmpty { null }?.let { return InstallAnswerResult.Missing(it) }
                AnswerInstallPayload(card.requestId, card.sessionId, InstallDecision.Preview, inputs = answer.values.inputs())
            }
            is InstallAnswer.Approve -> {
                answer.values.missing().ifEmpty { null }?.let { return InstallAnswerResult.Missing(it) }
                val review = card.review ?: return InstallAnswerResult.NotReviewed
                AnswerInstallPayload(
                    requestId = card.requestId,
                    sessionId = card.sessionId,
                    decision = InstallDecision.Approve,
                    inputs = answer.values.inputs(),
                    secretValues = answer.values.secrets(),
                    planId = review.planId,
                    launchDigest = review.launchDigest,
                )
            }
        }
        val reply = link.request(WsMethods.AnswerMcpInstall, payload)
        if (reply.okOrNull() != null) return InstallAnswerResult.Sent
        val error = reply.errOrNull() ?: return InstallAnswerResult.Failed(null, reply.failureText())
        return when (error.code.value) {
            "stale", "already_resolved" -> InstallAnswerResult.AlreadyAnswered.also { onGone(card.requestId) }
            "rate_limited" -> InstallAnswerResult.TooEarly
            "APPROVE_NOT_ALLOWED" -> InstallAnswerResult.NotAllowed(error.message)
            else -> InstallAnswerResult.Failed(error.code.value, error.message)
        }
    }
}
