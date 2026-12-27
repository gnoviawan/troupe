package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.domain.SteeringPrompt
import dev.usetroupe.android.core.data.domain.TranscriptFold
import dev.usetroupe.android.core.data.domain.TranscriptModel
import dev.usetroupe.android.feature.chat.composer.ContextMeter
import dev.usetroupe.android.feature.chat.composer.ReportedCost
import dev.usetroupe.android.feature.chat.transcript.ChatPhase
import dev.usetroupe.android.feature.chat.transcript.ChatTranscriptUiState
import dev.usetroupe.android.feature.chat.transcript.TranscriptRow

/** The transcript with the messages on their way into the running turn, each until its `user_steer` has the same key. */
internal fun ChatTranscriptUiState.withSteering(steering: List<SteeringPrompt>): ChatTranscriptUiState {
    if (phase != ChatPhase.Ready || steering.isEmpty()) return this
    val shown = rows.mapTo(HashSet()) { it.key }
    val waiting = steering.map { TranscriptFold.steerKey(it.prompt.id) to it.prompt }.filter { (key, _) -> key !in shown }
    if (waiting.isEmpty()) return this
    return copy(
        rows = rows + waiting.map { (key, prompt) ->
            TranscriptRow.User(key, key, prompt.displayText, pending = true, attachments = prompt.attachments)
        },
    )
}

/** What the agent last reported of its context window (`usage_update`). */
internal fun contextMeter(model: TranscriptModel?): ContextMeter? = model?.usage?.let { usage ->
    ContextMeter(
        used = usage.used,
        size = usage.size,
        cost = usage.cost?.let { ReportedCost(it.amount, it.currency) },
        canCompact = model.commands.orEmpty().any { it.name == COMPACT_COMMAND },
    )
}

/** The slash command the meter's "Compact" sends (`compact-request.ts`). */
internal const val COMPACT_COMMAND = "compact"
