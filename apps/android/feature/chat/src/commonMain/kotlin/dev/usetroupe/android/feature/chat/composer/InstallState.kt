package dev.usetroupe.android.feature.chat.composer

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.data.connectors.InstallAnswer
import dev.usetroupe.android.core.data.connectors.InstallValues
import dev.usetroupe.android.core.data.domain.InstallCard
import dev.usetroupe.android.core.model.InstallField
import dev.usetroupe.android.core.model.InstallReview

/** The answer to an install request that is on its way. */
enum class InstallStep { Reviewing, Installing, Declining }

/**
 * An agent that asks to install a connector (`mcp_install_request`), with what this phone typed into it. A
 * secret is only in [values], which never prints one.
 */
@Immutable
data class InstallAsk(
    val card: InstallCard,
    val computer: String,
    val agentName: String,
    val values: InstallValues = InstallValues.of(card.fields),
    /** The values the card's review was made of. */
    val reviewed: InstallValues = values,
    /** The values a new review was asked for. */
    val asked: InstallValues? = null,
    val step: InstallStep? = null,
    /** Required fields that were blank when the reader went on. */
    val missing: Set<String> = emptySet(),
    /** Why the last answer did not go through; else the computer's own sentence on the card says it. */
    val failure: String? = null,
) {
    val requestId: String get() = card.requestId

    /** What Install would install. Null until the computer made it of the fields as they are now. */
    val review: InstallReview? get() = card.review?.view?.takeIf { reviewed.sameReviewAs(values) }
    val problem: String? get() = failure ?: card.error

    /** The answer [step] stands for. */
    val answer: InstallAnswer? get() = when (step) {
        null -> null
        InstallStep.Reviewing -> InstallAnswer.Review(values)
        InstallStep.Installing -> InstallAnswer.Approve(values)
        InstallStep.Declining -> InstallAnswer.Decline
    }

    /** The same request as the computer sends it now. A change ends the answer that was on its way. */
    fun of(next: InstallCard): InstallAsk {
        if (next == card) return this
        val now = copy(card = next, step = null, failure = null)
        return if (next.review == card.review || asked == null) now else now.copy(reviewed = asked, asked = null)
    }
}

/** Typing is local. [Review], [Install] and [Decline] send an answer, one at a time ([reduce]). */
sealed interface InstallEvent {
    /** No data class: [value] can be a secret, and an event may be printed. */
    class Type(val fieldId: String, val value: String) : InstallEvent
    data object Review : InstallEvent
    data object Install : InstallEvent
    data object Decline : InstallEvent
}

fun InstallAsk.reduce(event: InstallEvent): InstallAsk {
    if (step != null) return this
    return when (event) {
        is InstallEvent.Type -> copy(values = values.with(event.fieldId, event.value), missing = missing - event.fieldId, failure = null)
        InstallEvent.Decline -> copy(step = InstallStep.Declining, failure = null)
        InstallEvent.Review -> {
            val blank = values.missing(secretsToo = false)
            if (blank.isEmpty()) copy(step = InstallStep.Reviewing, asked = values, failure = null) else copy(missing = blank)
        }
        InstallEvent.Install -> {
            val blank = values.missing()
            when {
                blank.isNotEmpty() -> copy(missing = blank)
                review == null -> this
                else -> copy(step = InstallStep.Installing, failure = null)
            }
        }
    }
}

/** The name a screen reader and a test find the input of [field] by. */
internal fun installFieldDescription(field: InstallField): String = "${field.label} field"
